package dev.physics515.tang;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.media.MediaMetadata;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.media.AudioFormat;
import android.media.AudioTrack;
import android.speech.tts.TextToSpeech;
import android.speech.tts.UtteranceProgressListener;
import android.speech.tts.Voice;
import android.util.Log;

import java.util.Locale;

/**
 * Read this thang (docs/design/read-aloud.md): speaks the article Rust hands over with the
 * phone's offline TextToSpeech. Owns everything Android owns: audio focus, "becoming noisy",
 * the MediaSession (lock screen, headset buttons) and its notification, and the
 * mediaPlayback foreground service ({@link ReadAloudService}) that keeps it going with the
 * screen off. Rust only polls {@link #poll()} for the chunk index (highlight / resume).
 *
 * Every call from Rust posts to the "read-aloud" thread and returns at once (120 Hz rule).
 * Network voices are never used (on-device rule).
 */
final class ReadAloud {
    private static final String TAG = "ReadAloud";
    static final String CHANNEL = "read_aloud";
    static final int NOTIF_ID = 0x7a6;
    static final String ACT_TOGGLE = "dev.physics515.tang.readaloud.TOGGLE";
    static final String ACT_NEXT = "dev.physics515.tang.readaloud.NEXT";
    static final String ACT_PREV = "dev.physics515.tang.readaloud.PREV";
    static final String ACT_STOP = "dev.physics515.tang.readaloud.STOP";

    static final int IDLE = 0, PLAYING = 1, PAUSED = 2, DONE = 3, ERROR = 4;
    /** Paused this long → stop (service and notification go away). */
    private static final long PAUSE_STOP_MS = 10 * 60_000L;
    /** Stopped this long → release the TTS engine. */
    private static final long RELEASE_MS = 60_000L;

    private static Context ctx;
    private static Handler h;
    private static TextToSpeech tts;
    private static boolean ttsReady;
    private static boolean pendingPlay;
    private static MediaSession session;
    private static AudioFocusRequest focus;
    private static boolean resumeOnGain;
    private static boolean noisyRegistered;

    private static String[] chunks = new String[0];
    private static float rate = 1f;
    private static String voiceId = "";
    private static String title = "", artist = "";
    /** Bumped on every (re)start so callbacks from a flushed queue are ignored. */
    // volatile: the synth and writer threads poll it to know they've been replaced.
    private static volatile int gen;
    private static volatile int state = IDLE;
    private static volatile int index;
    private static volatile int wordStart = -1, wordEnd = -1;

    private ReadAloud() {}

    private static synchronized Handler handler() {
        if (h == null) {
            HandlerThread t = new HandlerThread("read-aloud");
            t.start();
            h = new Handler(t.getLooper());
        }
        return h;
    }

    static void attach(Context c) { ctx = c.getApplicationContext(); }

    // ---------------------------------------------------------------- Tang voice (PCM)
    // voiceId "tang:<name>": Rust synthesises each sentence (nativeTangSynth); a synth thread
    // stays up to AHEAD sentences ahead, a writer thread feeds one AudioTrack, and poll() maps
    // the track's play head back to a sentence index.

    static { System.loadLibrary("tang"); }
    static native short[] nativeTangSynth(String filesDir, String text, String voice, float speed);

    private static final int RATE_HZ = 24000, AHEAD = 2;
    /** Playback tops out at 3x: past that Kokoro can't make speech as fast as it plays, so it stalls every sentence. */
    private static final float MAX_RATE = 3.0f;
    private static final float KOKORO_SYNTH_SPEED = 1.0f;
    /** Most the AudioTrack stretches. Kokoro on the 10a makes ~2x realtime, so past 2x the voice
     *  speaks faster itself (3x: 55 underruns at 1x synth, none at 1.5x). Android also refuses >3x. */
    private static final float MAX_STRETCH = 2.0f;
    private static final long READ_AHEAD_FRAMES = RATE_HZ * 600L;
    private static AudioTrack track;
    private static final java.util.ArrayList<long[]> marks = new java.util.ArrayList<>(); // {startFrame, index}
    private static long framesQueued;
    private static Thread synthT, writeT;

    /** Tang voice tiers by speed: Kokoro (best) while the phone keeps up, Kitten (several
     *  times cheaper) above that, the phone's own TTS past what either can make in time. */
    private static final float KOKORO_MAX_RATE = 3.0f, KITTEN_MAX_RATE = 3.0f, KITTEN_SYNTH_SPEED = 1.5f,
        KITTEN_PACE_F = 1.1f, KITTEN_PACE_M = 0.62f;
    private static boolean kittenReady() { return ctx != null && new java.io.File(ctx.getFilesDir(), "feed/kitten/kitten.onnx").exists(); }
    private static boolean tangMode() {
        return voiceId.startsWith("tang:") && rate <= KITTEN_MAX_RATE && (rate <= KOKORO_MAX_RATE || kittenReady());
    }
    /** The engine voice for this rate: "tang:af_heart" or Kitten's matching voice. */
    private static String engineVoice() {
        if (rate <= KOKORO_MAX_RATE) return voiceId;
        String name = voiceId.substring("tang:".length());
        boolean male = name.length() > 1 && name.charAt(1) == 'm';
        return male ? "kitten:expr-voice-2-m" : "kitten:expr-voice-2-f";
    }

    private static void pcmStop() {
        // Retire the old synth workers too: without this a restart (speed, voice, jump) left
        // them reading the rest of the article in the background, fighting the new ones.
        gen++;
        Thread a = synthT, b = writeT;
        synthT = writeT = null;
        if (a != null) a.interrupt();
        if (b != null) b.interrupt();
        AudioTrack t = track;
        track = null;
        if (t != null) { try { t.pause(); t.flush(); t.release(); } catch (RuntimeException e) { Log.w(TAG, "track", e); } }
        synchronized (marks) { marks.clear(); }
        framesQueued = 0;
    }

    private static float curSynth = -1f;
    private static String curVoice = "";

    private static float synthSpeed(String voice, float sp) {
        // One synth speed per engine, whatever the reading speed: the speed itself comes from
        // the track's pitch-keeping stretch, so a speed change never re-makes speech.
        // Past MAX_STRETCH the voice makes the rest itself, so only those speeds re-make speech.
        float base = voice.startsWith("kitten:") ? KITTEN_SYNTH_SPEED : KOKORO_SYNTH_SPEED;
        return Math.max(base, sp / MAX_STRETCH);
    }

    private static float stretchFor(String voice, float sp, float synthSp) {
        // Kitten's own pace isn't Kokoro's: at its synth speed 1.5 the female voice takes ~1.1x
        // as long as Kokoro (af_heart) at 1x and the male ~0.62x (am_michael), measured on the
        // same text. Stretch by that so "3x" means three times the 1x the reader just heard.
        if (!voice.startsWith("kitten:")) return sp / synthSp;
        return sp * (voice.endsWith("-m") ? KITTEN_PACE_M : KITTEN_PACE_F) * KITTEN_SYNTH_SPEED / synthSp;
    }

    /** A speed change that keeps the synth speed: retune the playing track, keep everything
     *  already made. Restarting threw away the read-ahead and stalled for seconds. */
    private static boolean pcmRetune(float sp) {
        AudioTrack t = track;
        String voice = engineVoice();
        if (t == null || !voice.equals(curVoice) || synthSpeed(voice, sp) != curSynth) return false;
        try { t.setPlaybackParams(new android.media.PlaybackParams().setSpeed(stretchFor(voice, sp, curSynth)).setPitch(1f)); }
        catch (RuntimeException e) { Log.w(TAG, "retune", e); return false; }
        Log.i(TAG, "tang retune " + sp);
        return true;
    }

    private static void pcmFrom(int i) {
        pcmStop();
        final int g = gen;
        final String[] cs = chunks;
        final String voice = engineVoice(), files = ctx.getFilesDir().getPath();
        final float sp = rate;
        index = i;
        wordStart = wordEnd = -1;
        AudioTrack t = new AudioTrack.Builder()
            .setAudioAttributes(attrs())
            .setAudioFormat(new AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT).setSampleRate(RATE_HZ).setChannelMask(AudioFormat.CHANNEL_OUT_MONO).build())
            .setTransferMode(AudioTrack.MODE_STREAM)
            .setBufferSizeInBytes(Math.max(AudioTrack.getMinBufferSize(RATE_HZ, AudioFormat.CHANNEL_OUT_MONO, AudioFormat.ENCODING_PCM_16BIT), RATE_HZ / 2))
            .build();
        track = t;
        final float synthSp = synthSpeed(voice, sp);
        curSynth = synthSp; curVoice = voice;
        Log.i(TAG, "tang play " + voice + " rate " + sp + " synth " + synthSp);
        final float stretch = stretchFor(voice, sp, synthSp);
        Log.i(TAG, "tang stretch " + stretch);
        if (Math.abs(stretch - 1f) > 0.01f) {
            try { t.setPlaybackParams(new android.media.PlaybackParams().setSpeed(stretch).setPitch(1f)); } catch (RuntimeException e) { Log.w(TAG, "stretch", e); }
        }
        // Everything to say, in order: the first sentence clause by clause (audio starts
        // sooner), the rest whole (better phrasing).
        final java.util.ArrayList<Object[]> parts = new java.util.ArrayList<>();
        for (int j = i; j < cs.length; j++) {
            for (String part : j == i ? clauses(cs[j]) : new String[] { cs[j] }) parts.add(new Object[] { j, part });
        }
        final java.util.concurrent.ConcurrentHashMap<Integer, short[]> done = new java.util.concurrent.ConcurrentHashMap<>();
        final java.util.concurrent.atomic.AtomicInteger next = new java.util.concurrent.atomic.AtomicInteger(), written = new java.util.concurrent.atomic.AtomicInteger();
        final java.util.concurrent.atomic.AtomicLong ahead = new java.util.concurrent.atomic.AtomicLong();
        // Two synth workers, each with its own model: one sentence alone can't keep up with
        // fast playback on the phone, two side by side can (more threads per sentence didn't).
        Runnable work = () -> {
            // Below the UI (Kokoro's ONNX pool inherits this nice value and otherwise fills
            // the big cores, ~0.9 s UI stall on play), but not full background.
            android.os.Process.setThreadPriority(5);
            try {
                while (g == gen) {
                    int n = next.getAndIncrement();
                    if (n >= parts.size()) return;
                    // Read ahead: keep making speech until ~10 min is waiting (≈29 MB), so a slow
                    // stretch later is covered by what was made while easy sentences played.
                    while (g == gen && ahead.get() > READ_AHEAD_FRAMES) Thread.sleep(100);
                    short[] pcm = nativeTangSynth(files, (String) parts.get(n)[1], voice, synthSp);
                    if (g != gen) return;
                    if (pcm == null) { handler().post(() -> { if (g == gen) { state = ERROR; finish(); } }); return; }
                    ahead.addAndGet(pcm.length);
                    done.put(n, pcm);
                }
            } catch (InterruptedException e) { /* stopped */ }
        };
        final Thread w2 = new Thread(work, "tang-synth-2");
        synthT = new Thread(() -> { w2.start(); work.run(); try { w2.join(); } catch (InterruptedException e) { w2.interrupt(); } }, "tang-synth");
        writeT = new Thread(() -> {
            try {
                // A short gap before each sentence, like the system voice leaves.
                short[] gap = new short[RATE_HZ / 8];
                // While the next sentence is still being made, keep ~0.1 s of silence queued so
                // the track never runs dry: a dry track (Bluetooth most of all) wakes up late
                // and swallows the first sounds of the next sentence.
                short[] hush = new short[RATE_HZ / 25];
                for (int n = 0; n < parts.size() && g == gen; n++) {
                    short[] pcm;
                    while ((pcm = done.remove(n)) == null) {
                        if (g != gen) return;
                        long head = t.getPlaybackHeadPosition() & 0xffffffffL;
                        if (t.getPlayState() == AudioTrack.PLAYSTATE_PLAYING && framesQueued - head < RATE_HZ / 10) { writeAll(t, hush, g); framesQueued += hush.length; }
                        else Thread.sleep(15);
                    }
                    written.set(n + 1);
                    ahead.addAndGet(-pcm.length);
                    int j = (Integer) parts.get(n)[0];
                    if (t.getUnderrunCount() > 0) Log.i(TAG, "tang underruns " + t.getUnderrunCount());
                    synchronized (marks) { marks.add(new long[] { framesQueued + gap.length, j }); }
                    writeAll(t, gap, g);
                    if (t.getPlayState() != AudioTrack.PLAYSTATE_PLAYING && state == PLAYING) t.play();
                    writeAll(t, pcm, g);
                    framesQueued += pcm.length + gap.length;
                }
                // Drain, then done.
                while (g == gen && (t.getPlaybackHeadPosition() & 0xffffffffL) < framesQueued) Thread.sleep(50);
                if (g == gen) handler().post(() -> { if (g == gen && state == PLAYING) { index = cs.length - 1; state = DONE; finish(); } });
            } catch (InterruptedException | RuntimeException e) { /* stopped or released */ }
        }, "tang-write");
        synthT.start();
        writeT.start();
        state = PLAYING;
        publish();
    }

    /** Split a long sentence after commas / semicolons / dashes into parts of at least ~40 chars. */
    static String[] clauses(String s) {
        if (s.length() < 80) return new String[] { s };
        java.util.ArrayList<String> out = new java.util.ArrayList<>();
        int start = 0;
        for (int k = 0; k < s.length(); k++) {
            char c = s.charAt(k);
            boolean cut = (c == ',' || c == ';' || c == '\u2014') && k + 1 < s.length() && s.charAt(k + 1) == ' ';
            if (cut && k + 1 - start >= 40 && s.length() - (k + 1) >= 25) { out.add(s.substring(start, k + 1).trim()); start = k + 1; }
        }
        out.add(s.substring(start).trim());
        return out.toArray(new String[0]);
    }

    private static void writeAll(AudioTrack t, short[] a, int g) throws InterruptedException {
        int off = 0;
        while (off < a.length && g == gen) {
            int n = t.write(a, off, a.length - off, AudioTrack.WRITE_NON_BLOCKING);
            if (n < 0) throw new InterruptedException("write " + n);
            off += n;
            if (n == 0) Thread.sleep(20); // full (or paused): wait for room
        }
    }

    /** Sentence under the play head (Tang voice). */
    private static void pcmTrack() {
        AudioTrack t = track;
        if (t == null) return;
        long head;
        try { head = t.getPlaybackHeadPosition() & 0xffffffffL; } catch (RuntimeException e) { return; }
        int j = -1;
        synchronized (marks) { for (long[] m : marks) { if (m[0] <= head) j = (int) m[1]; else break; } }
        if (j >= 0 && j != index) { index = j; handler().post(ReadAloud::publish); }
    }

    // ---------------------------------------------------------------- Rust calls

    static boolean start(String joined, int from, float r, String voice, String t, String a) {
        if (ctx == null) return false;
        final String[] parts = joined.isEmpty() ? new String[0] : joined.split("\u001e", -1);
        handler().post(() -> {
            // Same article and voice, only the speed changed while playing: retune in place.
            float nr = r <= 0 ? 1f : Math.min(r, MAX_RATE);
            if (state == PLAYING && tangMode() && java.util.Arrays.equals(parts, chunks) && (voice == null ? "" : voice).equals(voiceId) && nr != rate) {
                float old = rate; rate = nr;
                if (pcmRetune(nr)) { publish(); return; }
                rate = old;
            }
            chunks = parts;
            index = Math.max(0, Math.min(from, Math.max(0, parts.length - 1)));
            rate = nr;
            voiceId = voice == null ? "" : voice;
            title = t == null ? "" : t;
            artist = a == null ? "" : a;
            if (parts.length == 0) { state = DONE; return; }
            h.removeCallbacks(release);
            h.removeCallbacks(pauseStop);
            state = PLAYING;
            ensureSession();
            if (!requestFocus()) { state = PAUSED; publish(); return; }
            registerNoisy(true);
            startService();
            // A rate change can cross a tier: silence whichever engine was playing.
            if (tangMode()) { if (tts != null && ttsReady) tts.stop(); pcmFrom(index); }
            else if (track != null) { pcmStop(); if (ttsReady) speakFrom(index); else { pendingPlay = true; ensureTts(); } }
            else if (ttsReady) speakFrom(index); else { pendingPlay = true; ensureTts(); }
        });
        return true;
    }

    static void pause() { handler().post(ReadAloud::doPause); }
    static void resume() { handler().post(ReadAloud::doResume); }
    static void stop() { handler().post(ReadAloud::doStop); }

    /** "state \t index \t wordStart \t wordEnd" (word offsets in UTF-16 units of chunk index). */
    static String poll() { if (state == PLAYING && tangMode()) pcmTrack(); return state + "\t" + index + "\t" + wordStart + "\t" + wordEnd; }

    /** Every installed offline voice, any language: "id \t label \t language \t localeTag"
     *  lines, the device language first; "" until the engine is up. Network voices are
     *  never offered (on-device rule). */
    static String voices() {
        if (!ttsReady) { handler().post(ReadAloud::ensureTts); return ""; }
        StringBuilder sb = new StringBuilder();
        try {
            String lang = Locale.getDefault().getLanguage();
            java.util.List<Voice> list = new java.util.ArrayList<>();
            for (Voice v : tts.getVoices()) {
                if (v.isNetworkConnectionRequired()) continue;
                if (v.getFeatures() != null && v.getFeatures().contains(TextToSpeech.Engine.KEY_FEATURE_NOT_INSTALLED)) continue;
                list.add(v);
            }
            list.sort((x, y) -> {
                boolean xm = x.getLocale().getLanguage().equals(lang), ym = y.getLocale().getLanguage().equals(lang);
                if (xm != ym) return xm ? -1 : 1;
                int c = x.getLocale().getDisplayLanguage().compareTo(y.getLocale().getDisplayLanguage());
                return c != 0 ? c : label(x).compareTo(label(y));
            });
            for (Voice v : list) {
                sb.append(v.getName()).append('\t').append(label(v)).append('\t')
                  .append(v.getLocale().getDisplayLanguage()).append('\t').append(v.getLocale().toLanguageTag()).append('\n');
            }
        } catch (RuntimeException e) { Log.w(TAG, "voices", e); }
        return sb.toString();
    }

    /** "Hear it": say `text` once in voice `id` (stops any reading first). */
    private static volatile int sampleGen;
    private static AudioTrack sampleTrack;

    /** Stop a "Hear it" sample (a new sample, a voice pick, or the sheet closing). */
    static void sampleStop() {
        Log.i(TAG, "sample stop");
        sampleGen++;
        synchronized (ReadAloud.class) {
            if (sampleTrack != null) { try { sampleTrack.stop(); } catch (RuntimeException e) { /* released */ } sampleTrack.release(); sampleTrack = null; }
        }
        handler().post(() -> { if (state != PLAYING && tts != null && ttsReady) tts.stop(); });
    }

    static void sample(String id, String text) {
        // One sample at a time: a new tap (same or another voice) replaces the one playing.
        sampleStop();
        final int g = sampleGen;
        Log.i(TAG, "sample " + id + " g" + g);
        if (id != null && id.startsWith("tang:")) {
            handler().post(() -> { if (state == PLAYING) doPause(); });
            final String files = ctx.getFilesDir().getPath();
            new Thread(() -> {
                android.os.Process.setThreadPriority(5);
                short[] pcm = nativeTangSynth(files, text, id, 1f);
                Log.i(TAG, "sample synth g" + g + " n" + (pcm == null ? -1 : pcm.length) + " now g" + sampleGen);
                if (pcm == null || pcm.length == 0 || g != sampleGen) return;
                AudioTrack t = new AudioTrack.Builder().setAudioAttributes(attrs())
                    .setAudioFormat(new AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT).setSampleRate(RATE_HZ).setChannelMask(AudioFormat.CHANNEL_OUT_MONO).build())
                    .setTransferMode(AudioTrack.MODE_STATIC).setBufferSizeInBytes(pcm.length * 2).build();
                synchronized (ReadAloud.class) {
                    if (g != sampleGen) { t.release(); return; }
                    sampleTrack = t;
                    t.write(pcm, 0, pcm.length);
                    t.play();
                }
                try { Thread.sleep(pcm.length * 1000L / RATE_HZ + 300); } catch (InterruptedException e) { /* fine */ }
                synchronized (ReadAloud.class) { if (sampleTrack == t) { t.release(); sampleTrack = null; } }
            }, "tang-sample").start();
            return;
        }
        handler().post(() -> {
            ensureTts();
            if (!ttsReady) return;
            try {
                if (state == PLAYING) doPause();
                for (Voice v : tts.getVoices()) if (v.getName().equals(id)) { tts.setVoice(v); break; }
                tts.speak(text, TextToSpeech.QUEUE_FLUSH, null, "tang-sample");
            } catch (RuntimeException e) { Log.w(TAG, "sample", e); }
        });
    }

    private static String label(Voice v) {
        String c = v.getLocale().getDisplayCountry();
        String n = v.getName();
        int dash = n.lastIndexOf('-');
        String tail = dash >= 0 && dash + 1 < n.length() ? n.substring(dash + 1) : n;
        return (c.isEmpty() ? v.getLocale().getDisplayLanguage() : c) + " · " + tail;
    }

    // ---------------------------------------------------------------- service / notification hooks

    static void onServiceAction(String action) {
        handler().post(() -> {
            if (ACT_TOGGLE.equals(action)) { if (state == PLAYING) doPause(); else doResume(); }
            else if (ACT_NEXT.equals(action)) skip(1);
            else if (ACT_PREV.equals(action)) skip(-1);
            else if (ACT_STOP.equals(action)) doStop();
        });
    }

    static Notification notification(Context c) {
        NotificationManager nm = c.getSystemService(NotificationManager.class);
        if (nm.getNotificationChannel(CHANNEL) == null) {
            NotificationChannel ch = new NotificationChannel(CHANNEL, "Read this thang", NotificationManager.IMPORTANCE_LOW);
            ch.setDescription("Reading an article out loud, bang");
            ch.setShowBadge(false);
            nm.createNotificationChannel(ch);
        }
        boolean playing = state == PLAYING;
        Notification.Builder b = new Notification.Builder(c, CHANNEL)
            .setSmallIcon(android.R.drawable.ic_lock_silent_mode_off)
            .setContentTitle(title.isEmpty() ? "Read this thang" : title)
            .setContentText(artist)
            .setOngoing(playing)
            .setShowWhen(false)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setDeleteIntent(action(c, ACT_STOP))
            .addAction(new Notification.Action.Builder(null, "Back a sentence, mang", action(c, ACT_PREV)).build())
            .addAction(new Notification.Action.Builder(null, playing ? "Pause the twang" : "Play the twang", action(c, ACT_TOGGLE)).build())
            .addAction(new Notification.Action.Builder(null, "Next sentence, bang", action(c, ACT_NEXT)).build());
        Intent open = c.getPackageManager().getLaunchIntentForPackage(c.getPackageName());
        if (open != null) b.setContentIntent(PendingIntent.getActivity(c, 0, open, PendingIntent.FLAG_IMMUTABLE));
        Notification.MediaStyle style = new Notification.MediaStyle().setShowActionsInCompactView(0, 1, 2);
        if (session != null) style.setMediaSession(session.getSessionToken());
        b.setStyle(style);
        return b.build();
    }

    private static PendingIntent action(Context c, String a) {
        Intent i = new Intent(c, ReadAloudService.class).setAction(a);
        return PendingIntent.getService(c, a.hashCode(), i, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    // ---------------------------------------------------------------- engine (read-aloud thread)

    private static void ensureTts() {
        if (tts != null) return;
        tts = new TextToSpeech(ctx, status -> handler().post(() -> {
            if (tts == null) return;
            if (status != TextToSpeech.SUCCESS) {
                // No engine / engine died: drop it so the next start tries afresh, and let go of
                // focus, receiver, session and service (the error is shown by the reader).
                Log.w(TAG, "tts init " + status);
                try { tts.shutdown(); } catch (RuntimeException e) { Log.w(TAG, "tts shutdown", e); }
                tts = null;
                ttsReady = false;
                pendingPlay = false;
                state = ERROR;
                finish();
                return;
            }
            ttsReady = true;
            tts.setAudioAttributes(attrs());
            tts.setOnUtteranceProgressListener(listener);
            if (pendingPlay) { pendingPlay = false; if (state == PLAYING) speakFrom(index); }
        }));
    }

    private static AudioAttributes attrs() {
        return new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build();
    }

    private static boolean pickVoice() {
        try {
            for (Voice v : tts.getVoices()) {
                if (v.isNetworkConnectionRequired()) continue;
                if (!voiceId.isEmpty() && v.getName().equals(voiceId)) { tts.setVoice(v); return true; }
            }
            Voice d = tts.getDefaultVoice();
            if (d != null && !d.isNetworkConnectionRequired()) { tts.setVoice(d); return true; }
            String lang = Locale.getDefault().getLanguage();
            for (Voice v : tts.getVoices()) {
                if (!v.isNetworkConnectionRequired() && v.getLocale().getLanguage().equals(lang)) { tts.setVoice(v); return true; }
            }
        } catch (RuntimeException e) { Log.w(TAG, "voice", e); }
        return false;
    }

    private static void speakFrom(int i) {
        if (tts == null || !ttsReady) return;
        gen++;
        tts.stop();
        if (!pickVoice()) { state = ERROR; publish(); finish(); return; }
        tts.setSpeechRate(rate);
        index = i;
        wordStart = wordEnd = -1;
        Bundle p = new Bundle();
        for (int j = i; j < chunks.length; j++) {
            tts.speak(chunks[j], j == i ? TextToSpeech.QUEUE_FLUSH : TextToSpeech.QUEUE_ADD, p, gen + ":" + j);
        }
        state = PLAYING;
        publish();
    }

    /** Utterance id "gen:index" → index, or -1 for a stale queue. */
    private static int idx(String id) {
        int c = id == null ? -1 : id.indexOf(':');
        if (c < 0) return -1;
        try {
            if (Integer.parseInt(id.substring(0, c)) != gen) return -1;
            return Integer.parseInt(id.substring(c + 1));
        } catch (NumberFormatException e) { return -1; }
    }

    private static final UtteranceProgressListener listener = new UtteranceProgressListener() {
        @Override public void onStart(String id) {
            handler().post(() -> { int j = idx(id); if (j < 0 || state != PLAYING) return; index = j; wordStart = wordEnd = -1; publish(); });
        }
        @Override public void onDone(String id) {
            handler().post(() -> {
                int j = idx(id);
                if (j < 0 || state != PLAYING || j != chunks.length - 1) return;
                state = DONE;
                finish();
            });
        }
        @Override public void onError(String id) {
            handler().post(() -> { if (idx(id) < 0) return; state = ERROR; finish(); });
        }
        @Override public void onRangeStart(String id, int start, int end, int frame) {
            int j = idx(id);
            if (j == index) { wordStart = start; wordEnd = end; }
        }
    };

    private static void doPause() {
        if (state != PLAYING) return;
        if (tangMode() && track != null) {
            try { track.pause(); } catch (RuntimeException e) { Log.w(TAG, "pause", e); }
            state = PAUSED; publish(); h.postDelayed(pauseStop, PAUSE_STOP_MS); return;
        }
        gen++;
        if (tts != null) tts.stop();
        state = PAUSED;
        publish();
        h.postDelayed(pauseStop, PAUSE_STOP_MS);
    }

    private static void doResume() {
        if (state != PAUSED && state != DONE) return;
        if (state == DONE) index = 0;
        h.removeCallbacks(pauseStop);
        // finish() released the session after a finished read: bring the lock screen /
        // headset controls back before playing again.
        ensureSession();
        if (!requestFocus()) return;
        registerNoisy(true);
        startService();
        boolean wasDone = state == DONE;
        state = PLAYING;
        if (tangMode()) {
            if (track != null && !wasDone) { try { track.play(); publish(); return; } catch (RuntimeException e) { Log.w(TAG, "resume", e); } }
            gen++; pcmFrom(index); return;
        }
        if (ttsReady) speakFrom(index); else { pendingPlay = true; ensureTts(); }
    }

    private static void skip(int by) {
        if (chunks.length == 0) return;
        int to = Math.max(0, Math.min(chunks.length - 1, index + by));
        if (tangMode()) { gen++; if (state == PLAYING) pcmFrom(to); else { pcmStop(); index = to; publish(); } return; }
        if (state == PLAYING) speakFrom(to); else { index = to; publish(); }
    }

    private static void doStop() {
        gen++;
        pcmStop();
        if (tts != null) tts.stop();
        if (state != DONE && state != ERROR) state = IDLE;
        finish();
    }

    /** Done, error or stop: let go of focus, receiver, service, notification. */
    private static void finish() {
        LauncherBridge.setReadingAwake(false);
        h.removeCallbacks(pauseStop);
        abandonFocus();
        registerNoisy(false);
        stopService();
        if (session != null) { session.setActive(false); session.release(); session = null; }
        h.postDelayed(release, RELEASE_MS);
    }

    private static final Runnable pauseStop = ReadAloud::doStop;
    private static final Runnable release = () -> {
        if (state == PLAYING || state == PAUSED || tts == null) return;
        tts.shutdown();
        tts = null;
        ttsReady = false;
    };

    // ---------------------------------------------------------------- media session, focus, noisy

    private static void ensureSession() {
        if (session != null) return;
        session = new MediaSession(ctx, "TangReadAloud");
        session.setCallback(new MediaSession.Callback() {
            @Override public void onPlay() { doResume(); }
            @Override public void onPause() { doPause(); }
            @Override public void onSkipToNext() { skip(1); }
            @Override public void onSkipToPrevious() { skip(-1); }
            @Override public void onFastForward() { skip(3); }
            @Override public void onRewind() { skip(-3); }
            @Override public void onStop() { doStop(); }
        }, h);
        session.setActive(true);
    }

    /** Session state + metadata + notification for the current state. */
    private static void publish() {
        LauncherBridge.setReadingAwake(state == PLAYING);
        if (session != null) {
            long acts = PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE | PlaybackState.ACTION_PLAY_PAUSE
                | PlaybackState.ACTION_SKIP_TO_NEXT | PlaybackState.ACTION_SKIP_TO_PREVIOUS
                | PlaybackState.ACTION_FAST_FORWARD | PlaybackState.ACTION_REWIND | PlaybackState.ACTION_STOP;
            int s = state == PLAYING ? PlaybackState.STATE_PLAYING : state == PAUSED ? PlaybackState.STATE_PAUSED : PlaybackState.STATE_STOPPED;
            session.setPlaybackState(new PlaybackState.Builder().setActions(acts).setState(s, index, rate).build());
            session.setMetadata(new MediaMetadata.Builder()
                .putString(MediaMetadata.METADATA_KEY_TITLE, title)
                .putString(MediaMetadata.METADATA_KEY_ARTIST, artist)
                .putLong(MediaMetadata.METADATA_KEY_NUM_TRACKS, chunks.length)
                .putLong(MediaMetadata.METADATA_KEY_TRACK_NUMBER, index + 1)
                .build());
        }
        if (ReadAloudService.running) {
            try { ctx.getSystemService(NotificationManager.class).notify(NOTIF_ID, notification(ctx)); }
            catch (RuntimeException e) { Log.w(TAG, "notify", e); }
        }
    }

    private static boolean requestFocus() {
        AudioManager am = ctx.getSystemService(AudioManager.class);
        if (focus == null) {
            focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(attrs())
                .setWillPauseWhenDucked(false)
                .setOnAudioFocusChangeListener(change -> {
                    switch (change) {
                        case AudioManager.AUDIOFOCUS_LOSS:
                            // Another app took audio for good: pause and let go of focus, the
                            // unplug receiver and the foreground service (Play asks again).
                            resumeOnGain = false; doPause(); abandonFocus(); registerNoisy(false); stopService(); break;
                        case AudioManager.AUDIOFOCUS_LOSS_TRANSIENT: resumeOnGain = state == PLAYING; doPause(); break;
                        case AudioManager.AUDIOFOCUS_GAIN: if (resumeOnGain) { resumeOnGain = false; doResume(); } break;
                        default: break; // duck: the system lowers volume (API 26+)
                    }
                }, h)
                .build();
        }
        return am.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
    }

    private static void abandonFocus() {
        if (focus != null) ctx.getSystemService(AudioManager.class).abandonAudioFocusRequest(focus);
    }

    private static final BroadcastReceiver noisy = new BroadcastReceiver() {
        @Override public void onReceive(Context c, Intent i) { handler().post(ReadAloud::doPause); }
    };

    private static void registerNoisy(boolean on) {
        if (on == noisyRegistered) return;
        noisyRegistered = on;
        if (on) ctx.registerReceiver(noisy, new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY), null, h, Context.RECEIVER_NOT_EXPORTED);
        else ctx.unregisterReceiver(noisy);
    }

    /** True between startService() and stopService(): a service that comes up after a stop leaves at once. */
    static volatile boolean wanted;

    private static void startService() {
        wanted = true;
        if (ReadAloudService.running) { publish(); return; }
        try { ctx.startForegroundService(new Intent(ctx, ReadAloudService.class)); }
        catch (RuntimeException e) { Log.w(TAG, "service", e); }
    }

    private static void stopService() {
        // Not up yet (start → stop before onCreate): onCreate sees !wanted and stops itself.
        wanted = false;
        if (!ReadAloudService.running) return;
        ctx.stopService(new Intent(ctx, ReadAloudService.class));
    }
}
