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
    private static int gen;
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

    // ---------------------------------------------------------------- Rust calls

    static boolean start(String joined, int from, float r, String voice, String t, String a) {
        if (ctx == null) return false;
        final String[] parts = joined.isEmpty() ? new String[0] : joined.split("\u001e", -1);
        handler().post(() -> {
            chunks = parts;
            index = Math.max(0, Math.min(from, Math.max(0, parts.length - 1)));
            rate = r <= 0 ? 1f : r;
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
            if (ttsReady) speakFrom(index); else { pendingPlay = true; ensureTts(); }
        });
        return true;
    }

    static void pause() { handler().post(ReadAloud::doPause); }
    static void resume() { handler().post(ReadAloud::doResume); }
    static void stop() { handler().post(ReadAloud::doStop); }

    /** "state \t index \t wordStart \t wordEnd" (word offsets in UTF-16 units of chunk index). */
    static String poll() { return state + "\t" + index + "\t" + wordStart + "\t" + wordEnd; }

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
    static void sample(String id, String text) {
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
        state = PLAYING;
        if (ttsReady) speakFrom(index); else { pendingPlay = true; ensureTts(); }
    }

    private static void skip(int by) {
        if (chunks.length == 0) return;
        int to = Math.max(0, Math.min(chunks.length - 1, index + by));
        if (state == PLAYING) speakFrom(to); else { index = to; publish(); }
    }

    private static void doStop() {
        gen++;
        if (tts != null) tts.stop();
        if (state != DONE && state != ERROR) state = IDLE;
        finish();
    }

    /** Done, error or stop: let go of focus, receiver, service, notification. */
    private static void finish() {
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
