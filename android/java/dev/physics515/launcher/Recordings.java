package dev.physics515.launcher;

import android.Manifest;
import android.app.Activity;
import android.app.PendingIntent;
import android.content.ClipData;
import android.content.ComponentName;
import android.content.ContentResolver;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.UriPermission;
import android.content.pm.ActivityInfo;
import android.content.pm.PackageManager;
import android.database.ContentObserver;
import android.database.Cursor;
import android.media.MediaCodec;
import android.media.MediaExtractor;
import android.media.MediaFormat;
import android.media.MediaMetadataRetriever;
import android.media.MediaPlayer;
import android.media.PlaybackParams;
import android.net.Uri;
import android.os.Handler;
import android.os.HandlerThread;
import android.provider.CallLog;
import android.provider.ContactsContract;
import android.provider.DocumentsContract;
import android.provider.MediaStore;
import android.util.Log;

import java.io.File;
import java.io.FileOutputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.TimeZone;

/**
 * Call recordings of the GrapheneOS Phone app
 * (Recordings/CallRecordings/CallRecord_yyyyMMdd-HHmmss_number.m4a|amr|wav).
 *
 * Read access is either a SAF folder grant (persisted tree URI, no
 * permission) or READ_MEDIA_AUDIO (MediaStore). Deleting never happens
 * directly: only through MediaStore trash/delete requests, which show
 * Android's own confirmation. SAF-only files can be shared or opened only.
 *
 * Called from Rust through the LauncherBridge rec* delegators. Listing and
 * waveform decoding are slow: Rust calls recList off the UI thread, and
 * waveforms decode on this class's own thread.
 */
final class Recordings {
    private static final String TAG = "launcher";
    static final String SEP = "\u001f";
    static final String REL_PATH = "Recordings/CallRecordings/";
    /**
     * MediaStore relative paths of known call recorders (mirror of
     * launcher_core::recordings::SOURCES): GrapheneOS [Certain], Samsung
     * One UI [Likely], OnePlus / Oppo / Realme [Likely], Xiaomi [Guessing].
     * Google Phone keeps recordings app-private: unsupported.
     */
    static final String[] REL_PATHS = { REL_PATH, "Recordings/Call/", "Recordings/Call Recordings/",
            "Music/Recordings/Call Recordings/", "MIUI/sound_recorder/call_rec/" };

    /**
     * GrapheneOS: one of its own system packages is installed as a system
     * app. Needs no permission; the manifest's <queries> makes them visible.
     */
    static boolean isGrapheneOS() {
        PackageManager pm = ctx.getPackageManager();
        for (String p : new String[] { "app.grapheneos.info", "app.grapheneos.apps", "app.grapheneos.setupwizard" }) {
            try {
                if ((pm.getApplicationInfo(p, 0).flags & android.content.pm.ApplicationInfo.FLAG_SYSTEM) != 0) return true;
            } catch (Exception e) { }
        }
        return false;
    }
    static final int REQ_TREE = 0x5201, REQ_PERM = 0x5202, REQ_TRASH = 0x5203;

    /** Event kinds for nativeRecordingEvent. */
    static final int EV_LIST = 0, EV_PLAYBACK = 1, EV_WAVEFORM = 2, EV_TRASH_DONE = 3, EV_TRASH_CANCELLED = 4;
    /** Bits of access(). */
    static final int A_TREE = 1, A_AUDIO = 2, A_CONTACTS = 4, A_CALL_LOG = 8;

    static native void nativeRecordingEvent(int kind);

    private static Context ctx;
    private static Handler worker;
    private static final HashSet<String> decoding = new HashSet<>();

    private Recordings() {}

    static synchronized void attach(Context c) {
        if (ctx != null) return;
        ctx = c.getApplicationContext();
        HandlerThread t = new HandlerThread("launcher-recordings");
        t.start();
        worker = new Handler(t.getLooper());
        watch();
    }

    // ── outside changes ─────────────────────────────────────────────────────

    private static final long DEBOUNCE_MS = 750;
    private static final Runnable relist = () -> event(EV_LIST);
    private static ContentObserver observer;
    private static Uri watchedTree;

    /**
     * Relist (debounced) when MediaStore audio or the granted folder changes
     * outside Tang (a new call recording, a delete in Files). Registering
     * needs no permission and reads nothing.
     */
    static synchronized void watch() {
        if (ctx == null) return;
        ContentResolver cr = ctx.getContentResolver();
        if (observer == null) {
            observer = new ContentObserver(worker) {
                @Override public void onChange(boolean self, Uri uri) {
                    worker.removeCallbacks(relist);
                    worker.postDelayed(relist, DEBOUNCE_MS);
                }
            };
            try { cr.registerContentObserver(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, true, observer); }
            catch (Exception e) { Log.w(TAG, "watch audio: " + e); }
        }
        Uri t = tree();
        if (t != null && !t.equals(watchedTree)) {
            try {
                Uri kids = DocumentsContract.buildChildDocumentsUriUsingTree(t, DocumentsContract.getTreeDocumentId(t));
                cr.registerContentObserver(kids, true, observer);
                watchedTree = t;
            } catch (Exception e) { Log.w(TAG, "watch tree: " + e); }
        }
    }

    private static void event(int kind) {
        try { nativeRecordingEvent(kind); } catch (Throwable e) { Log.w(TAG, "recordings event: " + e); }
    }

    /** READ_MEDIA_AUDIO on 33+, READ_EXTERNAL_STORAGE before. */
    static String audioPerm() {
        return android.os.Build.VERSION.SDK_INT >= 33 ? Manifest.permission.READ_MEDIA_AUDIO : Manifest.permission.READ_EXTERNAL_STORAGE;
    }

    private static boolean granted(String perm) {
        return ctx.checkSelfPermission(perm) == PackageManager.PERMISSION_GRANTED;
    }

    // ── access ──────────────────────────────────────────────────────────────

    /** Persisted tree grant, or null. Prefers one that names CallRecordings. */
    static Uri tree() {
        Uri best = null;
        for (UriPermission p : ctx.getContentResolver().getPersistedUriPermissions()) {
            if (!p.isReadPermission()) continue;
            Uri u = p.getUri();
            if (!DocumentsContract.isTreeUri(u)) continue;
            if (best == null || u.toString().contains("CallRecordings")) best = u;
        }
        return best;
    }

    static int access() {
        int a = 0;
        if (tree() != null) a |= A_TREE;
        if (granted(audioPerm())) a |= A_AUDIO;
        if (granted(Manifest.permission.READ_CONTACTS)) a |= A_CONTACTS;
        if (granted(Manifest.permission.READ_CALL_LOG)) a |= A_CALL_LOG;
        return a;
    }

    /** "Choose folder…": the system folder picker, opened at Recordings/CallRecordings. */
    static boolean pickFolder() {
        Activity a = LauncherActivity.live();
        if (a == null) return false;
        Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE);
        i.putExtra(DocumentsContract.EXTRA_INITIAL_URI, DocumentsContract.buildDocumentUri(
                "com.android.externalstorage.documents", "primary:" + REL_PATH.substring(0, REL_PATH.length() - 1)));
        i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);
        a.runOnUiThread(() -> {
            try { a.startActivityForResult(i, REQ_TREE); } catch (Exception e) { Log.w(TAG, "pickFolder: " + e); }
        });
        return true;
    }

    /** Drop the folder grant (access screen "Remove access"). */
    static void releaseFolder() {
        Uri t = tree();
        if (t == null) return;
        try { ctx.getContentResolver().releasePersistableUriPermission(t, Intent.FLAG_GRANT_READ_URI_PERMISSION); }
        catch (Exception e) { Log.w(TAG, "releaseFolder: " + e); }
        event(EV_LIST);
    }

    /** 0 READ_MEDIA_AUDIO, 1 READ_CONTACTS, 2 READ_CALL_LOG. Only on a user toggle. */
    static boolean requestPermission(int which) {
        String p = which == 0 ? audioPerm()
                : which == 1 ? Manifest.permission.READ_CONTACTS
                : which == 2 ? Manifest.permission.READ_CALL_LOG : null;
        Activity a = LauncherActivity.live();
        if (p == null || a == null) return false;
        if (granted(p)) { event(EV_LIST); return true; }
        a.runOnUiThread(() -> a.requestPermissions(new String[] { p }, REQ_PERM));
        return true;
    }

    static void onPermissionsResult(int request) {
        if (request == REQ_PERM) event(EV_LIST);
    }

    /** True when `request` is one of ours (0x5201–0x5203) and was handled. */
    static boolean onActivityResult(int request, int result, Intent data) {
        if (request == REQ_TREE) {
            if (result == Activity.RESULT_OK && data != null && data.getData() != null) {
                try {
                    ctx.getContentResolver().takePersistableUriPermission(data.getData(), Intent.FLAG_GRANT_READ_URI_PERMISSION);
                } catch (Exception e) { Log.w(TAG, "takePersistableUriPermission: " + e); }
                watch();
            }
            event(EV_LIST);
        } else if (request == REQ_TRASH) {
            event(result == Activity.RESULT_OK ? EV_TRASH_DONE : EV_TRASH_CANCELLED);
            event(EV_LIST);
        } else {
            return false;
        }
        return true;
    }

    // ── listing ─────────────────────────────────────────────────────────────

    /** Audio file a recorder may have written (the folder already says "calls"). */
    static boolean isRecordingName(String n) {
        if (n == null || n.startsWith(".")) return false;
        String l = n.toLowerCase();
        for (String e : new String[] { ".m4a", ".amr", ".wav", ".mp3", ".aac", ".3gp", ".ogg", ".opus" }) {
            if (l.endsWith(e)) return true;
        }
        return false;
    }

    private static long localMs(long utcMs) {
        return utcMs + TimeZone.getDefault().getOffset(utcMs);
    }

    private static final class Row {
        String uri, name, mime;
        long size, durationMs, localMs, utcMs;
        boolean mediaStore;
        String contact = "", dir = "";
    }

    /**
     * Flat stride-10 listing (joined by U+001F): uri, displayName, size,
     * durationMs, mime, fallbackLocalMs, mediaStore(1/0), contactName,
     * direction (i/o/m/""), reserved. MediaStore rows win over SAF rows of the
     * same name. Contact names / directions only when asked for and granted.
     * Slow (queries, plus MediaMetadataRetriever for SAF durations not yet
     * cached): never call on the UI thread.
     */
    static String list(boolean contacts, boolean direction) {
        ArrayList<Row> rows = new ArrayList<>();
        HashSet<String> seen = new HashSet<>();
        if (granted(audioPerm())) {
            try { listMediaStore(rows, seen); } catch (Exception e) { Log.w(TAG, "recordings MediaStore: " + e); }
        }
        Uri t = tree();
        if (t != null) {
            try { listTree(t, rows, seen); } catch (Exception e) { Log.w(TAG, "recordings tree: " + e); }
        }
        if (contacts && granted(Manifest.permission.READ_CONTACTS)) {
            try { fillContacts(rows); } catch (Exception e) { Log.w(TAG, "recordings contacts: " + e); }
        }
        if (direction && granted(Manifest.permission.READ_CALL_LOG)) {
            try { fillDirections(rows); } catch (Exception e) { Log.w(TAG, "recordings call log: " + e); }
        }
        StringBuilder sb = new StringBuilder();
        for (Row r : rows) {
            if (sb.length() > 0) sb.append(SEP);
            sb.append(r.uri).append(SEP).append(clean(r.name)).append(SEP).append(r.size).append(SEP)
              .append(r.durationMs).append(SEP).append(r.mime == null ? "" : r.mime).append(SEP)
              .append(r.localMs).append(SEP).append(r.mediaStore ? "1" : "0").append(SEP)
              .append(clean(r.contact)).append(SEP).append(r.dir).append(SEP);
        }
        return sb.toString();
    }

    private static String clean(String s) { return s == null ? "" : s.replace(SEP, " "); }

    private static void listMediaStore(ArrayList<Row> rows, HashSet<String> seen) {
        Uri coll = MediaStore.Audio.Media.getContentUri(MediaStore.VOLUME_EXTERNAL);
        String[] proj = { MediaStore.MediaColumns._ID, MediaStore.MediaColumns.DISPLAY_NAME, MediaStore.MediaColumns.SIZE,
                MediaStore.MediaColumns.DURATION, MediaStore.MediaColumns.MIME_TYPE, MediaStore.MediaColumns.DATE_ADDED,
                MediaStore.MediaColumns.DATE_MODIFIED };
        StringBuilder paths = new StringBuilder();
        String[] args = new String[REL_PATHS.length];
        for (int i = 0; i < REL_PATHS.length; i++) {
            paths.append(i == 0 ? "(" : " OR ").append(MediaStore.MediaColumns.RELATIVE_PATH).append(" LIKE ?");
            args[i] = REL_PATHS[i] + "%";
        }
        String sel = paths + ") AND " + MediaStore.MediaColumns.IS_PENDING + " = 0";
        try (Cursor c = ctx.getContentResolver().query(coll, proj, sel, args, null)) {
            if (c == null) return;
            while (c.moveToNext()) {
                String name = c.getString(1);
                if (!isRecordingName(name)) continue;
                Row r = new Row();
                r.uri = android.content.ContentUris.withAppendedId(coll, c.getLong(0)).toString();
                r.name = name;
                r.size = c.getLong(2);
                r.durationMs = c.getLong(3);
                r.mime = c.getString(4);
                long added = c.getLong(5) > 0 ? c.getLong(5) : c.getLong(6);
                r.utcMs = added * 1000;
                r.localMs = localMs(r.utcMs);
                r.mediaStore = true;
                rows.add(r);
                seen.add(name);
            }
        }
    }

    private static void listTree(Uri tree, ArrayList<Row> rows, HashSet<String> seen) {
        Uri children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree));
        String[] proj = { DocumentsContract.Document.COLUMN_DOCUMENT_ID, DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                DocumentsContract.Document.COLUMN_SIZE, DocumentsContract.Document.COLUMN_MIME_TYPE,
                DocumentsContract.Document.COLUMN_LAST_MODIFIED };
        SharedPreferences durs = ctx.getSharedPreferences("rec_durations", Context.MODE_PRIVATE);
        SharedPreferences.Editor ed = null;
        try (Cursor c = ctx.getContentResolver().query(children, proj, null, null, null)) {
            if (c == null) return;
            while (c.moveToNext()) {
                String name = c.getString(1);
                if (!isRecordingName(name) || seen.contains(name)) continue;
                Row r = new Row();
                Uri doc = DocumentsContract.buildDocumentUriUsingTree(tree, c.getString(0));
                r.uri = doc.toString();
                r.name = name;
                r.size = c.isNull(2) ? 0 : c.getLong(2);
                r.mime = c.getString(3);
                r.utcMs = c.getLong(4);
                r.localMs = localMs(r.utcMs);
                String key = name + "|" + r.size;
                r.durationMs = durs.getLong(key, -1);
                if (r.durationMs < 0) {
                    r.durationMs = probeDuration(doc);
                    if (ed == null) ed = durs.edit();
                    ed.putLong(key, r.durationMs);
                }
                rows.add(r);
                seen.add(name);
            }
        }
        if (ed != null) ed.apply();
    }

    private static long probeDuration(Uri u) {
        MediaMetadataRetriever m = new MediaMetadataRetriever();
        try {
            m.setDataSource(ctx, u);
            String d = m.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION);
            return d == null ? 0 : Long.parseLong(d);
        } catch (Exception e) {
            return 0;
        } finally {
            try { m.release(); } catch (Exception e) { }
        }
    }

    private static final java.util.regex.Pattern STAMP =
            java.util.regex.Pattern.compile("[ _-]*(\\d{8}[_-]\\d{6}|\\d{6}_\\d{6}|\\d{14})$");
    private static final java.util.regex.Pattern PHONE = java.util.regex.Pattern.compile("[+\\d][\\d +()-]*");
    private static final java.util.regex.Pattern RUN = java.util.regex.Pattern.compile("\\+?\\d{6,}");

    private static boolean phoneish(String s) {
        return PHONE.matcher(s).matches() && s.replaceAll("\\D", "").length() >= 3;
    }

    /**
     * Number from the file name, "" when withheld / unknown. Mirrors
     * launcher_core::recordings::parse_any (which the list shows).
     */
    static String numberOf(String name) {
        int dot = name.lastIndexOf('.');
        String stem = dot > 0 ? name.substring(0, dot) : name;
        // GrapheneOS: CallRecord_yyyyMMdd-HHmmss_<number>
        if (stem.startsWith("CallRecord_")) return stem.length() > 27 && stem.charAt(26) == '_' ? stem.substring(27) : "";
        if (stem.startsWith("Call recording ")) stem = stem.substring(15);
        java.util.regex.Matcher m = STAMP.matcher(stem);
        boolean stamped = m.find();
        String rest = (stamped ? stem.substring(0, m.start()) : stem).trim();
        int open = rest.lastIndexOf('(');
        if (rest.endsWith(")") && open >= 0 && phoneish(rest.substring(open + 1, rest.length() - 1))) {
            return rest.substring(open + 1, rest.length() - 1).trim();
        }
        int at = rest.lastIndexOf('@');
        if (at >= 0 && phoneish(rest.substring(at + 1))) return rest.substring(at + 1).trim();
        if (phoneish(rest)) return rest;
        if (stamped) return "";
        java.util.regex.Matcher r = RUN.matcher(rest);
        return r.find() ? r.group() : "";
    }

    private static void fillContacts(ArrayList<Row> rows) {
        HashMap<String, String> cache = new HashMap<>();
        ContentResolver cr = ctx.getContentResolver();
        for (Row r : rows) {
            String n = numberOf(r.name);
            if (n.isEmpty()) continue;
            String hit = cache.get(n);
            if (hit == null) {
                hit = "";
                Uri u = Uri.withAppendedPath(ContactsContract.PhoneLookup.CONTENT_FILTER_URI, Uri.encode(n));
                try (Cursor c = cr.query(u, new String[] { ContactsContract.PhoneLookup.DISPLAY_NAME }, null, null, null)) {
                    if (c != null && c.moveToFirst() && c.getString(0) != null) hit = c.getString(0);
                } catch (Exception e) { }
                cache.put(n, hit);
            }
            r.contact = hit;
        }
    }

    private static String tail(String num) {
        StringBuilder d = new StringBuilder();
        for (int i = 0; i < num.length(); i++) if (Character.isDigit(num.charAt(i))) d.append(num.charAt(i));
        return d.length() > 7 ? d.substring(d.length() - 7) : d.toString();
    }

    /**
     * Direction by matching the call log: same number (last 7 digits) and the
     * recording starting within the call (from 10 s before its start to its
     * end + 10 s). The recording's start comes from its file name (local
     * wall time) when it parses, else from the file timestamp.
     */
    private static void fillDirections(ArrayList<Row> rows) {
        if (rows.isEmpty()) return;
        long min = Long.MAX_VALUE;
        long[] start = new long[rows.size()];
        for (int i = 0; i < rows.size(); i++) {
            Row r = rows.get(i);
            long named = utcFromName(r.name, r.utcMs);
            // File time (UTC, written at the end) minus duration is immune to
            // timezone / DST changes; trust it unless it is further off than
            // any timezone offset (file copied or touched later).
            long fromFile = r.utcMs > 0 && r.durationMs > 0 ? r.utcMs - r.durationMs : 0;
            start[i] = fromFile > 0 && Math.abs(fromFile - named) <= 14 * 3_600_000L ? fromFile : named;
            min = Math.min(min, start[i]);
        }
        String[] proj = { CallLog.Calls.NUMBER, CallLog.Calls.DATE, CallLog.Calls.DURATION, CallLog.Calls.TYPE };
        ArrayList<long[]> calls = new ArrayList<>();
        ArrayList<String> nums = new ArrayList<>();
        try (Cursor c = ctx.getContentResolver().query(CallLog.Calls.CONTENT_URI, proj,
                CallLog.Calls.DATE + " >= ?", new String[] { Long.toString(min - 86_400_000L) }, null)) {
            if (c == null) return;
            while (c.moveToNext()) {
                nums.add(tail(c.getString(0) == null ? "" : c.getString(0)));
                calls.add(new long[] { c.getLong(1), c.getLong(2) * 1000, c.getInt(3) });
            }
        }
        for (int i = 0; i < rows.size(); i++) {
            String n = tail(numberOf(rows.get(i).name));
            if (n.isEmpty()) continue;
            for (int k = 0; k < calls.size(); k++) {
                long[] cl = calls.get(k);
                if (!n.equals(nums.get(k))) continue;
                // DATE is when the call was placed / began ringing and DURATION counts
                // from connect, so allow up to 2 min of ringing before the recording.
                if (start[i] < cl[0] - 10_000 || start[i] > cl[0] + cl[1] + 120_000) continue;
                int type = (int) cl[2];
                rows.get(i).dir = type == CallLog.Calls.OUTGOING_TYPE ? "o"
                        : type == CallLog.Calls.MISSED_TYPE || type == CallLog.Calls.REJECTED_TYPE ? "m" : "i";
                break;
            }
        }
    }

    private static long utcFromName(String name, long fallbackUtc) {
        try {
            java.text.SimpleDateFormat f = new java.text.SimpleDateFormat("yyyyMMdd-HHmmss", java.util.Locale.ROOT);
            f.setTimeZone(TimeZone.getDefault());
            f.setLenient(false);
            java.util.Date d = f.parse(name.substring(11, 26));
            return d == null ? fallbackUtc : d.getTime();
        } catch (Exception e) {
            return fallbackUtc;
        }
    }

    // ── playback ────────────────────────────────────────────────────────────

    private static MediaPlayer player;
    private static String playing = "";
    private static volatile boolean completed;
    /** False until onPrepared; calls before then are recorded as pending. */
    private static boolean prepared;
    private static boolean pendingStart;
    private static int pendingSeek;
    private static float pendingSpeed = 1f;
    private static android.media.AudioFocusRequest focus;
    private static final android.media.AudioAttributes ATTRS = new android.media.AudioAttributes.Builder()
            .setUsage(android.media.AudioAttributes.USAGE_MEDIA)
            .setContentType(android.media.AudioAttributes.CONTENT_TYPE_SPEECH).build();

    private static void requestFocus() {
        try {
            android.media.AudioManager am = ctx.getSystemService(android.media.AudioManager.class);
            if (focus == null) {
                focus = new android.media.AudioFocusRequest.Builder(android.media.AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
                        .setAudioAttributes(ATTRS)
                        .setOnAudioFocusChangeListener(ch -> {
                            if (ch == android.media.AudioManager.AUDIOFOCUS_LOSS
                                    || ch == android.media.AudioManager.AUDIOFOCUS_LOSS_TRANSIENT
                                    || ch == android.media.AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK) pause();
                        }).build();
            }
            am.requestAudioFocus(focus);
        } catch (Exception e) { Log.w(TAG, "audio focus: " + e); }
    }

    private static void abandonFocus() {
        try {
            if (focus != null) ctx.getSystemService(android.media.AudioManager.class).abandonAudioFocusRequest(focus);
        } catch (Exception e) { Log.w(TAG, "audio focus: " + e); }
    }

    /** Start (or restart) playback of `uri` at `posMs`. Prepares
     *  asynchronously so a slow provider never blocks the caller; returns
     *  false only when the source cannot be set. */
    static synchronized boolean play(String uri, int posMs) {
        stop();
        try {
            MediaPlayer p = new MediaPlayer();
            p.setAudioAttributes(ATTRS);
            p.setDataSource(ctx, Uri.parse(uri));
            p.setOnCompletionListener(mp -> { completed = true; abandonFocus(); event(EV_PLAYBACK); });
            p.setOnErrorListener((mp, what, extra) -> { Log.w(TAG, "player error " + what + "/" + extra); completed = true; event(EV_PLAYBACK); return true; });
            p.setOnPreparedListener(mp -> {
                synchronized (Recordings.class) {
                    if (mp != player) return;
                    prepared = true;
                    if (pendingSeek > 0) mp.seekTo(pendingSeek);
                    if (pendingSpeed != 1f) {
                        try { mp.setPlaybackParams(mp.getPlaybackParams().setSpeed(pendingSpeed)); } catch (Exception e) { Log.w(TAG, "speed: " + e); }
                    }
                    if (pendingStart) { requestFocus(); mp.start(); } else if (mp.isPlaying()) mp.pause();
                }
                event(EV_PLAYBACK);
            });
            player = p;
            playing = uri;
            completed = false;
            prepared = false;
            pendingStart = true;
            pendingSeek = posMs;
            pendingSpeed = 1f;
            p.prepareAsync();
            event(EV_PLAYBACK);
            return true;
        } catch (Exception e) {
            Log.w(TAG, "play: " + e);
            if (player != null) { try { player.release(); } catch (Exception x) { } player = null; playing = ""; }
            return false;
        }
    }

    static synchronized void pause() {
        if (player == null) return;
        if (!prepared) { pendingStart = false; event(EV_PLAYBACK); return; }
        if (player.isPlaying()) { player.pause(); abandonFocus(); event(EV_PLAYBACK); }
    }

    static synchronized void resume() {
        if (player == null) return;
        if (!prepared) { pendingStart = true; event(EV_PLAYBACK); return; }
        if (!player.isPlaying()) {
            if (completed) { player.seekTo(0); completed = false; }
            requestFocus();
            player.start();
            event(EV_PLAYBACK);
        }
    }

    static synchronized void seek(int ms) {
        if (player == null) return;
        if (!prepared) { pendingSeek = ms; return; }
        player.seekTo(ms); completed = false;
    }

    /** 1, 1.5, 2. Applying params to a paused player starts it, so re-pause. */
    static synchronized void speed(float s) {
        if (player == null) return;
        if (!prepared) { pendingSpeed = s; return; }
        try {
            boolean was = player.isPlaying();
            PlaybackParams pp = player.getPlaybackParams();
            player.setPlaybackParams(pp.setSpeed(s));
            if (!was) player.pause();
        } catch (Exception e) { Log.w(TAG, "speed: " + e); }
    }

    static synchronized void stop() {
        if (player != null) {
            try { player.release(); } catch (Exception e) { }
            player = null;
            playing = "";
            prepared = false;
            abandonFocus();
            event(EV_PLAYBACK);
        }
    }

    /** Polled by Rust while a row is playing: posMs, durationMs, playing(1/0), completed(1/0).
     *  While preparing, reports the pending position and intent to play. */
    static synchronized long[] position() {
        if (player == null) return new long[] { 0, 0, 0, 0 };
        if (!prepared) return new long[] { pendingSeek, 0, pendingStart && !completed ? 1 : 0, completed ? 1 : 0 };
        try {
            return new long[] { player.getCurrentPosition(), player.getDuration(), player.isPlaying() ? 1 : 0, completed ? 1 : 0 };
        } catch (Exception e) {
            return new long[] { 0, 0, 0, 1 };
        }
    }

    static synchronized String playingUri() { return playing; }

    // ── waveform ────────────────────────────────────────────────────────────

    private static File waveFile(String name, long size, int buckets) {
        File dir = new File(ctx.getCacheDir(), "waveforms");
        dir.mkdirs();
        return new File(dir, Integer.toHexString((name + "|" + size).hashCode()) + "-" + buckets + ".bin");
    }

    /**
     * `buckets` peak amplitudes (0..255) if cached; otherwise null, and a
     * decode starts on the worker thread (EV_WAVEFORM when it lands).
     */
    static byte[] waveform(String uri, String name, long size, int buckets) {
        File f = waveFile(name, size, buckets);
        if (f.isFile()) {
            try { return Files.readAllBytes(f.toPath()); } catch (Exception e) { }
        }
        String key = f.getName();
        synchronized (decoding) {
            if (!decoding.add(key)) return null;
        }
        worker.post(() -> {
            try {
                byte[] w = decodePeaks(Uri.parse(uri), buckets);
                if (w != null) {
                    File tmp = new File(f.getPath() + ".tmp");
                    try (FileOutputStream o = new FileOutputStream(tmp)) { o.write(w); }
                    if (!tmp.renameTo(f)) tmp.delete();
                }
            } catch (Exception e) {
                Log.w(TAG, "waveform: " + e);
            } finally {
                synchronized (decoding) { decoding.remove(key); }
                event(EV_WAVEFORM);
            }
        });
        return null;
    }

    private static byte[] decodePeaks(Uri uri, int buckets) throws Exception {
        MediaExtractor ex = new MediaExtractor();
        MediaCodec codec = null;
        try {
            ex.setDataSource(ctx, uri, null);
            int track = -1;
            MediaFormat fmt = null;
            for (int i = 0; i < ex.getTrackCount(); i++) {
                MediaFormat f = ex.getTrackFormat(i);
                String m = f.getString(MediaFormat.KEY_MIME);
                if (m != null && m.startsWith("audio/")) { track = i; fmt = f; break; }
            }
            if (track < 0) return null;
            long durUs = fmt.containsKey(MediaFormat.KEY_DURATION) ? fmt.getLong(MediaFormat.KEY_DURATION) : 0;
            if (durUs <= 0) return null;
            ex.selectTrack(track);
            String mime = fmt.getString(MediaFormat.KEY_MIME);
            int[] peak = new int[buckets];
            if ("audio/raw".equals(mime)) {
                // WAV: PCM 16-bit straight from the extractor.
                ByteBuffer buf = ByteBuffer.allocate(1 << 16);
                while (true) {
                    int n = ex.readSampleData(buf, 0);
                    if (n < 0) break;
                    accumulate(buf, 0, n, ex.getSampleTime(), durUs, peak);
                    ex.advance();
                }
            } else {
                codec = MediaCodec.createDecoderByType(mime);
                codec.configure(fmt, null, null, 0);
                codec.start();
                MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
                boolean inEos = false;
                while (true) {
                    if (!inEos) {
                        int in = codec.dequeueInputBuffer(10_000);
                        if (in >= 0) {
                            ByteBuffer ib = codec.getInputBuffer(in);
                            int n = ex.readSampleData(ib, 0);
                            if (n < 0) {
                                codec.queueInputBuffer(in, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM);
                                inEos = true;
                            } else {
                                codec.queueInputBuffer(in, 0, n, ex.getSampleTime(), 0);
                                ex.advance();
                            }
                        }
                    }
                    int out = codec.dequeueOutputBuffer(info, 10_000);
                    if (out >= 0) {
                        ByteBuffer ob = codec.getOutputBuffer(out);
                        if (ob != null && info.size > 0) accumulate(ob, info.offset, info.size, info.presentationTimeUs, durUs, peak);
                        codec.releaseOutputBuffer(out, false);
                        if ((info.flags & MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0) break;
                    }
                }
            }
            int max = 1;
            for (int p : peak) max = Math.max(max, p);
            byte[] w = new byte[buckets];
            for (int i = 0; i < buckets; i++) w[i] = (byte) Math.min(255, peak[i] * 255 / max);
            return w;
        } finally {
            if (codec != null) { try { codec.stop(); } catch (Exception e) { } codec.release(); }
            ex.release();
        }
    }

    /** Peak |sample| of a PCM-16 chunk into the bucket of its timestamp. */
    private static void accumulate(ByteBuffer b, int off, int len, long tUs, long durUs, int[] peak) {
        ByteBuffer s = b.duplicate().order(ByteOrder.LITTLE_ENDIAN);
        s.position(off);
        s.limit(off + len);
        int i = (int) Math.max(0, Math.min(peak.length - 1, tUs * peak.length / durUs));
        int p = peak[i];
        while (s.remaining() >= 2) p = Math.max(p, Math.abs((int) s.getShort()));
        peak[i] = p;
    }

    // ── share / open / trash ────────────────────────────────────────────────

    static boolean share(String[] uris, String mime) {
        Activity a = LauncherActivity.live();
        if (a == null || uris.length == 0) return false;
        Intent i;
        if (uris.length == 1) {
            i = new Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, Uri.parse(uris[0]));
        } else {
            ArrayList<Uri> list = new ArrayList<>();
            for (String u : uris) list.add(Uri.parse(u));
            i = new Intent(Intent.ACTION_SEND_MULTIPLE).putParcelableArrayListExtra(Intent.EXTRA_STREAM, list);
        }
        i.setType(mime == null || mime.isEmpty() ? "audio/*" : mime);
        ClipData clip = ClipData.newRawUri("", Uri.parse(uris[0]));
        for (int k = 1; k < uris.length; k++) clip.addItem(new ClipData.Item(Uri.parse(uris[k])));
        i.setClipData(clip);
        i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        Intent chooser = Intent.createChooser(i, null);
        a.runOnUiThread(() -> {
            try { a.startActivity(chooser); } catch (Exception e) { Log.w(TAG, "share: " + e); }
        });
        return true;
    }

    static boolean open(String uri, String mime) {
        Activity a = LauncherActivity.live();
        if (a == null) return false;
        Intent i = new Intent(Intent.ACTION_VIEW).setDataAndType(Uri.parse(uri), mime == null || mime.isEmpty() ? "audio/*" : mime);
        i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        Intent chooser = Intent.createChooser(i, null);
        a.runOnUiThread(() -> {
            try { a.startActivity(chooser); } catch (Exception e) { Log.w(TAG, "open: " + e); }
        });
        return true;
    }

    /**
     * One system trash (or permanent delete) request for MediaStore URIs;
     * Android shows its own confirmation. Non-MediaStore URIs are refused
     * (returns false) — the UI only offers this for MediaStore rows.
     */
    static boolean trash(String[] uris, boolean permanent) {
        Activity a = LauncherActivity.live();
        if (a == null || uris.length == 0) return false;
        ArrayList<Uri> list = new ArrayList<>();
        for (String u : uris) {
            if (!u.startsWith("content://media/")) return false;
            list.add(Uri.parse(u));
        }
        try {
            ContentResolver cr = ctx.getContentResolver();
            PendingIntent pi = permanent ? MediaStore.createDeleteRequest(cr, list) : MediaStore.createTrashRequest(cr, list, true);
            a.runOnUiThread(() -> {
                try { a.startIntentSenderForResult(pi.getIntentSender(), REQ_TRASH, null, 0, 0, 0); }
                catch (Exception e) { Log.w(TAG, "trash request: " + e); event(EV_TRASH_CANCELLED); }
            });
            return true;
        } catch (Exception e) {
            Log.w(TAG, "trash: " + e);
            return false;
        }
    }

    // ── Phone app recording settings ────────────────────────────────────────

    /**
     * Candidate entry points for the Phone app's call-recording settings.
     * [Unverified on device] Neither is documented; only an exported,
     * resolvable activity is used, else the UI hides the link.
     */
    private static final String[][] PHONE_SETTINGS = {
            { "com.android.dialer", "com.android.dialer.app.settings.DialerSettingsActivity" },
            { "com.android.dialer", "com.android.dialer.callrecord.impl.CallRecordingSettingsActivity" },
    };

    private static Intent phoneSettingsIntent() {
        PackageManager pm = ctx.getPackageManager();
        for (String[] c : PHONE_SETTINGS) {
            try {
                ActivityInfo ai = pm.getActivityInfo(new ComponentName(c[0], c[1]), PackageManager.ComponentInfoFlags.of(0));
                if (ai.exported && ai.enabled) return new Intent().setComponent(new ComponentName(c[0], c[1])).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            } catch (Exception e) { }
        }
        return null;
    }

    static boolean hasPhoneSettings() { return phoneSettingsIntent() != null; }

    static boolean openPhoneSettings() {
        Intent i = phoneSettingsIntent();
        if (i == null) return false;
        try { ctx.startActivity(i); return true; } catch (Exception e) { Log.w(TAG, "phone settings: " + e); return false; }
    }
}
