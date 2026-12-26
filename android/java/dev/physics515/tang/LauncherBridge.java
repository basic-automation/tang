package dev.physics515.tang;

import android.app.AlarmManager;
import android.app.WallpaperManager;
import android.content.ActivityNotFoundException;
import android.content.BroadcastReceiver;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ApplicationInfo;
import android.content.pm.InstallSourceInfo;
import android.content.pm.LauncherActivityInfo;
import android.content.pm.LauncherApps;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.content.pm.ServiceInfo;
import android.content.pm.ShortcutInfo;
import android.content.pm.verify.domain.DomainVerificationManager;
import android.content.pm.verify.domain.DomainVerificationUserState;
import android.content.res.Configuration;
import android.content.res.Resources;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Rect;
import android.graphics.drawable.Drawable;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.Process;
import android.os.UserHandle;
import android.os.UserManager;
import android.provider.AlarmClock;
import android.provider.MediaStore;
import android.provider.Settings;
import android.util.Log;

import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.HashMap;
import java.util.List;

/**
 * Thin, static data/actions bridge for the Rust launcher. Holds only the
 * Application context. Every method is called from Rust over JNI; keep the
 * signatures in sync with crates/android-bridge (self_test checks them).
 */
public final class LauncherBridge {
    private static final String TAG = "tang";
    private static Context ctx;
    private static LauncherApps la;
    private static UserManager um;
    private static PackageManager pm;
    private static Handler handler;

    private LauncherBridge() {}

    static native void nativeAppsChanged();
    static native void nativePackageRemoved(String pkg, long serial);
    static native void nativeThemeChanged();
    static native void nativeLowdownChanged();

    /** Night mode of the activity's latest Configuration (set by LauncherActivity). */
    private static volatile boolean night;

    public static synchronized void attach(Context context) {
        if (ctx != null) return;
        ctx = context.getApplicationContext();
        la = ctx.getSystemService(LauncherApps.class);
        um = ctx.getSystemService(UserManager.class);
        pm = ctx.getPackageManager();
        Recordings.attach(ctx);
        Contacts.attach(ctx);
        ThemeImport.attach(ctx);
        ReadAloud.attach(ctx);
        HandlerThread t = new HandlerThread("launcher-bridge");
        t.start();
        handler = new Handler(t.getLooper());
        la.registerCallback(new LauncherApps.Callback() {
            // Only real uninstalls arrive here (updates are onPackageChanged).
            @Override public void onPackageRemoved(String p, UserHandle u) { nativePackageRemoved(p, um.getSerialNumberForUser(u)); }
            @Override public void onPackageAdded(String p, UserHandle u) { nativeAppsChanged(); }
            @Override public void onPackageChanged(String p, UserHandle u) { nativeAppsChanged(); }
            @Override public void onPackagesAvailable(String[] p, UserHandle u, boolean r) { nativeAppsChanged(); }
            @Override public void onPackagesUnavailable(String[] p, UserHandle u, boolean r) { nativeAppsChanged(); }
            @Override public void onPackagesSuspended(String[] p, UserHandle u) { nativeAppsChanged(); }
            @Override public void onPackagesUnsuspended(String[] p, UserHandle u) { nativeAppsChanged(); }
            @Override public void onShortcutsChanged(String p, List<ShortcutInfo> s, UserHandle u) { nativeAppsChanged(); }
        }, handler);
        IntentFilter f = new IntentFilter();
        f.addAction(Intent.ACTION_MANAGED_PROFILE_AVAILABLE);
        f.addAction(Intent.ACTION_MANAGED_PROFILE_UNAVAILABLE);
        f.addAction(Intent.ACTION_MANAGED_PROFILE_UNLOCKED);
        f.addAction(Intent.ACTION_MANAGED_PROFILE_ADDED);
        f.addAction(Intent.ACTION_MANAGED_PROFILE_REMOVED);
        f.addAction(Intent.ACTION_PROFILE_AVAILABLE);
        f.addAction(Intent.ACTION_PROFILE_UNAVAILABLE);
        ctx.registerReceiver(new BroadcastReceiver() {
            @Override public void onReceive(Context c, Intent i) { nativeAppsChanged(); }
        }, f, null, handler, Context.RECEIVER_NOT_EXPORTED);
        night = isNight(ctx.getResources().getConfiguration());
        // Event-driven only (no polling). The Monet overlay can land after this
        // fires, so Rust also re-checks (by hash) on resume and config change.
        try {
            WallpaperManager.getInstance(ctx).addOnColorsChangedListener(
                    (colors, which) -> nativeThemeChanged(), handler);
        } catch (Exception e) { Log.w(TAG, "wallpaper listener: " + e); }
    }

    // ── theme ───────────────────────────────────────────────────────────────

    /**
     * Decode a raster image (PNG / WebP / JPEG / AVIF via ImageDecoder) to
     * {w, h, argb…}, or null.
     */
    public static int[] decodeArgb(byte[] data) {
        try {
            android.graphics.ImageDecoder.Source src = android.graphics.ImageDecoder.createSource(java.nio.ByteBuffer.wrap(data));
            Bitmap bm = android.graphics.ImageDecoder.decodeBitmap(src, (d, info, s) -> d.setAllocator(android.graphics.ImageDecoder.ALLOCATOR_SOFTWARE));
            int w = bm.getWidth(), h = bm.getHeight();
            int[] out = new int[2 + w * h];
            out[0] = w;
            out[1] = h;
            bm.getPixels(out, 2, w, 0, 0, w, h);
            bm.recycle();
            return out;
        } catch (Exception e) {
            Log.w(TAG, "decode: " + e);
            return null;
        }
    }

    /**
     * Set the system wallpaper from ARGB pixels. which: 1 home, 2 lock, 3 both.
     * Needs SET_WALLPAPER (normal permission). Home is kept in step with the
     * theme in effect (called off the UI thread, deduped); lock only on request.
     */
    public static boolean setSystemWallpaper(java.nio.ByteBuffer rgba, int w, int h, int which) {
        Bitmap bm = null;
        try {
            // Opaque RGBA from Rust, read in place: no int[] on the Java heap.
            bm = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
            bm.copyPixelsFromBuffer(rgba);
            int flags = ((which & 1) != 0 ? WallpaperManager.FLAG_SYSTEM : 0) | ((which & 2) != 0 ? WallpaperManager.FLAG_LOCK : 0);
            WallpaperManager.getInstance(ctx).setBitmap(bm, null, true, flags);
            return true;
        } catch (Exception | OutOfMemoryError e) {
            Log.w(TAG, "setSystemWallpaper: " + e);
            return false;
        } finally {
            if (bm != null) bm.recycle();
        }
    }

    /** Id of the current wallpaper on `which` (1 home, 2 lock), or -1. */
    public static int getWallpaperId(int which) {
        try {
            int flag = which == 2 ? WallpaperManager.FLAG_LOCK : WallpaperManager.FLAG_SYSTEM;
            return WallpaperManager.getInstance(ctx).getWallpaperId(flag);
        } catch (Exception e) {
            Log.w(TAG, "getWallpaperId: " + e);
            return -1;
        }
    }

    /** "All files access" settings page for Tang: the only way an app can
     *  read a wallpaper it didn't set on Android 13+. Skipped if granted. */
    public static void requestAllFilesAccess() {
        if (android.os.Build.VERSION.SDK_INT < 30 || android.os.Environment.isExternalStorageManager()) return;
        try {
            Intent i = new Intent(android.provider.Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                    android.net.Uri.parse("package:" + ctx.getPackageName()));
            i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            ctx.startActivity(i);
        } catch (Exception e) {
            Log.w(TAG, "requestAllFilesAccess: " + e);
        }
    }

    /** Copy the current home wallpaper to `path` (theme presets: adopt an
     *  external change). The original file if readable, else the drawable
     *  rendered at most 2560 px on the long side as PNG. False for a live
     *  wallpaper or no access. */
    public static boolean copySystemWallpaper(String path) {
        WallpaperManager wm = WallpaperManager.getInstance(ctx);
        java.io.File out = new java.io.File(path);
        java.io.File tmp = new java.io.File(path + ".tmp");
        try {
            if (wm.getWallpaperInfo() != null) return false; // live wallpaper: no bitmap
            if (out.getParentFile() != null) out.getParentFile().mkdirs();
            try (android.os.ParcelFileDescriptor pfd = wm.getWallpaperFile(WallpaperManager.FLAG_SYSTEM)) {
                if (pfd != null) {
                    try (java.io.FileInputStream in = new java.io.FileInputStream(pfd.getFileDescriptor());
                         java.io.FileOutputStream os = new java.io.FileOutputStream(tmp)) {
                        byte[] buf = new byte[65536];
                        int n;
                        while ((n = in.read(buf)) > 0) os.write(buf, 0, n);
                    }
                    return tmp.renameTo(out);
                }
            } catch (Exception e) {
                Log.w(TAG, "copySystemWallpaper file: " + e);
            }
            Drawable d = wm.getDrawable();
            if (d == null) return false;
            int w = Math.max(1, d.getIntrinsicWidth()), h = Math.max(1, d.getIntrinsicHeight());
            float k = Math.min(1f, 2560f / Math.max(w, h));
            int bw = Math.max(1, Math.round(w * k)), bh = Math.max(1, Math.round(h * k));
            Bitmap bm = Bitmap.createBitmap(bw, bh, Bitmap.Config.ARGB_8888);
            try {
                Canvas c = new Canvas(bm);
                d.setBounds(0, 0, bw, bh);
                d.draw(c);
                try (java.io.FileOutputStream os = new java.io.FileOutputStream(tmp)) {
                    if (!bm.compress(Bitmap.CompressFormat.PNG, 100, os)) return false;
                }
            } finally {
                bm.recycle();
            }
            return tmp.renameTo(out);
        } catch (Exception | OutOfMemoryError e) {
            Log.w(TAG, "copySystemWallpaper: " + e);
            tmp.delete();
            return false;
        }
    }

    private static volatile boolean articleAwake, readingAwake;
    /** Article page open (from Rust). */
    public static void setArticleAwake(boolean on) { articleAwake = on; applyAwake(); }
    /** Read aloud playing (from ReadAloud.publish). */
    static void setReadingAwake(boolean on) { if (readingAwake == on) return; readingAwake = on; applyAwake(); }
    private static void applyAwake() {
        android.app.Activity a = LauncherActivity.live();
        if (a == null) return;
        final boolean on = articleAwake && readingAwake;
        a.runOnUiThread(() -> {
            if (on) a.getWindow().addFlags(android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            else a.getWindow().clearFlags(android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        });
    }

    /** Dark status/nav bar icons on a light theme (Phase 5 bundles). */
    public static void setLightBars(boolean light) {
        android.app.Activity a = LauncherActivity.live();
        if (a == null) return;
        a.runOnUiThread(() -> {
            try {
                android.view.WindowInsetsController c = a.getWindow().getInsetsController();
                if (c == null) return;
                int m = android.view.WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS | android.view.WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
                c.setSystemBarsAppearance(light ? m : 0, m);
            } catch (Exception e) { Log.w(TAG, "setLightBars: " + e); }
        });
    }

    /** Theme picker "Import…" (SAF folder picker). */
    // Read this thang (ReadAloud.java). All return at once; work runs on the read-aloud thread.
    public static boolean speakStart(String chunks, int from, float rate, String voice, String title, String artist) { return ReadAloud.start(chunks, from, rate, voice, title, artist); }
    public static void speakPause() { ReadAloud.pause(); }
    public static void speakResume() { ReadAloud.resume(); }
    public static void speakStop() { ReadAloud.stop(); }
    public static String speakPoll() { return ReadAloud.poll(); }
    public static String speakVoices() { return ReadAloud.voices(); }
    public static void speakSample(String id, String text) { ReadAloud.sample(id, text); }
    public static void speakSampleStop() { ReadAloud.sampleStop(); }

    public static boolean themeImportPick() { return ThemeImport.pick(); }
    public static boolean calImportPick() { return CalendarImport.pick(); }
    static void themeImportReady() { nativeThemeChanged(); }

    /** Bytes of an APK asset (theme bundle wallpapers), or null. */
    public static byte[] assetBytes(String path) {
        try (java.io.InputStream in = ctx.getAssets().open(path)) {
            return in.readAllBytes();
        } catch (Exception e) {
            Log.w(TAG, "asset " + path + ": " + e);
            return null;
        }
    }

    static boolean isNight(Configuration c) {
        return (c.uiMode & Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES;
    }

    /** From LauncherActivity.onCreate / onConfigurationChanged. */
    static void configurationChanged(Configuration c) {
        boolean n = isNight(c);
        boolean changed = n != night;
        night = n;
        // Always notify: wallpaper colour overlays also arrive as config changes;
        // Rust compares a hash and does nothing if the palettes are the same.
        nativeThemeChanged();
        if (changed) Log.i(TAG, "night mode -> " + n);
    }

    public static boolean nightMode() { return night; }

    /** Set by LauncherActivity.onCreate from Display.isWideColorGamut(). */
    static volatile boolean wideColorGamut;
    public static boolean wideColorGamut() { return wideColorGamut; }

    static final int[] TONES = {0, 10, 50, 100, 200, 300, 400, 500, 600, 700, 800, 900, 1000};
    static final String[] PALETTES = {"accent1", "accent2", "accent3", "neutral1", "neutral2"};

    /** system_{accent1,accent2,accent3,neutral1,neutral2}_{TONES} as 65 ARGB ints, or null. */
    public static int[] monetColors() {
        if (Build.VERSION.SDK_INT < 31) return null;
        Resources r = ctx.getResources();
        int[] out = new int[PALETTES.length * TONES.length];
        int i = 0;
        for (String p : PALETTES) {
            for (int t : TONES) {
                int id = r.getIdentifier("system_" + p + "_" + t, "color", "android");
                if (id == 0) { Log.w(TAG, "missing system_" + p + "_" + t); return null; }
                out[i++] = ctx.getColor(id);
            }
        }
        return out;
    }

    /** Primary colour of the system wallpaper as 0xRRGGBB, or -1 if unavailable. */
    public static long wallpaperSeed() {
        try {
            android.app.WallpaperColors wc = WallpaperManager.getInstance(ctx)
                    .getWallpaperColors(WallpaperManager.FLAG_SYSTEM);
            if (wc == null) return -1;
            return wc.getPrimaryColor().toArgb() & 0xffffffL;
        } catch (RuntimeException e) {
            Log.w(TAG, "wallpaperSeed: " + e);
            return -1;
        }
    }

    /** Wallpaper primary, secondary, tertiary as 0xRRGGBB; -1 where absent. */
    public static long[] wallpaperSeeds() {
        long[] out = {-1, -1, -1};
        try {
            android.app.WallpaperColors wc = WallpaperManager.getInstance(ctx)
                    .getWallpaperColors(WallpaperManager.FLAG_SYSTEM);
            if (wc == null) return out;
            android.graphics.Color[] cs = {wc.getPrimaryColor(), wc.getSecondaryColor(), wc.getTertiaryColor()};
            for (int i = 0; i < 3; i++) if (cs[i] != null) out[i] = cs[i].toArgb() & 0xffffffL;
        } catch (RuntimeException e) {
            Log.w(TAG, "wallpaperSeeds: " + e);
        }
        return out;
    }

    /**
     * Whether the system wallpaper is dark: 1 dark, 0 light, -1 unknown.
     * Uses WallpaperColors' HINT_SUPPORTS_DARK_THEME / HINT_SUPPORTS_DARK_TEXT,
     * falling back to the primary colour's luminance.
     */
    public static int wallpaperDark() {
        try {
            android.app.WallpaperColors wc = WallpaperManager.getInstance(ctx)
                    .getWallpaperColors(WallpaperManager.FLAG_SYSTEM);
            if (wc == null) return -1;
            int hints = wc.getColorHints();
            if ((hints & android.app.WallpaperColors.HINT_SUPPORTS_DARK_THEME) != 0) return 1;
            if ((hints & android.app.WallpaperColors.HINT_SUPPORTS_DARK_TEXT) != 0) return 0;
            return wc.getPrimaryColor().luminance() < 0.5f ? 1 : 0;
        } catch (RuntimeException e) {
            Log.w(TAG, "wallpaperDark: " + e);
            return -1;
        }
    }

    /**
     * Ask the system to turn a paused / stopped profile back on (the system may
     * show its own confirmation or credential prompt). Allowed for the default
     * launcher. Returns true if the request was accepted.
     */
    /** A profile's apps can launch: running, unlocked and not in quiet mode. */
    private static boolean profileUsable(UserHandle u) {
        return um.isUserRunning(u) && um.isUserUnlocked(u) && !um.isQuietModeEnabled(u);
    }

    /** Live check for one profile (true for the launcher's own profile / unknown). */
    public static boolean profileAvailable(long serial) {
        try {
            UserHandle u = user(serial);
            if (u == null || u.equals(Process.myUserHandle())) return true;
            return profileUsable(u);
        } catch (RuntimeException e) {
            Log.w(TAG, "profileAvailable: " + e);
            return true;
        }
    }

    /**
     * Hash of every profile's usable state. Stopping a profile sends no
     * broadcast an app can receive, so the launcher compares this on resume.
     */
    public static long profileStateHash() {
        long h = 17;
        try {
            for (UserHandle u : la.getProfiles()) {
                h = h * 31 + um.getSerialNumberForUser(u);
                h = h * 31 + (profileUsable(u) ? 1 : 0);
            }
        } catch (RuntimeException e) {
            Log.w(TAG, "profileStateHash: " + e);
        }
        return h;
    }

    // ── permission state (Permissions tab, "offline" / "no sensors") ───────

    /** Tracked permissions with a single manifest name: wire name, permission. */
    private static final String[][] SIMPLE_PERMS = {
        {"network", "android.permission.INTERNET"},
        {"sensors", "android.permission.OTHER_SENSORS"}, // GrapheneOS
        {"camera", "android.permission.CAMERA"},
        {"microphone", "android.permission.RECORD_AUDIO"},
        {"notifications", "android.permission.POST_NOTIFICATIONS"},
        {"contacts", "android.permission.READ_CONTACTS"},
    };
    private static final String[] NEARBY_PERMS = {
        "android.permission.BLUETOOTH_SCAN", "android.permission.BLUETOOTH_CONNECT",
        "android.permission.BLUETOOTH_ADVERTISE", "android.permission.NEARBY_WIFI_DEVICES",
        "android.permission.UWB_RANGING",
    };

    /**
     * `name=on|fg|off` for each tracked permission the package requests, from
     * requestedPermissionsFlags (no extra binder call). Only permissions it
     * requests are reported, so "offline" never lists apps without INTERNET.
     */
    static ArrayList<String> permStates(PackageInfo p) {
        ArrayList<String> out = new ArrayList<>();
        String[] req = p.requestedPermissions;
        if (req == null) return out;
        int[] f = p.requestedPermissionsFlags;
        HashMap<String, Boolean> g = new HashMap<>();
        for (int i = 0; i < req.length; i++) {
            g.put(req[i], f != null && i < f.length && (f[i] & PackageInfo.REQUESTED_PERMISSION_GRANTED) != 0);
        }
        for (String[] sp : SIMPLE_PERMS) {
            Boolean on = g.get(sp[1]);
            if (on != null) out.add(sp[0] + "=" + (on ? "on" : "off"));
        }
        Boolean fine = g.get("android.permission.ACCESS_FINE_LOCATION");
        Boolean coarse = g.get("android.permission.ACCESS_COARSE_LOCATION");
        if (fine != null || coarse != null) {
            boolean fg = Boolean.TRUE.equals(fine) || Boolean.TRUE.equals(coarse);
            boolean bg = Boolean.TRUE.equals(g.get("android.permission.ACCESS_BACKGROUND_LOCATION"));
            out.add("location=" + (!fg ? "off" : bg ? "on" : "fg"));
        }
        Boolean nearby = null;
        for (String n : NEARBY_PERMS) {
            Boolean on = g.get(n);
            if (on != null) nearby = Boolean.TRUE.equals(nearby) || on;
        }
        if (nearby != null) out.add("nearby=" + (nearby ? "on" : "off"));
        return out;
    }

    /**
     * Hash of the tracked permission states of the launcher profile's apps.
     * Permission changes send no broadcast to a launcher, so it is compared on
     * resume (one getPackageInfo per launchable package).
     */
    public static long permStateHash() {
        long h = 17;
        try {
            HashSet<String> pkgs = new HashSet<>();
            for (LauncherActivityInfo a : la.getActivityList(null, Process.myUserHandle())) pkgs.add(a.getComponentName().getPackageName());
            ArrayList<String> sorted = new ArrayList<>(pkgs);
            java.util.Collections.sort(sorted);
            for (String pkg : sorted) {
                try {
                    PackageInfo p = pm.getPackageInfo(pkg, PackageManager.PackageInfoFlags.of(PackageManager.GET_PERMISSIONS));
                    h = h * 31 + pkg.hashCode();
                    for (String r : permStates(p)) h = h * 31 + r.hashCode();
                } catch (Exception e) { }
            }
        } catch (RuntimeException e) {
            Log.w(TAG, "permStateHash: " + e);
        }
        return h;
    }

    /** "Pause work apps": quiet mode on for the profile (the launcher must be default home). */
    public static boolean pauseProfile(long serial) {
        try {
            UserHandle u = user(serial);
            if (u == null) return false;
            um.requestQuietModeEnabled(true, u);
            return true;
        } catch (RuntimeException e) {
            Log.w(TAG, "pauseProfile: " + e);
            return false;
        }
    }

    public static boolean unpauseProfile(long serial) {
        try {
            UserHandle u = user(serial);
            if (u == null) return false;
            um.requestQuietModeEnabled(false, u);
            return true;
        } catch (RuntimeException e) {
            Log.w(TAG, "unpauseProfile: " + e);
            return false;
        }
    }

    /** The Private Space profile, or null (none, or pre-Android 15). */
    private static UserHandle privateProfile() {
        for (UserHandle u : la.getProfiles()) {
            if (!u.equals(Process.myUserHandle()) && isPrivate(u)) return u;
        }
        return null;
    }

    /** Private Space state: -1 none, 0 unlocked, 1 locked (quiet / stopped). */
    public static int privateSpaceState() {
        try {
            UserHandle u = privateProfile();
            if (u == null) return -1;
            return profileUsable(u) ? 0 : 1;
        } catch (RuntimeException e) {
            Log.w(TAG, "privateSpaceState: " + e);
            return -1;
        }
    }

    /**
     * Lock (quiet mode on) or unlock Private Space. Allowed for the default
     * launcher (requestQuietModeEnabled: MODIFY_QUIET_MODE or default home).
     * Unlocking may show the system credential prompt (returns false while it
     * is pending). True only when the system applied the change.
     */
    public static boolean setPrivateLocked(boolean lock) {
        try {
            UserHandle u = privateProfile();
            if (u == null) return false;
            boolean ok = um.requestQuietModeEnabled(lock, u);
            Log.i(TAG, "setPrivateLocked(" + lock + ") -> " + ok);
            // Accepted only when the system says so. An unlock returns false while it
            // waits for the credential prompt; PROFILE_AVAILABLE then relists.
            return ok;
        } catch (SecurityException e) {
            Log.w(TAG, "setPrivateLocked: not allowed: " + e);
            return false;
        } catch (RuntimeException e) {
            Log.w(TAG, "setPrivateLocked: " + e);
            return false;
        }
    }

    /** Running as a secondary (non-system) user: offer "End session". */
    public static boolean isSecondaryUser() {
        try { return !um.isSystemUser(); } catch (RuntimeException e) { return false; }
    }

    private static UserHandle user(long serial) {
        return um.getUserForSerialNumber(serial);
    }

    // ── app list ────────────────────────────────────────────────────────────

    /** Bits of the flags column. */
    static final int WORK = 1, QUIET = 2, SYSTEM = 4, PRIVATE = 8, UPDATED_SYSTEM = 16;
    static final int STRIDE = 7;

    /** Flat stride-7 (joined by U+001F): serial, pkg, cls, label, flags, lastUpdateTime, appLabel. */
    public static String listApps() {
        ArrayList<String> out = new ArrayList<>();
        UserHandle me = Process.myUserHandle();
        for (UserHandle u : la.getProfiles()) {
            long serial = um.getSerialNumberForUser(u);
            int uf = 0;
            if (!u.equals(me)) {
                if (isPrivate(u)) uf |= PRIVATE; else uf |= WORK;
            }
            // Paused (quiet mode) OR stopped/locked: either way its apps can't
            // launch until the profile is turned back on.
            if (!u.equals(me) && !profileUsable(u)) uf |= QUIET;
            for (LauncherActivityInfo a : la.getActivityList(null, u)) {
                ApplicationInfo ai = a.getApplicationInfo();
                int fl = uf | ((ai.flags & ApplicationInfo.FLAG_SYSTEM) != 0 ? SYSTEM : 0)
                        | ((ai.flags & ApplicationInfo.FLAG_UPDATED_SYSTEM_APP) != 0 ? UPDATED_SYSTEM : 0);
                ComponentName cn = a.getComponentName();
                String appLabel = "";
                try { appLabel = String.valueOf(ai.loadLabel(pm)); } catch (Exception e) { }
                out.add(Long.toString(serial));
                out.add(cn.getPackageName());
                out.add(cn.getClassName());
                out.add(String.valueOf(a.getLabel()));
                out.add(Integer.toString(fl));
                out.add(Long.toString(lastUpdate(cn.getPackageName())));
                out.add(appLabel);
            }
        }
        String joined = join(out);
        // Reading every app's label builds a Resources (native AssetManager +
        // ApkAssets) per package; they sit in ResourcesManager's weak cache
        // until a GC (~6.6 MB native on the 10a, heapprofd 2026-11-30). Hint
        // one off the UI thread so they go now instead of whenever.
        new Thread(() -> { Runtime.getRuntime().gc(); System.runFinalization(); }, "tang-labels-gc").start();
        return joined;
    }

    /** Fields joined by U+001F: one JNI string instead of thousands of local refs. */
    private static String join(List<String> fields) {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < fields.size(); i++) {
            if (i > 0) sb.append('\u001f');
            String f = fields.get(i);
            sb.append(f == null ? "" : f.replace('\u001f', ' '));
        }
        return sb.toString();
    }

    private static boolean isPrivate(UserHandle u) {
        if (Build.VERSION.SDK_INT < 35) return false;
        try {
            return "android.os.usertype.profile.PRIVATE".equals(la.getLauncherUserInfo(u).getUserType());
        } catch (Throwable t) { return false; }
    }

    private static long lastUpdate(String pkg) {
        try { return pm.getPackageInfo(pkg, 0).lastUpdateTime; } catch (Exception e) { return 0; }
    }

    // ── metadata (batched: one query per role / type for the whole device) ─

    private static final class Meta {
        final ArrayList<String> out = new ArrayList<>();
        /** Package-level row from a current-user intent query (serial left empty). */
        void add(String pkg, String source, String word) { add(null, pkg, source, word); }
        /** Row for one profile's copy of `pkg`. */
        void add(Long serial, String pkg, String source, String word) {
            if (pkg == null || word == null || word.isEmpty()) return;
            out.add(serial == null ? "" : serial.toString()); out.add(pkg); out.add(source); out.add(word);
        }
    }

    private static final String GMS = "com.google.android.gms";
    private static final String C2DM = "com.google.android.c2dm.permission.RECEIVE";

    private static void activities(Meta m, String source, String word, Intent i) {
        try {
            HashSet<String> seen = new HashSet<>();
            for (ResolveInfo r : pm.queryIntentActivities(i, PackageManager.ResolveInfoFlags.of(PackageManager.MATCH_ALL))) {
                String p = r.activityInfo.packageName;
                if (seen.add(p)) m.add(p, source, word);
            }
        } catch (Exception e) { Log.w(TAG, "query " + word + ": " + e); }
    }

    private static void services(Meta m, String source, String word, Intent i) {
        try {
            HashSet<String> seen = new HashSet<>();
            for (ResolveInfo r : pm.queryIntentServices(i, PackageManager.ResolveInfoFlags.of(PackageManager.MATCH_ALL))) {
                String p = r.serviceInfo.packageName;
                if (seen.add(p)) m.add(p, source, word);
            }
        } catch (Exception e) { Log.w(TAG, "query " + word + ": " + e); }
    }

    private static Intent main(String category) {
        return new Intent(Intent.ACTION_MAIN).addCategory(category);
    }

    private static Intent view(String uri) {
        return new Intent(Intent.ACTION_VIEW, Uri.parse(uri));
    }

    private static Intent viewType(String action, String type) {
        Intent i = new Intent(action);
        if (Intent.ACTION_VIEW.equals(action)) i.setDataAndType(Uri.parse("content://x/y"), type);
        else i.setType(type);
        return i;
    }

    /**
     * Flat stride-4 (joined by U+001F): serial, package, source, keyword. Roles are emitted as
     * role names (Rust maps them through config); everything else is the literal keyword.
     *
     * serial empty = package-level: intent-filter roles and MIME types. PackageManager
     * intent queries only see the launcher's own user and there is no cross-user
     * equivalent for a launcher, so these come from the personal copy and Rust applies
     * them to other profiles' copies only when the personal profile has the package too.
     * Every other row carries the serial of the profile it was read from.
     */
    public static String metadata() {
        Meta m = new Meta();
        String R = "role";
        // Roles via intent filters.
        Intent web = view("https://example.com").addCategory(Intent.CATEGORY_BROWSABLE);
        activities(m, R, "browser", web);
        activities(m, R, "browser", main(Intent.CATEGORY_APP_BROWSER));
        activities(m, R, "email", new Intent(Intent.ACTION_SENDTO, Uri.parse("mailto:")));
        activities(m, R, "email", main(Intent.CATEGORY_APP_EMAIL));
        activities(m, R, "phone", new Intent(Intent.ACTION_DIAL));
        activities(m, R, "camera", new Intent(MediaStore.ACTION_IMAGE_CAPTURE));
        activities(m, R, "camera", new Intent(MediaStore.INTENT_ACTION_STILL_IMAGE_CAMERA));
        activities(m, R, "messaging", new Intent(Intent.ACTION_SENDTO, Uri.parse("smsto:")));
        activities(m, R, "messaging", main(Intent.CATEGORY_APP_MESSAGING));
        activities(m, R, "maps", view("geo:0,0?q=x"));
        activities(m, R, "maps", main(Intent.CATEGORY_APP_MAPS));
        activities(m, R, "calendar", main(Intent.CATEGORY_APP_CALENDAR));
        activities(m, R, "contacts", main(Intent.CATEGORY_APP_CONTACTS));
        activities(m, R, "gallery", main(Intent.CATEGORY_APP_GALLERY));
        activities(m, R, "music", main(Intent.CATEGORY_APP_MUSIC));
        activities(m, R, "calculator", main(Intent.CATEGORY_APP_CALCULATOR));
        activities(m, R, "files", main(Intent.CATEGORY_APP_FILES));
        activities(m, R, "weather", main(Intent.CATEGORY_APP_WEATHER));
        activities(m, R, "market", main(Intent.CATEGORY_APP_MARKET));
        activities(m, R, "fitness", main(Intent.CATEGORY_APP_FITNESS));
        activities(m, R, "clock", new Intent(AlarmClock.ACTION_SET_ALARM));
        activities(m, R, "clock", new Intent(AlarmClock.ACTION_SHOW_ALARMS));
        if (Build.VERSION.SDK_INT >= 34) activities(m, R, "notes", new Intent(Intent.ACTION_CREATE_NOTE));
        activities(m, R, "video", viewType(Intent.ACTION_VIEW, "video/*"));
        activities(m, R, "reader", viewType(Intent.ACTION_VIEW, "application/pdf"));
        activities(m, R, "reader", viewType(Intent.ACTION_VIEW, "application/epub+zip"));
        activities(m, R, "podcasts", viewType(Intent.ACTION_VIEW, "application/rss+xml"));
        activities(m, R, "launcher", main(Intent.CATEGORY_HOME));
        services(m, R, "vpn", new Intent("android.net.VpnService"));
        services(m, R, "keyboard", new Intent("android.view.InputMethod"));
        services(m, R, "wallet", new Intent("android.nfc.cardemulation.action.HOST_APDU_SERVICE"));

        // MIME types they open (VIEW) or receive (SEND).
        String[][] types = {
            {"application/pdf", "pdf"}, {"image/*", "image"}, {"video/*", "video"},
            {"audio/*", "audio"}, {"text/plain", "text"}, {"application/epub+zip", "epub"},
            {"application/zip", "zip"}, {"text/calendar", "calendar"}, {"text/x-vcard", "contact"},
        };
        for (String[] t : types) {
            activities(m, "mime_type", t[1], viewType(Intent.ACTION_VIEW, t[0]));
            activities(m, "mime_type", t[1], viewType(Intent.ACTION_SEND, t[0]));
        }

        // Per-package facts, per profile, for every package with a launcher activity
        // (rebuilt on every call so new installs and other profiles are covered).
        DomainVerificationManager dvm = ctx.getSystemService(DomainVerificationManager.class);
        UserHandle me = Process.myUserHandle();
        for (UserHandle u : la.getProfiles()) {
            long serial = um.getSerialNumberForUser(u);
            boolean mine = u.equals(me);
            // Sandboxed Google Play: is Play services installed in this profile? (one call per profile)
            // A locked / quiet profile cannot answer: report "unknown" so no app there is tagged.
            if (!mine && !profileUsable(u)) {
                m.add(serial, GMS, "play", "unknown");
            } else try {
                ApplicationInfo gms = la.getApplicationInfo(GMS, 0, u);
                if (gms != null) m.add(serial, GMS, "play", gms.enabled ? "present" : "disabled");
            } catch (Exception e) { }
            HashSet<String> pkgs = new HashSet<>();
            try {
                for (LauncherActivityInfo a : la.getActivityList(null, u)) pkgs.add(a.getComponentName().getPackageName());
            } catch (Exception e) { Log.w(TAG, "activities " + serial + ": " + e); }
            for (String pkg : pkgs) {
                // Cross-user: category, description, system flag.
                ApplicationInfo ai = null;
                // GET_META_DATA rides the same cross-user call (no extra binder).
                try { ai = la.getApplicationInfo(pkg, PackageManager.GET_META_DATA, u); } catch (Exception e) { }
                if (ai != null) {
                    if (ai.metaData != null && ai.metaData.containsKey("com.google.android.gms.version")) m.add(serial, pkg, "play", "gms");
                    String cat = category(ai.category);
                    if (cat != null) {
                        m.add(serial, pkg, "category", cat);
                        String role = categoryRole(ai.category);
                        if (role != null) m.add(serial, pkg, R, role);
                    }
                    try {
                        CharSequence d = ai.loadDescription(pm);
                        if (d != null) m.add(serial, pkg, "description", d.toString());
                    } catch (Exception e) { }
                }
                // Installer, permissions and verified hosts have no cross-user API
                // for a launcher; read them for the personal profile only.
                if (!mine) {
                    if (ai != null && (ai.flags & ApplicationInfo.FLAG_SYSTEM) != 0) m.add(serial, pkg, "installer", "system");
                    continue;
                }
                try {
                    PackageInfo p = pm.getPackageInfo(pkg, PackageManager.PackageInfoFlags.of(PackageManager.GET_PERMISSIONS));
                    // Grant state of the tracked permissions (Permissions tab, "offline").
                    for (String row : permStates(p)) m.add(serial, pkg, "perm", row);
                    if (p.requestedPermissions != null) {
                        for (String perm : p.requestedPermissions) {
                            m.add(serial, pkg, "permission", permission(perm));
                            // FCM push needs Play services. Package-level (serial empty): the
                            // manifest is shared, so Rust applies it to other profiles' copies.
                            if (C2DM.equals(perm)) m.add(pkg, "play", "push");
                        }
                    }
                } catch (Exception e) { }
                try {
                    InstallSourceInfo src = pm.getInstallSourceInfo(pkg);
                    String inst = src.getInstallingPackageName();
                    if (ai != null && (ai.flags & ApplicationInfo.FLAG_SYSTEM) != 0 && inst == null) inst = "system";
                    m.add(serial, pkg, "installer", installer(inst));
                } catch (Exception e) { }
                if (dvm != null) {
                    try {
                        DomainVerificationUserState st = dvm.getDomainVerificationUserState(pkg);
                        if (st != null) for (String host : st.getHostToStateMap().keySet()) m.add(serial, pkg, "url_host", host);
                    } catch (Exception e) { }
                }
            }
        }

        // Shortcuts (only for the default launcher).
        try {
            if (la.hasShortcutHostPermission()) {
                LauncherApps.ShortcutQuery q = new LauncherApps.ShortcutQuery();
                q.setQueryFlags(LauncherApps.ShortcutQuery.FLAG_MATCH_MANIFEST
                        | LauncherApps.ShortcutQuery.FLAG_MATCH_DYNAMIC
                        | LauncherApps.ShortcutQuery.FLAG_MATCH_PINNED);
                for (UserHandle u : la.getProfiles()) {
                    long serial = um.getSerialNumberForUser(u);
                    List<ShortcutInfo> list = null;
                    try { list = la.getShortcuts(q, u); } catch (Exception e) { }
                    if (list == null) continue;
                    for (ShortcutInfo s : list) {
                        shortcut(m, serial, s.getPackage(), s.getShortLabel());
                        shortcut(m, serial, s.getPackage(), s.getLongLabel());
                    }
                }
            } else {
                Log.i(TAG, "shortcuts: no host permission (not default home)");
            }
        } catch (Exception e) { Log.w(TAG, "shortcuts: " + e); }
        return join(m.out);
    }

    /** Shortcut labels are often personal (account emails, contact names, phone
     *  numbers). Skip ones that look like an address or number; Rust filters the
     *  same way and `search.shortcut_reason` hides the rest from the reason text. */
    private static void shortcut(Meta m, long serial, String pkg, CharSequence label) {
        if (label == null) return;
        String l = label.toString();
        if (looksPersonal(l)) return;
        m.add(serial, pkg, "shortcut", l);
    }

    static boolean looksPersonal(String l) {
        if (l.indexOf('@') >= 0) return true;
        int digits = 0;
        for (int i = 0; i < l.length(); i++) if (Character.isDigit(l.charAt(i))) digits++;
        return digits >= 5;
    }

    private static String category(int c) {
        switch (c) {
            case ApplicationInfo.CATEGORY_GAME: return "game";
            case ApplicationInfo.CATEGORY_AUDIO: return "audio";
            case ApplicationInfo.CATEGORY_VIDEO: return "video";
            case ApplicationInfo.CATEGORY_IMAGE: return "image";
            case ApplicationInfo.CATEGORY_SOCIAL: return "social";
            case ApplicationInfo.CATEGORY_NEWS: return "news";
            case ApplicationInfo.CATEGORY_MAPS: return "maps";
            case ApplicationInfo.CATEGORY_PRODUCTIVITY: return "productivity";
            case ApplicationInfo.CATEGORY_ACCESSIBILITY: return "accessibility";
            default: return null;
        }
    }

    private static String categoryRole(int c) {
        switch (c) {
            case ApplicationInfo.CATEGORY_GAME: return "game";
            case ApplicationInfo.CATEGORY_VIDEO: return "video";
            case ApplicationInfo.CATEGORY_NEWS: return "news";
            case ApplicationInfo.CATEGORY_SOCIAL: return "social";
            case ApplicationInfo.CATEGORY_PRODUCTIVITY: return "productivity";
            case ApplicationInfo.CATEGORY_MAPS: return "maps";
            default: return null;
        }
    }

    private static String permission(String p) {
        if (p == null) return null;
        switch (p) {
            case "android.permission.CAMERA": return "camera";
            case "android.permission.RECORD_AUDIO": return "microphone";
            case "android.permission.ACCESS_FINE_LOCATION":
            case "android.permission.ACCESS_COARSE_LOCATION": return "location";
            case "android.permission.BODY_SENSORS": return "sensors";
            case "android.permission.READ_CONTACTS": return "contacts";
            case "android.permission.READ_CALENDAR": return "calendar";
            case "android.permission.READ_SMS":
            case "android.permission.SEND_SMS": return "sms";
            case "android.permission.CALL_PHONE": return "calls";
            case "android.permission.BLUETOOTH_CONNECT": return "bluetooth";
            case "android.permission.NFC": return "nfc";
            case "android.permission.READ_MEDIA_IMAGES": return "photos";
            case "android.permission.ACTIVITY_RECOGNITION": return "activity";
            default: return null;
        }
    }

    private static String installer(String p) {
        if (p == null) return "sideloaded";
        switch (p) {
            case "org.fdroid.fdroid": case "org.fdroid.basic": return "fdroid";
            case "app.accrescent.client": return "accrescent";
            case "com.aurora.store": return "aurora";
            case "com.android.vending": return "play store";
            case "app.grapheneos.apps": return "grapheneos apps";
            case "dev.imranr.obtainium": return "obtainium";
            case "com.google.android.packageinstaller":
            case "com.android.packageinstaller":
            case "com.android.shell": return "sideloaded";
            case "system": return "system";
            default: return p;
        }
    }

    // ── icons ───────────────────────────────────────────────────────────────

    /** 0 system default, 1 circle, 2 squircle, 3 rounded square, 4 square, 5 teardrop. */
    static volatile int iconShape = 0;
    public static void setIconShape(int s) { iconShape = s; }

    /**
     * CSS Borders 4 corner-shape (port of tang_theme::corner_shape): a px×px
     * square whose corners [TL, TR, BR, BL] each keep an r×r box with a
     * superellipse(k) curve, |x/r|^e + |y/r|^e = 1, e = 2^|k|, about the
     * box's inner corner (k ≥ 0, convex) or outer corner (k < 0, concave);
     * k = ±∞ is a sharp corner / square notch. r is a fraction of px.
     */
    static android.graphics.Path cornerShapePath(int px, float[] r, float[] k) {
        android.graphics.Path p = new android.graphics.Path();
        int n = 24;
        // [outer corner x, y, a = arriving edge dir, b = leaving edge dir]
        float[][] f = { {0, 0, 0, 1, 1, 0}, {px, 0, -1, 0, 0, 1}, {px, px, 0, -1, -1, 0}, {0, px, 1, 0, 0, -1} };
        boolean first = true;
        for (int ci = 0; ci < 4; ci++) {
            float[] c = f[ci];
            float rr = Math.min(r[ci] * px, px / 2f);
            java.util.List<double[]> pts = new java.util.ArrayList<>();
            if (rr <= 0 || k[ci] == Float.POSITIVE_INFINITY) {
                pts.add(new double[] {0, 0});
                if (rr > 0) { pts.set(0, new double[] {1, 0}); pts.add(new double[] {0, 0}); pts.add(new double[] {0, 1}); }
            } else if (k[ci] == Float.NEGATIVE_INFINITY) {
                pts.add(new double[] {1, 0}); pts.add(new double[] {1, 1}); pts.add(new double[] {0, 1});
            } else {
                double e = Math.pow(2, Math.abs(k[ci]));
                for (int i = 0; i <= n; i++) {
                    double th = i * Math.PI / 2 / n;
                    double u = Math.pow(Math.max(0, Math.cos(th)), 2 / e), v = Math.pow(Math.max(0, Math.sin(th)), 2 / e);
                    pts.add(k[ci] >= 0 ? new double[] {1 - v, 1 - u} : new double[] {u, v});
                }
            }
            for (double[] q : pts) {
                float x = (float) (c[0] + (c[2] * q[0] + c[4] * q[1]) * rr), y = (float) (c[1] + (c[3] * q[0] + c[5] * q[1]) * rr);
                if (first) { p.moveTo(x, y); first = false; } else p.lineTo(x, y);
            }
        }
        p.close();
        return p;
    }

    static float[] all4(float v) { return new float[] { v, v, v, v }; }

    static android.graphics.Path shapePath(int s, int px) {
        android.graphics.Path p = new android.graphics.Path();
        android.graphics.RectF r = new android.graphics.RectF(0, 0, px, px);
        float k;
        // Mirrors tang_theme::bundle::IconShape::corners.
        final float INF = Float.POSITIVE_INFINITY, NINF = Float.NEGATIVE_INFINITY;
        switch (s) {
            case 1: p.addOval(r, android.graphics.Path.Direction.CW); return p;
            case 2: return cornerShapePath(px, all4(0.5f), all4(1.5849625f)); // squircle |x|³+|y|³=1
            case 3: k = px * 0.30f; p.addRoundRect(r, k, k, android.graphics.Path.Direction.CW); return p;
            case 4: k = px * 0.06f; p.addRoundRect(r, k, k, android.graphics.Path.Direction.CW); return p;
            case 5: {
                float big = px / 2f, small = px * 0.12f;
                p.addRoundRect(r, new float[] { big, big, big, big, small, small, big, big }, android.graphics.Path.Direction.CW);
                return p;
            }
            case 6: return cornerShapePath(px, all4(0.22f), all4(0f));    // bevel
            case 7: return cornerShapePath(px, all4(0.16f), all4(NINF));  // notch
            case 8: return cornerShapePath(px, all4(0.24f), all4(-1f));   // scoop
            case 9: return cornerShapePath(px, new float[] { 0.5f, 0f, 0.5f, 0f }, all4(1f)); // leaf
            default: return null;
        }
    }

    /**
     * Corner radius of the system adaptive-icon mask as a fraction of the icon
     * size (0.5 = circle), measured along the diagonal: a rounded corner of
     * radius R first reaches the diagonal at R·(1 − 1/√2).
     */
    public static float systemIconCorner() {
        try {
            android.graphics.drawable.AdaptiveIconDrawable ad = new android.graphics.drawable.AdaptiveIconDrawable(
                new android.graphics.drawable.ColorDrawable(0xff000000), new android.graphics.drawable.ColorDrawable(0));
            ad.setBounds(0, 0, 400, 400);
            android.graphics.Path mask = ad.getIconMask();
            android.graphics.RectF b = new android.graphics.RectF();
            mask.computeBounds(b, true);
            android.graphics.Region clip = new android.graphics.Region(0, 0, 400, 400);
            android.graphics.Region r = new android.graphics.Region();
            r.setPath(mask, clip);
            float size = Math.max(1f, b.width());
            for (int d = 0; d < 200; d++) {
                if (r.contains((int) (b.left + d), (int) (b.top + d))) {
                    float frac = (d / (1f - (float) (1 / Math.sqrt(2)))) / size;
                    return Math.max(0f, Math.min(0.5f, frac));
                }
            }
        } catch (Throwable t) {
            Log.w(TAG, "systemIconCorner: " + t);
        }
        return 0.5f;
    }

    // ── icon styles (Phase 6) ──────────────────────────────────────────────
    /** "original" | "tinted" | "pack:<pkg>"; colours are the active theme's. */
    static volatile String iconStyle = "original";
    static volatile int tintAccent = 0xffffffff, tintSurface = 0xff000000, tintBg = 0xff000000;
    /** "ComponentInfo{pkg/cls}" → drawable name, for the active pack. */
    static volatile java.util.Map<String, String> packMap = java.util.Collections.emptyMap();
    static volatile Resources packRes;
    static volatile String packPkg;

    public static void setIconStyle(String style, int accent, int surface, int bg) {
        tintAccent = accent;
        tintSurface = surface;
        tintBg = bg;
        if (style.startsWith("pack:")) {
            String pkg = style.substring(5);
            if (!pkg.equals(packPkg)) {
                java.util.Map<String, String> m = loadAppfilter(pkg);
                try { packRes = pm.getResourcesForApplication(pkg); } catch (Exception e) { packRes = null; }
                packMap = m;
                packPkg = pkg;
            }
        } else {
            packMap = java.util.Collections.emptyMap();
            packRes = null;
            packPkg = null;
        }
        iconStyle = style;
    }

    /** Installed ADW / Nova icon packs: "pkg\tlabel" lines. */
    public static String iconPacks() {
        java.util.LinkedHashMap<String, String> out = new java.util.LinkedHashMap<>();
        for (String action : new String[] { "org.adw.launcher.THEMES", "com.novalauncher.THEME", "com.teslacoilsw.launcher.THEME" }) {
            for (ResolveInfo r : pm.queryIntentActivities(new Intent(action), 0)) {
                String p = r.activityInfo.packageName;
                if (!out.containsKey(p)) out.put(p, String.valueOf(r.loadLabel(pm)));
            }
        }
        StringBuilder b = new StringBuilder();
        for (java.util.Map.Entry<String, String> e : out.entrySet()) b.append(e.getKey()).append('\t').append(clean(e.getValue())).append('\n');
        return b.toString();
    }

    /** The pack's appfilter components ("ComponentInfo{pkg/cls}"), one per line. */
    public static String iconPackComponents(String pkg) {
        StringBuilder b = new StringBuilder();
        for (String k : loadAppfilter(pkg).keySet()) b.append(k).append('\n');
        return b.toString();
    }

    private static java.util.Map<String, String> loadAppfilter(String pkg) {
        java.util.HashMap<String, String> m = new java.util.HashMap<>();
        try {
            Resources r = pm.getResourcesForApplication(pkg);
            org.xmlpull.v1.XmlPullParser x;
            int id = r.getIdentifier("appfilter", "xml", pkg);
            if (id != 0) {
                x = r.getXml(id);
            } else {
                x = org.xmlpull.v1.XmlPullParserFactory.newInstance().newPullParser();
                x.setInput(r.getAssets().open("appfilter.xml"), "UTF-8");
            }
            for (int ev = x.getEventType(); ev != org.xmlpull.v1.XmlPullParser.END_DOCUMENT; ev = x.next()) {
                if (ev == org.xmlpull.v1.XmlPullParser.START_TAG && "item".equals(x.getName())) {
                    String comp = x.getAttributeValue(null, "component"), dr = x.getAttributeValue(null, "drawable");
                    if (comp != null && dr != null) m.put(comp.trim(), dr.trim());
                }
            }
        } catch (Exception e) { Log.w(TAG, "appfilter " + pkg + ": " + e); }
        return m;
    }

    /** "withMonochrome\ttotal" over launchable apps of this profile (API 33 layer). */
    public static String monochromeShare() {
        int n = 0, t = 0;
        int dpi = ctx.getResources().getDisplayMetrics().densityDpi;
        for (LauncherActivityInfo a : la.getActivityList(null, Process.myUserHandle())) {
            t++;
            Drawable d = a.getIcon(dpi);
            if (d instanceof android.graphics.drawable.AdaptiveIconDrawable && ((android.graphics.drawable.AdaptiveIconDrawable) d).getMonochrome() != null) n++;
        }
        return n + "\t" + t;
    }

    /** Tinted tile: surface fill in the icon mask, monochrome layer (or the
     *  label's first letter) in accent, 2 dp accent border. */
    private static void drawTinted(Canvas c, int px, Drawable raw, android.graphics.Path mask, CharSequence label) {
        android.graphics.Paint fill = new android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG);
        fill.setColor(tintSurface);
        c.drawPath(mask, fill);
        Drawable mono = raw instanceof android.graphics.drawable.AdaptiveIconDrawable ? ((android.graphics.drawable.AdaptiveIconDrawable) raw).getMonochrome() : null;
        c.save();
        c.clipPath(mask);
        if (mono != null) {
            int e = px / 4;
            mono = mono.mutate();
            mono.setColorFilter(new android.graphics.PorterDuffColorFilter(tintAccent, android.graphics.PorterDuff.Mode.SRC_IN));
            mono.setBounds(-e, -e, px + e, px + e);
            mono.draw(c);
        } else {
            android.graphics.Paint t = new android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG);
            t.setColor(tintAccent);
            t.setTextSize(px * 0.5f);
            t.setTextAlign(android.graphics.Paint.Align.CENTER);
            t.setTypeface(android.graphics.Typeface.DEFAULT_BOLD);
            String s = label == null || label.length() == 0 ? "?" : label.subSequence(0, Character.charCount(Character.codePointAt(label, 0))).toString().toUpperCase();
            c.drawText(s, px / 2f, px / 2f - (t.descent() + t.ascent()) / 2f, t);
        }
        c.restore();
        android.graphics.Paint stroke = new android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG);
        stroke.setStyle(android.graphics.Paint.Style.STROKE);
        float w = 2f * ctx.getResources().getDisplayMetrics().density;
        stroke.setStrokeWidth(w * 2); // half falls outside the clip
        stroke.setColor(tintAccent);
        c.save();
        c.clipPath(mask);
        c.drawPath(mask, stroke);
        c.restore();
    }

    /** Relative luminance (sRGB, 0..1) of an ARGB colour. */
    private static double lum(int c) {
        double r = ((c >> 16) & 0xff) / 255.0, g = ((c >> 8) & 0xff) / 255.0, b = (c & 0xff) / 255.0;
        r = r <= 0.03928 ? r / 12.92 : Math.pow((r + 0.055) / 1.055, 2.4);
        g = g <= 0.03928 ? g / 12.92 : Math.pow((g + 0.055) / 1.055, 2.4);
        b = b <= 0.03928 ? b / 12.92 : Math.pow((b + 0.055) / 1.055, 2.4);
        return 0.2126 * r + 0.7152 * g + 0.0722 * b;
    }

    /** Tile behind a pack icon: of the theme surface and bg, the one with the
     *  higher contrast to the icon's own ink (e.g. Arcticons' white lines get
     *  the dark one), so packs read on light and dark themes alike. */
    private static int packTile(Drawable d, int px) {
        int n = Math.max(16, px / 4);
        Bitmap t = Bitmap.createBitmap(n, n, Bitmap.Config.ARGB_8888);
        d.setBounds(0, 0, n, n);
        d.draw(new Canvas(t));
        double sum = 0;
        int count = 0;
        for (int y = 0; y < n; y++) for (int x = 0; x < n; x++) {
            int c = t.getPixel(x, y);
            if ((c >>> 24) > 128) { sum += lum(c); count++; }
        }
        t.recycle();
        if (count == 0) return tintSurface;
        double ink = sum / count;
        java.util.function.DoubleUnaryOperator ratio = l -> (Math.max(l, ink) + 0.05) / (Math.min(l, ink) + 0.05);
        return ratio.applyAsDouble(lum(tintSurface)) >= ratio.applyAsDouble(lum(tintBg)) ? tintSurface : tintBg;
    }

    private static android.graphics.Path maskFor(int shape, int px) {
        android.graphics.Path p = shapePath(shape, px);
        if (p != null) return p;
        android.graphics.drawable.AdaptiveIconDrawable ad = new android.graphics.drawable.AdaptiveIconDrawable(
            new android.graphics.drawable.ColorDrawable(0xff000000), new android.graphics.drawable.ColorDrawable(0));
        ad.setBounds(0, 0, px, px);
        return new android.graphics.Path(ad.getIconMask());
    }

    /** Draw the badged icon into `out` as px*px RGBA (premultiplied). */
    public static boolean iconInto(long serial, String pkg, String cls, int px, ByteBuffer out) {
        return iconIntoShaped(serial, pkg, cls, px, iconShape, out);
    }

    /** {@link #iconInto} masked with `shape` instead of the Icon shape setting. */
    public static boolean iconIntoShaped(long serial, String pkg, String cls, int px, int shape, ByteBuffer out) {
        try {
            UserHandle u = user(serial);
            if (u == null) return false;
            LauncherActivityInfo a = la.resolveActivity(new Intent(Intent.ACTION_MAIN)
                    .addCategory(Intent.CATEGORY_LAUNCHER).setComponent(new ComponentName(pkg, cls)), u);
            if (a == null) return false;
            int dpi = ctx.getResources().getDisplayMetrics().densityDpi;
            Drawable raw = a.getIcon(dpi);
            Bitmap b = Bitmap.createBitmap(px, px, Bitmap.Config.ARGB_8888);
            Canvas c = new Canvas(b);
            android.graphics.Path path = shapePath(shape, px);
            String style = iconStyle;
            Drawable fromPack = null;
            if (style.startsWith("pack:") && packRes != null) {
                String dr = packMap.get("ComponentInfo{" + pkg + "/" + cls + "}");
                int rid = dr == null ? 0 : packRes.getIdentifier(dr, "drawable", packPkg);
                if (rid != 0) fromPack = packRes.getDrawableForDensity(rid, dpi, null);
            }
            if (fromPack != null || !style.equals("original")) {
                if (fromPack != null) {
                    // Packs are drawn for a dark backdrop (e.g. Arcticons: white
                    // lines); put them on the theme surface in the icon mask so
                    // the sticker tile behind never washes them out.
                    android.graphics.Path m = maskFor(shape, px);
                    android.graphics.Paint fill = new android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG);
                    fill.setColor(packTile(fromPack, px));
                    c.drawPath(m, fill);
                    c.save();
                    c.clipPath(m);
                    fromPack.setBounds(0, 0, px, px);
                    fromPack.draw(c);
                    c.restore();
                } else {
                    // Tinted, and the pack fallback for apps the pack does not cover.
                    drawTinted(c, px, raw, maskFor(shape, px), a.getLabel());
                }
                if (!u.equals(Process.myUserHandle())) {
                    // Keep the work / private-space badge on themed icons.
                    Drawable badged = ctx.getPackageManager().getUserBadgedIcon(
                        new android.graphics.drawable.BitmapDrawable(ctx.getResources(), b.copy(Bitmap.Config.ARGB_8888, false)), u);
                    b.eraseColor(0);
                    badged.setBounds(0, 0, px, px);
                    badged.draw(c);
                }
            } else if (path != null && raw instanceof android.graphics.drawable.AdaptiveIconDrawable) {
                // Re-mask the adaptive layers (108 dp canvas, 72 dp visible).
                android.graphics.drawable.AdaptiveIconDrawable ad = (android.graphics.drawable.AdaptiveIconDrawable) raw;
                int e = px / 4;
                c.save();
                c.clipPath(path);
                Drawable bg = ad.getBackground(), fg = ad.getForeground();
                if (bg != null) { bg.setBounds(-e, -e, px + e, px + e); bg.draw(c); }
                if (fg != null) { fg.setBounds(-e, -e, px + e, px + e); fg.draw(c); }
                c.restore();
                if (!u.equals(Process.myUserHandle())) {
                    Drawable badged = ctx.getPackageManager().getUserBadgedIcon(
                        new android.graphics.drawable.BitmapDrawable(ctx.getResources(), b.copy(Bitmap.Config.ARGB_8888, false)), u);
                    b.eraseColor(0);
                    badged.setBounds(0, 0, px, px);
                    badged.draw(c);
                }
            } else {
                Drawable d = a.getBadgedIcon(dpi);
                if (d == null) return false;
                d.setBounds(0, 0, px, px);
                d.draw(c);
            }
            out.rewind();
            b.copyPixelsToBuffer(out);
            b.recycle();
            return true;
        } catch (Exception e) {
            Log.w(TAG, "icon " + pkg + ": " + e);
            return false;
        }
    }

    // ── accessibility (3.7 K) ───────────────────────────────────────────────

    /** Virtual accessibility nodes for the GPUI surface; see A11yProvider. */
    public static void a11yUpdate(String encoded) {
        A11yProvider.update(encoded);
    }

    // ── actions ─────────────────────────────────────────────────────────────

    /**
     * Scale-up from the icon square `src` (screen px), so the app opens out of
     * the sticker. Clip-reveal fell back to the default open on an Android 16
     * device check; scale-up is an untested alternative (it may be dropped for
     * the same reason, and its first frame is a stretched thumbnail). Confirm
     * with logcat/dumpsys what the transition received (spec 3.7 section I).
     * Null (system default) when animations are off, the rect is empty or the
     * root view is gone.
     */
    private static android.os.Bundle launchOptions(Rect src) {
        if (src.isEmpty() || !android.animation.ValueAnimator.areAnimatorsEnabled()) return null;
        android.view.View root = LauncherActivity.rootView();
        if (root == null) return null;
        int[] at = new int[2];
        root.getLocationOnScreen(at);
        // makeScaleUpAnimation adds root's screen location back, so the
        // window starts at `src` in screen px whatever the window offset.
        android.os.Bundle b = android.app.ActivityOptions.makeScaleUpAnimation(root, src.left - at[0], src.top - at[1], src.width(), src.height()).toBundle();
        Log.d(TAG, "launch anim scale-up src=" + src.toShortString() + " root@" + at[0] + "," + at[1] + " opts=" + b);
        return b;
    }

    public static boolean launch(long serial, String pkg, String cls, int l, int t, int r, int b) {
        try {
            UserHandle u = user(serial);
            if (u == null) return false;
            Rect src = new Rect(l, t, r, b);
            android.os.Bundle opts = launchOptions(src);
            Log.d(TAG, "launch " + pkg + "/" + cls + " src=" + src.toShortString() + (opts == null ? " opts=null (system default)" : " opts=scale-up"));
            la.startMainActivity(new ComponentName(pkg, cls), u, src, opts);
            return true;
        } catch (SecurityException | ActivityNotFoundException | IllegalStateException e) {
            Log.w(TAG, "launch " + pkg + ": " + e);
            return false;
        }
    }

    /**
     * Open a Settings screen. extras: "k=v" pairs joined by U+001F ("" for none).
     * Returns 0 started, 1 not found, 2 not allowed (SecurityException), 3 other error.
     */
    public static int launchSetting(String action, String component, String data, String extras) {
        try {
            Intent i = new Intent();
            if (!action.isEmpty()) i.setAction(action);
            if (!component.isEmpty()) {
                ComponentName cn = ComponentName.unflattenFromString(component);
                if (cn == null) return 1;
                i.setComponent(cn);
            }
            if (!data.isEmpty()) i.setData(Uri.parse(data));
            if (!extras.isEmpty()) {
                for (String kv : extras.split("\u001f")) {
                    int eq = kv.indexOf('=');
                    if (eq > 0) i.putExtra(kv.substring(0, eq), kv.substring(eq + 1));
                }
            }
            i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            ctx.startActivity(i);
            return 0;
        } catch (ActivityNotFoundException e) {
            Log.w(TAG, "launchSetting " + action + " " + component + ": " + e);
            return 1;
        } catch (SecurityException e) {
            Log.w(TAG, "launchSetting " + action + " " + component + ": " + e);
            return 2;
        } catch (Exception e) {
            Log.w(TAG, "launchSetting " + action + " " + component + ": " + e);
            return 3;
        }
    }

    public static void appInfo(long serial, String pkg, String cls) {
        try {
            UserHandle u = user(serial);
            la.startAppDetailsActivity(new ComponentName(pkg, cls), u, null, null);
        } catch (Exception e) { Log.w(TAG, "appInfo " + pkg + ": " + e); }
    }

    /**
     * Uninstall, or for an updated system app uninstall its updates: the
     * system installer's ACTION_DELETE handler checks FLAG_UPDATED_SYSTEM_APP
     * itself and asks to replace the app with the factory version.
     */
    public static void uninstall(long serial, String pkg, String cls) {
        if (serial != um.getSerialNumberForUser(Process.myUserHandle())) {
            appInfo(serial, pkg, cls);
            return;
        }
        try {
            Intent i = new Intent(Intent.ACTION_DELETE, Uri.parse("package:" + pkg))
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            ctx.startActivity(i);
        } catch (Exception e) { Log.w(TAG, "uninstall " + pkg + ": " + e); }
    }

    /** Shortcuts of one app, flat stride-3 (id, short label, long label); "" when unavailable (not default home). */
    public static String shortcuts(long serial, String pkg) {
        ArrayList<String> out = new ArrayList<>();
        try {
            UserHandle u = user(serial);
            if (u == null || !la.hasShortcutHostPermission()) return "";
            LauncherApps.ShortcutQuery q = new LauncherApps.ShortcutQuery();
            q.setPackage(pkg);
            q.setQueryFlags(LauncherApps.ShortcutQuery.FLAG_MATCH_MANIFEST
                    | LauncherApps.ShortcutQuery.FLAG_MATCH_DYNAMIC
                    | LauncherApps.ShortcutQuery.FLAG_MATCH_PINNED);
            List<ShortcutInfo> list = la.getShortcuts(q, u);
            if (list == null) return "";
            ArrayList<ShortcutInfo> sorted = new ArrayList<>();
            for (ShortcutInfo s : list) if (s.isEnabled() && (s.isDeclaredInManifest() || s.isDynamic())) sorted.add(s);
            sorted.sort((a, b) -> {
                if (a.isDeclaredInManifest() != b.isDeclaredInManifest()) return a.isDeclaredInManifest() ? -1 : 1;
                return Integer.compare(a.getRank(), b.getRank());
            });
            for (ShortcutInfo s : sorted) {
                CharSequence l = s.getShortLabel();
                CharSequence ll = s.getLongLabel();
                if (l == null || l.length() == 0) l = ll;
                if (l == null) continue;
                out.add(s.getId());
                out.add(String.valueOf(l));
                out.add(ll == null ? "" : String.valueOf(ll));
            }
        } catch (SecurityException | IllegalStateException e) {
            Log.w(TAG, "shortcuts " + pkg + ": " + e);
            return "";
        }
        return join(out);
    }

    /** Draw one shortcut's icon into `out` as px*px RGBA (premultiplied). */
    public static boolean shortcutIconInto(long serial, String pkg, String id, int px, ByteBuffer out) {
        try {
            UserHandle u = user(serial);
            if (u == null || !la.hasShortcutHostPermission()) return false;
            LauncherApps.ShortcutQuery q = new LauncherApps.ShortcutQuery();
            q.setPackage(pkg);
            q.setShortcutIds(java.util.Collections.singletonList(id));
            q.setQueryFlags(LauncherApps.ShortcutQuery.FLAG_MATCH_MANIFEST
                    | LauncherApps.ShortcutQuery.FLAG_MATCH_DYNAMIC
                    | LauncherApps.ShortcutQuery.FLAG_MATCH_PINNED);
            List<ShortcutInfo> list = la.getShortcuts(q, u);
            if (list == null || list.isEmpty()) return false;
            Drawable d = la.getShortcutIconDrawable(list.get(0), ctx.getResources().getDisplayMetrics().densityDpi);
            if (d == null) return false;
            Bitmap b = Bitmap.createBitmap(px, px, Bitmap.Config.ARGB_8888);
            Canvas c = new Canvas(b);
            d.setBounds(0, 0, px, px);
            d.draw(c);
            out.rewind();
            b.copyPixelsToBuffer(out);
            b.recycle();
            return true;
        } catch (Exception e) {
            Log.w(TAG, "shortcutIcon " + pkg + "/" + id + ": " + e);
            return false;
        }
    }

    public static boolean startShortcut(long serial, String pkg, String id, int l, int t, int r, int b) {
        try {
            UserHandle u = user(serial);
            if (u == null) return false;
            la.startShortcut(pkg, id, new Rect(l, t, r, b), null, u);
            return true;
        } catch (SecurityException | ActivityNotFoundException | IllegalStateException e) {
            Log.w(TAG, "startShortcut " + pkg + "/" + id + ": " + e);
            return false;
        }
    }

    /**
     * Whether the launcher may start an uninstall for this app: own profile,
     * not restricted, and either not a system app or an updated system app
     * (ACTION_DELETE then shows the installer's "uninstall updates" dialog).
     */
    public static boolean canUninstall(long serial, String pkg) {
        try {
            if (serial != um.getSerialNumberForUser(Process.myUserHandle())) return false;
            if (um.hasUserRestriction(UserManager.DISALLOW_UNINSTALL_APPS)
                    || um.hasUserRestriction(UserManager.DISALLOW_APPS_CONTROL)) return false;
            ApplicationInfo ai = pm.getApplicationInfo(pkg, 0);
            return (ai.flags & ApplicationInfo.FLAG_SYSTEM) == 0
                    || (ai.flags & ApplicationInfo.FLAG_UPDATED_SYSTEM_APP) != 0;
        } catch (Exception e) { return false; }
    }

    /** Long-press haptic on the launcher's view. */
    public static void haptic() { LauncherActivity.haptic(); }
    public static void hapticKind(int kind) { LauncherActivity.haptic(kind); }

    // ── Text fields (docs/design/text-fields.md §5.3, §8) ──

    /** Rust -> Java: make the IME mirror equal the focused field. */
    public static void imeSync(String text, int selStart, int selEnd, int compStart, int compEnd,
                               int gen, boolean textChanged, boolean restart) {
        LauncherActivity.imeSync(text, selStart, selEnd, compStart, compEnd, gen, textChanged, restart);
    }

    /** Put plain text on the system clipboard. */
    public static void clipSet(String text, String label) {
        android.content.ClipboardManager cm = (android.content.ClipboardManager) ctx.getSystemService(Context.CLIPBOARD_SERVICE);
        if (cm == null) return;
        try { cm.setPrimaryClip(android.content.ClipData.newPlainText(label, text)); clipCache = 1; } catch (Exception ignored) {}
    }

    /** Primary clip as text, or null. Android 10+ only answers the focused app. */
    public static String clipGet() {
        android.content.ClipboardManager cm = (android.content.ClipboardManager) ctx.getSystemService(Context.CLIPBOARD_SERVICE);
        if (cm == null || !cm.hasPrimaryClip()) return null;
        try {
            android.content.ClipData c = cm.getPrimaryClip();
            if (c == null || c.getItemCount() == 0) return null;
            CharSequence t = c.getItemAt(0).coerceToText(ctx);
            return t == null ? null : t.toString();
        } catch (Exception e) { return null; }
    }

    /**
     * Whether the clip is text, from a cache so the toolbar never makes a
     * Binder call on the gesture path. Kept fresh by a primary-clip listener
     * (fires while Tang is focused) and refreshed when the window regains
     * focus (the clip may have changed while another app was in front).
     */
    private static volatile int clipCache = -1; // -1 unknown, 0 no, 1 yes
    private static boolean clipListening;

    public static boolean clipHas() {
        int c = clipCache;
        if (c >= 0) return c == 1;
        return clipRefresh();
    }

    /** Recompute the cache (UI thread on focus gain; once lazily). */
    static boolean clipRefresh() {
        android.content.ClipboardManager cm = (android.content.ClipboardManager) ctx.getSystemService(Context.CLIPBOARD_SERVICE);
        if (cm == null) { clipCache = 0; return false; }
        synchronized (LauncherBridge.class) {
            if (!clipListening) {
                clipListening = true;
                try { cm.addPrimaryClipChangedListener(LauncherBridge::clipRefresh); } catch (Exception ignored) {}
            }
        }
        boolean has;
        try {
            android.content.ClipDescription d = cm.hasPrimaryClip() ? cm.getPrimaryClipDescription() : null;
            has = d != null && (d.hasMimeType("text/*") || d.hasMimeType("text/plain"));
        } catch (Exception e) { has = false; }
        clipCache = has ? 1 : 0;
        return has;
    }

    public static int sdkInt() { return android.os.Build.VERSION.SDK_INT; }

    /** System font size (Settings → Display → Font size): Configuration.fontScale. */
    public static float fontScale() {
        return ctx.getResources().getConfiguration().fontScale;
    }

    /** Settings.Global.ANIMATOR_DURATION_SCALE (0 = "Remove animations"). */
    /**
     * How the previous process ended, for the crash-loop guard:
     * 1 crash / native crash / ANR, 0 anything else (force-stop, package
     * update, low memory, user kill), -1 unknown (pre-R or no record).
     */
    public static int lastExitWasCrash() {
        if (android.os.Build.VERSION.SDK_INT < 30) return -1;
        try {
            android.app.ActivityManager am = ctx.getSystemService(android.app.ActivityManager.class);
            java.util.List<android.app.ApplicationExitInfo> l = am.getHistoricalProcessExitReasons(ctx.getPackageName(), 0, 1);
            if (l.isEmpty()) return -1;
            int r = l.get(0).getReason();
            return r == android.app.ApplicationExitInfo.REASON_CRASH
                || r == android.app.ApplicationExitInfo.REASON_CRASH_NATIVE
                || r == android.app.ApplicationExitInfo.REASON_ANR ? 1 : 0;
        } catch (Throwable e) {
            return -1;
        }
    }

    public static float animatorScale() {
        return android.provider.Settings.Global.getFloat(ctx.getContentResolver(),
            android.provider.Settings.Global.ANIMATOR_DURATION_SCALE, 1f);
    }

    /** ViewConfiguration values in physical px (and ms): {slop, minFling, longPressMs}. */
    public static int[] viewConfig() {
        android.view.ViewConfiguration vc = android.view.ViewConfiguration.get(ctx);
        return new int[] { vc.getScaledTouchSlop(), vc.getScaledMinimumFlingVelocity(),
            android.view.ViewConfiguration.getLongPressTimeout() };
    }

    /** Mandatory system-gesture insets (bottom, left, right; physical px). */
    public static int[] gestureInsets() { return LauncherActivity.gestureInsets(); }

    /** Keep Back's edge swipe off this rect (physical px); empty clears. */
    public static void setGestureExclusion(int l, int t, int r, int b) { LauncherActivity.setGestureExclusion(l, t, r, b); }

    /** Pull down the notification shade (StatusBarManager, EXPAND_STATUS_BAR). */
    @SuppressWarnings({"WrongConstant", "JavaReflectionMemberAccess"})
    public static void expandNotifications() {
        try {
            Object sb = ctx.getSystemService("statusbar");
            Class.forName("android.app.StatusBarManager").getMethod("expandNotificationsPanel").invoke(sb);
        } catch (Exception e) { Log.w(TAG, "expandNotifications: " + e); }
    }

    /** "Pause app": the app-usage settings for `pkg` (Digital Wellbeing where installed). */
    static Intent pauseIntent(String pkg) {
        return new Intent("android.settings.action.APP_USAGE_SETTINGS")
            .putExtra(Intent.EXTRA_PACKAGE_NAME, pkg).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
    }
    public static boolean canPauseApp(String pkg) {
        return ctx.getPackageManager().resolveActivity(pauseIntent(pkg), 0) != null;
    }
    public static void pauseApp(String pkg) {
        try { ctx.startActivity(pauseIntent(pkg)); } catch (Exception e) { Log.w(TAG, "pauseApp " + pkg + ": " + e); }
    }

    public static void setAllowRotation(boolean allow) { LauncherActivity.setAllowRotation(allow); }
    public static void setWallpaperOffsets(float x, float step) { LauncherActivity.setWallpaperOffsets(x, step); }

    /** Local calendar date "YYYY-MM-DD" (the soak log's day key). */
    public static String today() { return java.time.LocalDate.now().toString(); }

    // ── notification dots (NotifListener) ──
    static native void nativeNotifications(String lines);
    public static boolean notificationAccess() { return NotifListener.enabled(ctx); }
    public static void openNotificationAccess() {
        try {
            ctx.startActivity(new Intent("android.settings.NOTIFICATION_LISTENER_DETAIL_SETTINGS")
                .putExtra("android.provider.extra.NOTIFICATION_LISTENER_COMPONENT_NAME",
                    new ComponentName(ctx, NotifListener.class).flattenToString())
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        } catch (Exception e) {
            try { ctx.startActivity(new Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)); }
            catch (Exception ignored) {}
        }
    }

    // ── pin requests (PinActivity) ──
    /** kind 0 = shortcut (key = shortcut id), 1 = widget (key = provider). */
    static native void nativePinRequested(int kind, String pkg, String key, String label, long serial);
    public static boolean pinAcceptShortcut() { return PinActivity.acceptShortcut(); }
    public static boolean pinAcceptWidget(int id) { return PinActivity.acceptWidget(id); }
    public static void pinDecline() { PinActivity.decline(); }
    public static boolean widgetPreview(String provider, long serial, int w, int h, java.nio.ByteBuffer out) {
        return WidgetHost.previewInto(ctx, provider, serial, w, h, out);
    }
    public static int widgetAllocate() { return WidgetHost.allocate(); }
    public static void widgetFree(int id) { WidgetHost.free(id); }
    public static int[] widgetBoundIds() { return WidgetHost.boundIds(); }

    // ── app widgets (WidgetHost) ──
    static native void nativeWidgetReady(int id, boolean ok);
    static native void nativeWidgetLongPress(int id);
    public static String widgetProviders() { return WidgetHost.providers(ctx); }
    public static int widgetAdd(String provider, long serial) { return WidgetHost.add(provider, serial); }
    public static void widgetPlace(int id, int l, int t, int w, int h, int wDp, int hDp) { WidgetHost.place(id, l, t, w, h, wDp, hDp); }
    public static void widgetRetain(int[] ids) { WidgetHost.retain(ids); }
    public static void widgetRemove(int id) { WidgetHost.remove(id); }
    public static void widgetsVisible(boolean v) { WidgetHost.setVisible(v); }
    public static void widgetsTransform(float dx, float alpha) { WidgetHost.transform(dx, alpha); }

    /** System wallpaper picker (Tang's theme follows the wallpaper). */
    public static void openWallpaper() {
        Intent i = Intent.createChooser(new Intent(Intent.ACTION_SET_WALLPAPER), "Wallpaper")
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        try { ctx.startActivity(i); } catch (Exception e) { android.util.Log.w("tang", "openWallpaper", e); }
    }

    /** Web search for `q` in the default browser / search app. */
    public static void webSearch(String q) {
        Intent i = new Intent(Intent.ACTION_WEB_SEARCH).putExtra(android.app.SearchManager.QUERY, q)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        try { ctx.startActivity(i); } catch (Exception e) {
            Intent v = new Intent(Intent.ACTION_VIEW, android.net.Uri.parse(
                "https://duckduckgo.com/?q=" + android.net.Uri.encode(q))).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            try { ctx.startActivity(v); } catch (Exception ignored) {}
        }
    }

    /** Whether Tang holds ROLE_HOME (API 29+). */
    public static boolean isDefaultHome() {
        if (android.os.Build.VERSION.SDK_INT < 29) return false;
        android.app.role.RoleManager rm = ctx.getSystemService(android.app.role.RoleManager.class);
        return rm != null && rm.isRoleHeld(android.app.role.RoleManager.ROLE_HOME);
    }

    /** Ask to become the default home (RoleManager on 29+, else Home settings). */
    public static void requestDefaultHome() { LauncherActivity.requestDefaultHome(); }

    // ── call recordings (see Recordings) ─────────────────────────────────────

    public static boolean contactsGranted() { return Contacts.granted(); }
    public static String contactsList() { return Contacts.list(); }
    public static boolean contactsOpen(long id, String lookup) { return Contacts.open(id, lookup); }
    /** Runtime READ_CONTACTS prompt (only from the settings toggle). */
    public static boolean contactsRequest() { return Recordings.requestPermission(1); }
    public static int recAccess() { return Recordings.access(); }
    public static boolean recPickFolder() { return Recordings.pickFolder(); }
    public static void recReleaseFolder() { Recordings.releaseFolder(); }
    public static void recWatch(boolean on) { Recordings.watch(on); }
    public static boolean recRequestPermission(int which) { return Recordings.requestPermission(which); }
    public static String recList(boolean contacts, boolean direction) { return Recordings.list(contacts, direction); }
    public static boolean recPlay(String uri, int posMs) { return Recordings.play(uri, posMs); }
    public static void recPause() { Recordings.pause(); }
    public static void recResume() { Recordings.resume(); }
    public static void recSeek(int ms) { Recordings.seek(ms); }
    public static void recSpeed(float s) { Recordings.speed(s); }
    public static void recStop() { Recordings.stop(); }
    public static long[] recPosition() { return Recordings.position(); }
    public static byte[] recWaveform(String uri, String name, long size, int buckets) { return Recordings.waveform(uri, name, size, buckets); }
    /** `uris` joined by U+001F. */
    public static boolean recShare(String uris, String mime) { return Recordings.share(uris.split(Recordings.SEP), mime); }
    public static boolean recOpen(String uri, String mime) { return Recordings.open(uri, mime); }
    /** `uris` joined by U+001F. */
    public static boolean recTrash(String uris, boolean permanent) { return Recordings.trash(uris.split(Recordings.SEP), permanent); }
    public static boolean recIsGrapheneOS() { return Recordings.isGrapheneOS(); }
    public static boolean recHasPhoneSettings() { return Recordings.hasPhoneSettings(); }
    public static boolean recOpenPhoneSettings() { return Recordings.openPhoneSettings(); }

    public static String filesDir() { return ctx.getFilesDir().getAbsolutePath(); }
    public static String cacheDir() { return ctx.getCacheDir().getAbsolutePath(); }
    public static int densityDpi() { return ctx.getResources().getDisplayMetrics().densityDpi; }
    public static long mySerial() { return um.getSerialNumberForUser(Process.myUserHandle()); }

    /** Short on-screen message (posted to the main thread). */
    public static void toast(String msg) {
        new Handler(android.os.Looper.getMainLooper()).post(
            () -> android.widget.Toast.makeText(ctx, msg, android.widget.Toast.LENGTH_LONG).show());
    }

    /** Last resort if a native relaunch guard trips: let HOME restart us. */
    public static void killProcess() { Process.killProcess(Process.myPid()); }

    // ── The Lowdown (Phase 6) ───────────────────────────────────────────────
    // Receivers live only while home is visible (lowdownWatch(true) on resume,
    // false on pause): nothing runs with the screen off.

    private static BroadcastReceiver lowdownRx;
    private static android.database.ContentObserver calObs;

    public static synchronized void lowdownWatch(boolean on) {
        if (ctx == null) return;
        LowdownLog.log(ctx, on ? "watch-on" : "watch-off");
        if (!on) {
            if (lowdownRx != null) { try { ctx.unregisterReceiver(lowdownRx); } catch (Exception e) {} lowdownRx = null; }
            if (calObs != null) { ctx.getContentResolver().unregisterContentObserver(calObs); calObs = null; }
            return;
        }
        if (lowdownRx != null) return;
        IntentFilter f = new IntentFilter();
        f.addAction(Intent.ACTION_TIME_TICK);
        f.addAction(Intent.ACTION_TIME_CHANGED);
        f.addAction(Intent.ACTION_TIMEZONE_CHANGED);
        f.addAction(Intent.ACTION_DATE_CHANGED);
        f.addAction(Intent.ACTION_BATTERY_CHANGED);
        f.addAction(AlarmManager.ACTION_NEXT_ALARM_CLOCK_CHANGED);
        lowdownRx = new BroadcastReceiver() {
            @Override public void onReceive(Context c, Intent i) {
                LowdownLog.log(c, "rx:" + i.getAction());
                nativeLowdownChanged();
            }
        };
        ctx.registerReceiver(lowdownRx, f, null, handler, Context.RECEIVER_EXPORTED);
        if (hasCalendar()) {
            calObs = new android.database.ContentObserver(handler) {
                @Override public void onChange(boolean self) {
                    LowdownLog.log(ctx, "calendar-changed");
                    nativeLowdownChanged();
                }
            };
            ctx.getContentResolver().registerContentObserver(android.provider.CalendarContract.CONTENT_URI, true, calObs);
        }
    }

    public static void requestCalendar() { LauncherActivity.requestCalendar(); }

    public static boolean hasCalendar() {
        return ctx != null && ctx.checkSelfPermission(android.Manifest.permission.READ_CALENDAR) == PackageManager.PERMISSION_GRANTED;
    }

    private static String clean(String s) { return s == null ? "" : s.replace('\t', ' ').replace('\n', ' '); }

    /** Tab-separated lines: now, date, bat, alarm, event (see crates/android-bridge/src/lowdown.rs). */
    /** Phase 9 ranking line from Rust (kind, score, rank, compose µs, outcome; no text). */
    public static void lowdownLog(String event) {
        LowdownLog.log(ctx, event);
    }

    /** Event notes opt-in (decision 3): DESCRIPTION is read only while this is on. */
    private static volatile boolean lowdownDescriptions = false;
    public static void lowdownDescriptions(boolean on) { lowdownDescriptions = on; }

    /** Screen-off reminders: schedule (at > 0) or cancel the one alarm. */
    public static void lowdownReminder(long at, String text) {
        if (ctx != null) LowdownReminder.schedule(ctx, at, text);
    }

    /** Ask for POST_NOTIFICATIONS (screen-off reminders turned on). */
    public static void lowdownAskNotify() { LauncherActivity.requestNotify(); }

    public static String lowdownFacts() {
        StringBuilder b = new StringBuilder();
        long now = System.currentTimeMillis();
        java.util.TimeZone tz = java.util.TimeZone.getDefault();
        b.append("now\t").append(now).append('\t').append(tz.getOffset(now) / 1000).append('\n');
        b.append("date\t").append(android.text.format.DateFormat.format(
                android.text.format.DateFormat.getBestDateTimePattern(java.util.Locale.getDefault(), "EEEMMMd"), now)).append('\n');
        {
            // Long date for a roomy lowdown: "Monday, November 30th" (English
            // ordinals; other locales get the system's long pattern as is).
            java.util.Locale loc = java.util.Locale.getDefault();
            String lng = android.text.format.DateFormat.format(android.text.format.DateFormat.getBestDateTimePattern(loc, "EEEEMMMMd"), now).toString();
            if ("en".equals(loc.getLanguage())) {
                int d = java.util.Calendar.getInstance().get(java.util.Calendar.DAY_OF_MONTH);
                String suf = (d % 100 >= 11 && d % 100 <= 13) ? "th" : d % 10 == 1 ? "st" : d % 10 == 2 ? "nd" : d % 10 == 3 ? "rd" : "th";
                lng = lng.replaceFirst("\\b" + d + "\\b", d + suf);
            }
            b.append("dlong\t").append(lng).append('\n');
        }
        b.append("dshort\t").append(android.text.format.DateFormat.format(
                android.text.format.DateFormat.getBestDateTimePattern(java.util.Locale.getDefault(), "EEEd"), now)).append('\n');
        java.text.DateFormat tf = android.text.format.DateFormat.getTimeFormat(ctx);
        try {
            Intent bat = ctx.registerReceiver(null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
            if (bat != null) {
                int lvl = bat.getIntExtra(android.os.BatteryManager.EXTRA_LEVEL, -1), sc = bat.getIntExtra(android.os.BatteryManager.EXTRA_SCALE, 100);
                int st = bat.getIntExtra(android.os.BatteryManager.EXTRA_STATUS, 0);
                boolean ch = st == android.os.BatteryManager.BATTERY_STATUS_CHARGING;
                long full = ch ? ctx.getSystemService(android.os.BatteryManager.class).computeChargeTimeRemaining() : -1;
                if (lvl >= 0) b.append("bat\t").append(lvl * 100 / Math.max(sc, 1)).append('\t').append(ch ? 1 : 0).append('\t').append(full).append('\n');
            }
        } catch (Exception e) { Log.w(TAG, "battery: " + e); }
        AlarmManager am = ctx.getSystemService(AlarmManager.class);
        AlarmManager.AlarmClockInfo a = am == null ? null : am.getNextAlarmClock();
        if (a != null) b.append("alarm\t").append(a.getTriggerTime()).append('\t').append(tf.format(new java.util.Date(a.getTriggerTime()))).append('\n');
        boolean cal = hasCalendar();
        b.append("cal\t").append(cal ? 1 : 0).append('\n');
        if (cal) {
            // Phase 9: today + tomorrow, timed and all-day, ≤ 30 rows. Fields (lowdown.rs parse):
            // id, title, begin, range, location, calendar id, all-day, end, self status, colour.
            // DESCRIPTION only while "Event notes" is on (decision 3): a `note` line, in memory only.
            java.util.Calendar day = java.util.Calendar.getInstance();
            day.set(java.util.Calendar.HOUR_OF_DAY, 0); day.set(java.util.Calendar.MINUTE, 0);
            day.set(java.util.Calendar.SECOND, 0); day.set(java.util.Calendar.MILLISECOND, 0);
            long dayStart = day.getTimeInMillis();
            day.add(java.util.Calendar.DAY_OF_MONTH, 2);
            long dayEnd = day.getTimeInMillis();
            Uri.Builder ub = android.provider.CalendarContract.Instances.CONTENT_URI.buildUpon();
            // All-day instances are stored at UTC midnight: widen by a day each side, then filter.
            android.content.ContentUris.appendId(ub, dayStart - 24L * 3600 * 1000);
            android.content.ContentUris.appendId(ub, dayEnd + 24L * 3600 * 1000);
            String[] cols = { android.provider.CalendarContract.Instances.EVENT_ID, android.provider.CalendarContract.Instances.TITLE,
                    android.provider.CalendarContract.Instances.BEGIN, android.provider.CalendarContract.Instances.END,
                    android.provider.CalendarContract.Instances.EVENT_LOCATION, android.provider.CalendarContract.Instances.CALENDAR_COLOR,
                    android.provider.CalendarContract.Instances.ALL_DAY, android.provider.CalendarContract.Instances.CALENDAR_ID,
                    android.provider.CalendarContract.Instances.SELF_ATTENDEE_STATUS, android.provider.CalendarContract.Instances.STATUS,
                    lowdownDescriptions ? android.provider.CalendarContract.Instances.DESCRIPTION : android.provider.CalendarContract.Instances.EVENT_ID };
            boolean notes = lowdownDescriptions;
            try (android.database.Cursor c = ctx.getContentResolver().query(ub.build(), cols,
                    android.provider.CalendarContract.Instances.END + ">?" + calHiddenClause(),
                    new String[] { Long.toString(now) }, android.provider.CalendarContract.Instances.BEGIN + " ASC")) {
                int n = 0;
                while (c != null && c.moveToNext() && n < 30) {
                    boolean allDay = c.getInt(6) != 0;
                    long st = c.getLong(2), en = c.getLong(3);
                    if (allDay) { st -= tz.getOffset(st); en -= tz.getOffset(en); } // UTC midnight → local midnight
                    if (st >= dayEnd || en <= now) continue;
                    int self = c.getInt(8), status = c.getInt(9);
                    // 1 accepted, 2 declined, 3 tentative, 4 cancelled, 0 none (lowdown.rs).
                    int code = status == android.provider.CalendarContract.Events.STATUS_CANCELED ? 4
                            : self == android.provider.CalendarContract.Attendees.ATTENDEE_STATUS_ACCEPTED ? 1
                            : self == android.provider.CalendarContract.Attendees.ATTENDEE_STATUS_DECLINED ? 2
                            : self == android.provider.CalendarContract.Attendees.ATTENDEE_STATUS_TENTATIVE ? 3 : 0;
                    String range = allDay ? "All day" : tf.format(new java.util.Date(st)) + " – " + tf.format(new java.util.Date(en));
                    b.append("event\t").append(c.getLong(0)).append('\t').append(clean(c.getString(1))).append('\t').append(st).append('\t')
                     .append(range).append('\t').append(clean(c.getString(4))).append('\t')
                     .append("dev-").append(c.getLong(7)).append('\t').append(allDay ? 1 : 0).append('\t').append(en).append('\t')
                     .append(code).append('\t').append(c.getInt(5) & 0xFFFFFF).append('\n');
                    if (notes) {
                        String d = c.getString(10);
                        if (d != null && !d.trim().isEmpty()) {
                            String first = d.trim().split("\n", 2)[0];
                            if (first.length() > 200) first = first.substring(0, 200);
                            b.append("note\t").append(c.getLong(0)).append('\t').append(clean(first)).append('\n');
                        }
                    }
                    n++;
                }
            } catch (Exception e) { Log.w(TAG, "calendar: " + e); }
        }
        return b.toString();
    }

    /** Lowdown taps: 0 calendar (today), 1 event id, 2 battery, 3 alarms. */
    public static void lowdownOpen(int kind, long id) {
        Intent i;
        switch (kind) {
            case 1:
                if (id <= 0) { lowdownOpen(0, 0); return; } // ICS events have no CalendarContract row
                i = new Intent(Intent.ACTION_VIEW, android.content.ContentUris.withAppendedId(android.provider.CalendarContract.Events.CONTENT_URI, id)); break;
            case 2: i = new Intent(Intent.ACTION_POWER_USAGE_SUMMARY); break;
            case 3: i = new Intent(AlarmClock.ACTION_SHOW_ALARMS); break;
            default:
                Uri.Builder ub = android.provider.CalendarContract.CONTENT_URI.buildUpon().appendPath("time");
                android.content.ContentUris.appendId(ub, System.currentTimeMillis());
                i = new Intent(Intent.ACTION_VIEW, ub.build());
        }
        i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        try { ctx.startActivity(i); return; } catch (ActivityNotFoundException | SecurityException e) { Log.w(TAG, "lowdownOpen " + kind + ": " + e); }
        // Fallback: open the app that handles it (e.g. the clock when SHOW_ALARMS is refused).
        try {
            android.content.pm.ResolveInfo r = ctx.getPackageManager().resolveActivity(i, 0);
            Intent l = r == null ? null : ctx.getPackageManager().getLaunchIntentForPackage(r.activityInfo.packageName);
            if (l != null) { l.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK); ctx.startActivity(l); }
        } catch (Exception e) { Log.w(TAG, "lowdownOpen fallback " + kind + ": " + e); }
    }

    // ── calendars (docs/design/calendars.md) ────────────────────────────────

    /** Device calendars Tang leaves out of the lowdown (ids, set from Rust). */
    private static volatile String calHidden = "";

    private static String calHiddenClause() { return calHidden.isEmpty() ? "" : " AND " + android.provider.CalendarContract.Instances.CALENDAR_ID + " NOT IN (" + calHidden + ")"; }

    /** Comma-separated numeric ids only (anything else is dropped). */
    public static void calSetHidden(String csv) {
        StringBuilder b = new StringBuilder();
        for (String s : csv.split(",")) { s = s.trim(); if (s.matches("\\d{1,18}")) { if (b.length() > 0) b.append(','); b.append(s); } }
        calHidden = b.toString();
    }

    /** Device calendars: "id\tname\taccount\tcolour\taccountType" lines ("" without permission). */
    public static String calList() {
        if (!hasCalendar()) return "";
        StringBuilder b = new StringBuilder();
        String[] cols = { android.provider.CalendarContract.Calendars._ID, android.provider.CalendarContract.Calendars.CALENDAR_DISPLAY_NAME,
                android.provider.CalendarContract.Calendars.ACCOUNT_NAME, android.provider.CalendarContract.Calendars.CALENDAR_COLOR,
                android.provider.CalendarContract.Calendars.ACCOUNT_TYPE };
        try (android.database.Cursor c = ctx.getContentResolver().query(android.provider.CalendarContract.Calendars.CONTENT_URI, cols,
                android.provider.CalendarContract.Calendars.VISIBLE + "=1", null, android.provider.CalendarContract.Calendars._ID + " ASC")) {
            while (c != null && c.moveToNext()) {
                b.append(c.getLong(0)).append('\t').append(clean(c.getString(1))).append('\t').append(clean(c.getString(2))).append('\t')
                 .append(c.getInt(3) & 0xFFFFFF).append('\t').append(clean(c.getString(4))).append('\n');
            }
        } catch (Exception e) { Log.w(TAG, "calList: " + e); }
        return b.toString();
    }

    /** Ask for READ_CALENDAR from an explicit tap; already denied for good → app settings. */
    public static void calRequestPermission() {
        android.app.Activity a = LauncherActivity.live();
        if (a == null || hasCalendar()) return;
        a.runOnUiThread(() -> {
            if (a.getSharedPreferences("lowdown", Context.MODE_PRIVATE).getBoolean("asked_calendar", false)
                    && !a.shouldShowRequestPermissionRationale(android.Manifest.permission.READ_CALENDAR)) {
                Intent i = new Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:" + a.getPackageName()));
                i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                try { a.startActivity(i); } catch (ActivityNotFoundException e) { Log.w(TAG, "calPerm: " + e); }
                return;
            }
            a.getSharedPreferences("lowdown", Context.MODE_PRIVATE).edit().putBoolean("asked_calendar", true).apply();
            a.requestPermissions(new String[] { android.Manifest.permission.READ_CALENDAR }, 61);
        });
    }

    /** Store a link in the Keystore box. Blocking (Keystore): call off the UI thread. */
    public static boolean calPut(String id, String url) { return CalendarJob.put(ctx, id, url); }
    public static void calRemove(String id) { CalendarJob.remove(ctx, id); }
    /** Blocking fetch of one link ("" = all); -1 fail, 0 unchanged, 1 new. */
    public static int calFetchNow(String id) { int r = id.isEmpty() ? (CalendarJob.fetchAll(ctx, null) ? 1 : -1) : CalendarJob.fetch(ctx, id); return r; }
    public static void calFetchOnView() { CalendarJob.fetchAsync(ctx, null); }
    public static void calConfigure(int hours) { CalendarJob.configure(ctx, hours); }
    public static String calStatus() { return CalendarJob.status(ctx); }

    public static String calLocalZone() { return java.util.TimeZone.getDefault().getID(); }

    /** java.time transitions for `tzid` over [fromS, toS]: "utc_s\toffset_s" lines; "" if unknown. */
    public static String calZone(String tzid, long fromS, long toS) {
        try {
            java.time.ZoneId z = java.time.ZoneId.of(tzid);
            java.time.zone.ZoneRules r = z.getRules();
            StringBuilder b = new StringBuilder();
            java.time.Instant t = java.time.Instant.ofEpochSecond(fromS);
            b.append(fromS).append('\t').append(r.getOffset(t).getTotalSeconds()).append('\n');
            for (int n = 0; n < 8; n++) {
                java.time.zone.ZoneOffsetTransition tr = r.nextTransition(t);
                if (tr == null || tr.getInstant().getEpochSecond() > toS) break;
                t = tr.getInstant();
                b.append(t.getEpochSecond()).append('\t').append(tr.getOffsetAfter().getTotalSeconds()).append('\n');
            }
            return b.toString();
        } catch (Exception e) { return ""; }
    }

    // ── weather (opt-in) ────────────────────────────────────────────────────

    /** Open-Meteo geocoding for a typed city (called off the UI thread). "" on failure. */
    public static String weatherGeocode(String city) {
        try {
            return WeatherJob.get("https://geocoding-api.open-meteo.com/v1/search?count=5&format=json&name="
                    + java.net.URLEncoder.encode(city, "UTF-8"));
        } catch (Exception e) { Log.w(TAG, "geocode: " + e); return ""; }
    }

    /** Turn on (schedule + one fetch now, on the bridge thread) or off (cancel, delete cache). */
    public static void weatherConfigure(boolean on, String url, int hours) {
        WeatherJob.configure(ctx, on, url, hours);
        if (on) handler.post(() -> WeatherJob.fetch(ctx));
    }

    /** Home became visible and the weather cache is stale: one background fetch. Scheduling stays with configure. */
    public static void weatherFetchOnView() {
        WeatherJob.fetchAsync(ctx);
    }

    /** The user's weather app: first launchable app whose package or label says "weather". */
    public static void openWeatherApp() {
        for (LauncherActivityInfo i : la.getActivityList(null, Process.myUserHandle())) {
            String p = i.getComponentName().getPackageName().toLowerCase(), l = i.getLabel().toString().toLowerCase();
            if (p.contains("weather") || l.contains("weather")) {
                la.startMainActivity(i.getComponentName(), i.getUser(), null, null);
                return;
            }
        }
        Log.i(TAG, "no weather app installed");
    }

    // ---------- −1 feed (Phase 7) ----------

    public static void feedConfigure(boolean on) { FeedJob.configure(ctx, on); }
    public static void smartConfigure(boolean on) { SmartJob.configure(ctx, on); }

    /** Plugged in; isCharging() alone is false when a full battery pauses charging. */
    /** Models page: "level%\ttemp tenths °C\tplugged(0/1)", or "" when the battery can't be read. */
    public static String modelsBattery() {
        Intent b = ctx.registerReceiver(null, new android.content.IntentFilter(Intent.ACTION_BATTERY_CHANGED));
        if (b == null) return "";
        int lvl = b.getIntExtra(android.os.BatteryManager.EXTRA_LEVEL, -1), sc = b.getIntExtra(android.os.BatteryManager.EXTRA_SCALE, 100);
        if (lvl < 0) return "";
        int temp = b.getIntExtra(android.os.BatteryManager.EXTRA_TEMPERATURE, Integer.MIN_VALUE);
        int pl = b.getIntExtra(android.os.BatteryManager.EXTRA_PLUGGED, 0) != 0 ? 1 : 0;
        return (lvl * 100 / Math.max(sc, 1)) + "\t" + (temp == Integer.MIN_VALUE ? "" : Integer.toString(temp)) + "\t" + pl;
    }

    public static boolean feedCharging() {
        Intent b = ctx.registerReceiver(null, new android.content.IntentFilter(Intent.ACTION_BATTERY_CHANGED));
        android.os.BatteryManager bm = ctx.getSystemService(android.os.BatteryManager.class);
        return (b != null && b.getIntExtra(android.os.BatteryManager.EXTRA_PLUGGED, 0) != 0) || (bm != null && bm.isCharging());
    }

    /** Open a link: Vanadium when asked and installed, else the default browser. Never Custom Tabs. */
    public static boolean feedOpenUrl(String url, boolean vanadium) {
        if (url == null || !(url.startsWith("https://") || url.startsWith("http://"))) return false;
        Intent i = new Intent(Intent.ACTION_VIEW, android.net.Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        if (vanadium) {
            Intent v = new Intent(i).setPackage("app.vanadium.browser");
            if (v.resolveActivity(ctx.getPackageManager()) != null) i = v;
        }
        try { ctx.startActivity(i); return true; } catch (Exception e) { Log.w(TAG, "feedOpenUrl: " + e); return false; }
    }

    public static boolean feedShare(String subject, String text) {
        Intent send = new Intent(Intent.ACTION_SEND).setType("text/plain")
                .putExtra(Intent.EXTRA_SUBJECT, subject).putExtra(Intent.EXTRA_TEXT, text);
        try { ctx.startActivity(Intent.createChooser(send, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)); return true; }
        catch (Exception e) { return false; }
    }

    /** Unmetered right now. Behind a VPN the active network is the tunnel, which often
     *  reports metered (VpnService defaults to metered); then the Wi-Fi / Ethernet it rides
     *  on decides. Any error answers metered (the cautious side). */
    @SuppressWarnings("deprecation")
    public static boolean feedUnmetered() {
        try {
            android.net.ConnectivityManager cm = ctx.getSystemService(android.net.ConnectivityManager.class);
            android.net.NetworkCapabilities nc = cm.getNetworkCapabilities(cm.getActiveNetwork());
            if (nc == null) return false;
            if (nc.hasCapability(android.net.NetworkCapabilities.NET_CAPABILITY_NOT_METERED)) return true;
            if (!nc.hasTransport(android.net.NetworkCapabilities.TRANSPORT_VPN)) return false;
            for (android.net.Network n : cm.getAllNetworks()) {
                android.net.NetworkCapabilities c = cm.getNetworkCapabilities(n);
                if (c == null || c.hasTransport(android.net.NetworkCapabilities.TRANSPORT_VPN)) continue;
                boolean local = c.hasTransport(android.net.NetworkCapabilities.TRANSPORT_WIFI) || c.hasTransport(android.net.NetworkCapabilities.TRANSPORT_ETHERNET);
                if (local && c.hasCapability(android.net.NetworkCapabilities.NET_CAPABILITY_INTERNET)
                        && c.hasCapability(android.net.NetworkCapabilities.NET_CAPABILITY_NOT_METERED)) return true;
            }
            return false;
        } catch (Exception e) { return false; }
    }

    static final int FEED_PICK = 7002;
    private static String feedPickTag;
    private static volatile String feedDoc;

    /** OPML / rules file through the system document picker (no storage permission). */
    public static void feedPick(String tag) {
        feedPickTag = tag;
        Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*");
        android.app.Activity a = LauncherActivity.live();
        if (a != null) a.runOnUiThread(() -> a.startActivityForResult(i, FEED_PICK));
    }

    static boolean feedOnActivityResult(int req, int res, Intent data) {
        if (req != FEED_PICK) return false;
        if (res == android.app.Activity.RESULT_OK && data != null && data.getData() != null) {
            try (java.io.InputStream in = ctx.getContentResolver().openInputStream(data.getData())) {
                java.io.ByteArrayOutputStream out = new java.io.ByteArrayOutputStream();
                byte[] b = new byte[8192]; int n;
                while ((n = in.read(b)) > 0) { out.write(b, 0, n); if (out.size() > 5 << 20) break; }
                feedDoc = feedPickTag + "\n" + out.toString("UTF-8");
            } catch (Exception e) { Log.w(TAG, "feedPick: " + e); }
        }
        return true;
    }

    /** "tag\ntext" of the last pick, or null; cleared on read. */
    public static String feedTakeDocument() { String d = feedDoc; feedDoc = null; return d; }
}
