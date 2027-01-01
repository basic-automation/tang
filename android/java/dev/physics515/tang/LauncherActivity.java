package dev.physics515.tang;

import android.app.Activity;
import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.view.Display;
import android.graphics.PixelFormat;
import android.os.Build;
import android.content.res.Configuration;
import android.os.Bundle;
import android.text.Editable;
import android.text.InputType;
import android.text.Selection;
import android.text.TextWatcher;
import android.view.HapticFeedbackConstants;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputConnectionWrapper;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.window.OnBackInvokedDispatcher;

/**
 * Home activity. A SurfaceView for GPUI (rendered on a process-lived Rust
 * thread, see gpui-mobile host.rs), a hidden EditText proxy for the IME, and
 * lifecycle/input forwarding. All logic lives in Rust.
 */
public class LauncherActivity extends Activity implements SurfaceHolder.Callback {
    /** Startup timing (perf work, Phase 8): uptime ms at class load. */
    static final long T_CLASS = android.os.SystemClock.uptimeMillis();
    static {
        long t = android.os.SystemClock.uptimeMillis();
        System.loadLibrary("tang");
        android.util.Log.i("TangStart", "loadLibrary " + (android.os.SystemClock.uptimeMillis() - t) + " ms");
        android.util.Log.i("TangStart", "class at uptime " + T_CLASS);
    }

    private InputProxy input;
    private SurfaceView surface;
    private FrameLayout root;
    /** The live instance. A finishing older instance's surface callbacks must not
     *  touch the one process-wide GPUI window that now belongs to the new one. */
    private static LauncherActivity current;

    @Override protected void onCreate(Bundle state) {
        long t0 = android.os.SystemClock.uptimeMillis();
        android.util.Log.i("TangStart", "onCreate +" + (t0 - android.os.Process.getStartUptimeMillis()) + " ms after process start");
        super.onCreate(null);
        lastConfig = new Configuration(getResources().getConfiguration());
        Window w = getWindow();
        w.setDecorFitsSystemWindows(false);
        w.setStatusBarColor(0);
        w.setNavigationBarColor(0);
        w.setNavigationBarContrastEnforced(false);
        w.setStatusBarContrastEnforced(false);
        // Wide colour gamut: lets SurfaceFlinger keep P3 content from our
        // surface (Rust tags its buffers DISPLAY_P3 when config allows).
        Display display = getDisplay();
        boolean wide = display != null && display.isWideColorGamut();
        LauncherBridge.wideColorGamut = wide;
        if (wide) w.setColorMode(ActivityInfo.COLOR_MODE_WIDE_COLOR_GAMUT);
        android.util.Log.i("Tang", "display isWideColorGamut=" + wide + " colorMode=" + w.getColorMode());

        root = new FrameLayout(this);
        surface = new SurfaceView(this);
        surface.setZOrderOnTop(false);
        surface.getHolder().setFormat(PixelFormat.TRANSLUCENT);
        surface.getHolder().addCallback(this);
        surface.setFocusable(true);
        surface.setFocusableInTouchMode(true);
        root.addView(surface, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        setContentView(root);
        WidgetHost.attach(this, root);
        A11yProvider.attach(this, surface);
        root.setOnApplyWindowInsetsListener((v, insets) -> {
            android.graphics.Insets s = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
            android.graphics.Insets ime = insets.getInsets(WindowInsets.Type.ime());
            nativeInsets(s.top, s.bottom, s.left, s.right, ime.bottom);
            return insets;
        });

        LauncherBridge.attach(getApplicationContext());
        current = this;
        LauncherBridge.configurationChanged(getResources().getConfiguration());
        long tn = android.os.SystemClock.uptimeMillis();
        android.util.Log.i("TangStart", "onCreate java " + (tn - t0) + " ms");
        nativeOnCreate(this);
        android.util.Log.i("TangStart", "nativeOnCreate " + (android.os.SystemClock.uptimeMillis() - tn) + " ms");
        // The notification listener may have been bound before the library
        // loaded; let it deliver now.
        NotifListener.launcherReady();
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    OnBackInvokedDispatcher.PRIORITY_DEFAULT, LauncherActivity::nativeBack);
        }
    }

    // ── surface ──
    @Override public void surfaceCreated(SurfaceHolder h) {
        android.util.Log.i("TangStart", "surfaceCreated +" + (android.os.SystemClock.uptimeMillis() - android.os.Process.getStartUptimeMillis()) + " ms after process start");
        if (current != this) return;
        nativeSurface(h.getSurface(), getResources().getDisplayMetrics().density);
    }
    @Override public void surfaceChanged(SurfaceHolder h, int format, int width, int height) {
        if (current != this) return;
        nativeSurface(h.getSurface(), getResources().getDisplayMetrics().density);
    }
    @Override public void surfaceDestroyed(SurfaceHolder h) {
        // Always report it, stale instance included: the render thread tears down
        // only if this surface is the one it is still attached to.
        nativeSurfaceDestroyed(h.getSurface());
    }

    // ── lifecycle ──
    private Configuration lastConfig;
    @Override public void onConfigurationChanged(Configuration c) {
        if (lastConfig != null) android.util.Log.i("launcher", "config change handled in place: diff=0x" + Integer.toHexString(lastConfig.diff(c)));
        lastConfig = new Configuration(c);
        super.onConfigurationChanged(c);
        if (current == this) LauncherBridge.configurationChanged(c);
    }
    @Override protected void onStart() { super.onStart(); WidgetHost.start(); }
    @Override protected void onStop() { WidgetHost.stop(); super.onStop(); }
    @Override protected void onActivityResult(int req, int res, Intent data) {
        if (!WidgetHost.onActivityResult(req, res, data) && !Recordings.onActivityResult(req, res, data) && !ThemeImport.onActivityResult(req, res, data) && !CalendarImport.onActivityResult(this, req, res, data) && !LauncherBridge.feedOnActivityResult(req, res, data)) super.onActivityResult(req, res, data);
    }
    @Override protected void onResume() { super.onResume(); nativeResumed(); tiltOn(true); }
    @Override public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        // Clip reads only answer the focused app; refresh the toolbar's cache
        // here, off the gesture path.
        if (hasFocus) LauncherBridge.clipRefresh();
    }
    @Override protected void onPause() { tiltOn(false); nativePaused(); super.onPause(); }

    // ---- v2 prototype: phone tilt for the sheen (only while files/emboss exists) ----
    private android.hardware.SensorEventListener tilt;
    private final float[] grav = new float[3];
    private final float[] sent = new float[3];
    private long sentAt;
    private float rollA;
    private void tiltOn(boolean on) {
        android.hardware.SensorManager sm = (android.hardware.SensorManager) getSystemService(SENSOR_SERVICE);
        if (sm == null) return;
        if (!on) { if (tilt != null) sm.unregisterListener(tilt); tilt = null; return; }
        if (tilt != null || !new java.io.File(getFilesDir(), "emboss").exists()) return;
        // Remove animations on: the light rests.
        if (android.provider.Settings.Global.getFloat(getContentResolver(), android.provider.Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f) return;
        android.hardware.Sensor s = sm.getDefaultSensor(android.hardware.Sensor.TYPE_GRAVITY);
        if (s == null) return;
        tilt = new android.hardware.SensorEventListener() {
            @Override public void onSensorChanged(android.hardware.SensorEvent e) {
                // Smooth (~0.15 s), then send only steps a highlight would show.
                // Heavier smoothing (~0.4 s) so the glare glides; left/right tilt
                // turns it half as far.
                // Smoothed (~0.4 s). Roll is eased as an angle, all the way
                // round: the glare's turn trails the phone's (~1 s) by the
                // shortest way, so it spins slowly and never snaps.
                for (int i = 0; i < 3; i++) grav[i] += (e.values[i] / 9.81f - grav[i]) * 0.1f;
                float m = (float) Math.hypot(grav[0], grav[1]);
                float target = (float) Math.atan2(grav[0], grav[1]);
                float dA = target - rollA;
                while (dA > Math.PI) dA -= 2 * Math.PI;
                while (dA < -Math.PI) dA += 2 * Math.PI;
                rollA += dA * 0.04f;
                float rx = m * (float) Math.sin(rollA), ry = m * (float) Math.cos(rollA);
                float d = Math.abs(rx - sent[0]) + Math.abs(ry - sent[1]) + Math.abs(grav[2] - sent[2]);
                // Each step re-renders the home UI, gliding to it over a few frames:
                // steps too small to show (a hand's tremor) are left out.
                if (d < 0.005f) return;
                long now = android.os.SystemClock.uptimeMillis();
                if (now - sentAt < 16) return;
                sentAt = now;
                sent[0] = rx; sent[1] = ry; sent[2] = grav[2];
                nativeTilt(rx, ry, grav[2]);
            }
            @Override public void onAccuracyChanged(android.hardware.Sensor s, int a) {}
        };
        sm.registerListener(tilt, s, android.hardware.SensorManager.SENSOR_DELAY_GAME);
    }
    private static native void nativeTilt(float x, float y, float z);
    @Override protected void onDestroy() {
        if (!isChangingConfigurations()) Recordings.stop();
        nativeDestroyed(this);
        super.onDestroy();
    }

    /** The live instance, for flows that need an Activity (pickers, system
     *  confirmation dialogs, runtime permission requests). May be null. */
    static Activity live() { return current; }

    @Override public void onRequestPermissionsResult(int request, String[] perms, int[] results) {
        super.onRequestPermissionsResult(request, perms, results);
        if (request == 61) {
            // Lowdown calendar (requestCalendar): re-arm the observer and redraw.
            LauncherBridge.lowdownWatch(false);
            LauncherBridge.lowdownWatch(true);
            LauncherBridge.nativeLowdownChanged();
            return;
        }
        Recordings.onPermissionsResult(request);
    }

    @Override protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        if (Intent.ACTION_MAIN.equals(intent.getAction()) && intent.hasCategory(Intent.CATEGORY_HOME)) {
            InputMethodManager imm = (InputMethodManager) getSystemService(INPUT_METHOD_SERVICE);
            imm.hideSoftInputFromWindow(root.getWindowToken(), 0);
            if (input != null) input.clearFocus();
            nativeHome();
        }
    }

    @SuppressWarnings("deprecation")
    @Override public void onBackPressed() { nativeBack(); }

    // ── input ──
    @Override public boolean onTouchEvent(MotionEvent e) { return touch(e); }
    @Override public boolean dispatchTouchEvent(MotionEvent e) {
        // Gestures that start on an Android widget belong to its views.
        if (WidgetHost.routeToViews(e)) return super.dispatchTouchEvent(e);
        if (touch(e)) return true;
        return super.dispatchTouchEvent(e);
    }
    private boolean touch(MotionEvent e) {
        int n = e.getPointerCount();
        float[] xy = new float[n * 3];
        for (int i = 0; i < n; i++) {
            xy[3 * i] = e.getPointerId(i);
            xy[3 * i + 1] = e.getX(i);
            xy[3 * i + 2] = e.getY(i);
        }
        return nativeMotion(e.getActionMasked(), e.getActionIndex(), xy);
    }

    /** Keystroke timing (scripts/keytrace.sh sets log.tag.TangKT=DEBUG): CLOCK_MONOTONIC ns, like the native KT lines. */
    static final boolean KT = android.util.Log.isLoggable("TangKT", android.util.Log.DEBUG);

    @Override public boolean dispatchKeyEvent(KeyEvent e) {
        int code = e.getKeyCode();
        if (KT) android.util.Log.i("tang", "KT " + System.nanoTime() + " java-key code=" + code + " action=" + e.getAction() + " event=" + e.getEventTime() + " focus=" + (input != null && input.hasFocus()));
        if (code == KeyEvent.KEYCODE_BACK || code == KeyEvent.KEYCODE_HOME
                || code == KeyEvent.KEYCODE_VOLUME_UP || code == KeyEvent.KEYCODE_VOLUME_DOWN) {
            return super.dispatchKeyEvent(e);
        }
        if (input != null && input.hasFocus()) return super.dispatchKeyEvent(e);
        if (e.getAction() == KeyEvent.ACTION_DOWN || e.getAction() == KeyEvent.ACTION_UP) {
            nativeKey(code, e.getAction(), e.getMetaState());
            return true;
        }
        return super.dispatchKeyEvent(e);
    }

    /** The content root (launch-animation origin view); null when not running. */
    static android.view.View rootView() {
        LauncherActivity a = current;
        return a == null ? null : a.root;
    }

    static int[] gestureInsets() {
        LauncherActivity a = current;
        if (a == null || android.os.Build.VERSION.SDK_INT < 29) return new int[] {0, 0, 0};
        android.view.WindowInsets wi = a.root.getRootWindowInsets();
        if (wi == null) return new int[] {0, 0, 0};
        android.graphics.Insets g = wi.getMandatorySystemGestureInsets();
        android.graphics.Insets s = wi.getSystemGestureInsets();
        return new int[] { Math.max(g.bottom, 0), s.left, s.right };
    }

    static void setGestureExclusion(int l, int t, int r, int b) {
        LauncherActivity a = current;
        if (a == null || android.os.Build.VERSION.SDK_INT < 29) return;
        java.util.List<android.graphics.Rect> rects = new java.util.ArrayList<>();
        if (r > l && b > t) rects.add(new android.graphics.Rect(l, t, r, b));
        a.runOnUiThread(() -> a.root.setSystemGestureExclusionRects(rects));
    }

    static void requestDefaultHome() {
        LauncherActivity a = current;
        if (a == null) return;
        a.runOnUiThread(() -> {
            try {
                if (android.os.Build.VERSION.SDK_INT >= 29) {
                    android.app.role.RoleManager rm = a.getSystemService(android.app.role.RoleManager.class);
                    if (rm != null && rm.isRoleAvailable(android.app.role.RoleManager.ROLE_HOME)
                            && !rm.isRoleHeld(android.app.role.RoleManager.ROLE_HOME)) {
                        a.startActivityForResult(rm.createRequestRoleIntent(android.app.role.RoleManager.ROLE_HOME), 7);
                        return;
                    }
                }
                a.startActivity(new Intent(android.provider.Settings.ACTION_HOME_SETTINGS));
            } catch (Exception e) {
                android.util.Log.w("tang", "requestDefaultHome", e);
            }
        });
    }

    /** Home screen rotation: free when allowed, else portrait. */
    // Wallpaper parallax (Launcher3 WallpaperOffsetInterpolator, simplified):
    // the latest offset/step from the pager, coalesced into one UI-thread
    // post so a 120 Hz pager never queues more than one pending update.
    private static volatile float wallX = 0.5f, wallStep = 0f;
    private static final java.util.concurrent.atomic.AtomicBoolean wallPosted = new java.util.concurrent.atomic.AtomicBoolean();
    private static float sentStep = -1f;

    static void setWallpaperOffsets(float x, float step) {
        wallX = x;
        wallStep = step;
        LauncherActivity a = current;
        if (a == null || !wallPosted.compareAndSet(false, true)) return;
        a.getWindow().getDecorView().postOnAnimation(() -> {
            wallPosted.set(false);
            android.os.IBinder token = a.getWindow().getDecorView().getWindowToken();
            if (token == null) return;
            android.app.WallpaperManager wm = android.app.WallpaperManager.getInstance(a);
            float st = wallStep;
            if (st != sentStep) {
                wm.setWallpaperOffsetSteps(st, 0f);
                sentStep = st;
            }
            wm.setWallpaperOffsets(token, wallX, 0.5f);
        });
    }

    static void setAllowRotation(boolean allow) {
        LauncherActivity a = current;
        if (a == null) return;
        a.runOnUiThread(() -> a.setRequestedOrientation(allow
            ? android.content.pm.ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
            : android.content.pm.ActivityInfo.SCREEN_ORIENTATION_PORTRAIT));
    }

    /** Ask for READ_CALENDAR once (lowdown's first enable); the answer re-arms the lowdown. */
    /** Screen-off reminders were turned on: ask for POST_NOTIFICATIONS (no-op once granted). */
    static void requestNotify() {
        LauncherActivity a = current;
        if (a == null) return;
        a.runOnUiThread(() -> {
            if (a.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) == android.content.pm.PackageManager.PERMISSION_GRANTED) return;
            a.requestPermissions(new String[] { android.Manifest.permission.POST_NOTIFICATIONS }, 62);
        });
    }

    static void requestCalendar() {
        LauncherActivity a = current;
        if (a == null) return;
        a.runOnUiThread(() -> {
            android.content.SharedPreferences p = a.getSharedPreferences("lowdown", MODE_PRIVATE);
            // Migration alias: before the rename this lived in the "glance" prefs file.
            boolean asked = p.getBoolean("asked_calendar", false)
                || a.getSharedPreferences("glance", MODE_PRIVATE).getBoolean("asked_calendar", false);
            if (asked || LauncherBridge.hasCalendar()) return;
            p.edit().putBoolean("asked_calendar", true).apply();
            a.requestPermissions(new String[] { android.Manifest.permission.READ_CALENDAR }, 61);
        });
    }

    static void haptic() { haptic(0); }

    /** 0 LONG_PRESS, 1 CLOCK_TICK, 2 CONFIRM, 3 REJECT (API 30+, else
     *  VIRTUAL_KEY / LONG_PRESS). Follows the system touch-feedback setting. */
    static void haptic(int kind) {
        LauncherActivity a = current;
        if (a == null) return;
        int c;
        switch (kind) {
            case 1: c = HapticFeedbackConstants.CLOCK_TICK; break;
            case 2: c = android.os.Build.VERSION.SDK_INT >= 30 ? HapticFeedbackConstants.CONFIRM : HapticFeedbackConstants.VIRTUAL_KEY; break;
            case 3: c = android.os.Build.VERSION.SDK_INT >= 30 ? HapticFeedbackConstants.REJECT : HapticFeedbackConstants.LONG_PRESS; break;
            default: c = HapticFeedbackConstants.LONG_PRESS;
        }
        final int fc = c;
        a.runOnUiThread(() -> a.root.performHapticFeedback(fc));
    }

    // ── IME bridge (names/signatures looked up by gpui-mobile jni.rs) ──
    public void gpuiShowKeyboard(int keyboardType, long session) {
        runOnUiThread(() -> {
            if (input == null) {
                input = new InputProxy();
                input.setAlpha(0f);
                input.setPadding(0, 0, 0, 0);
                addContentView(input, new ViewGroup.LayoutParams(1, 1));
            }
            input.reset(session);
            int type = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE;
            switch (keyboardType) {
                case 1: type = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS; break;
                case 2: type = InputType.TYPE_CLASS_PHONE; break;
                case 3: type = InputType.TYPE_CLASS_NUMBER; break;
                case 4: type = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI; break;
                case 5: type = InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_FLAG_DECIMAL; break;
            }
            input.setInputType(type);
            input.setImeOptions(EditorInfo.IME_FLAG_NO_EXTRACT_UI);
            input.requestFocus();
            InputMethodManager imm = (InputMethodManager) getSystemService(INPUT_METHOD_SERVICE);
            imm.restartInput(input);
            imm.showSoftInput(input, InputMethodManager.SHOW_IMPLICIT);
        });
    }

    public void gpuiHideKeyboard(long session) {
        runOnUiThread(() -> {
            if (input == null) return;
            input.reset(session);
            InputMethodManager imm = (InputMethodManager) getSystemService(INPUT_METHOD_SERVICE);
            imm.hideSoftInputFromWindow(input.getWindowToken(), 0);
            input.clearFocus();
        });
    }

    public void gpuiResetComposition(long session) {
        runOnUiThread(() -> {
            if (input == null) return;
            input.reset(session);
            ((InputMethodManager) getSystemService(INPUT_METHOD_SERVICE)).restartInput(input);
        });
    }

    /** Rust -> Java mirror sync (LauncherBridge.imeSync, text-fields.md §5.3). */
    static void imeSync(String text, int selStart, int selEnd, int compStart, int compEnd,
                        int gen, boolean textChanged, boolean restart) {
        LauncherActivity a = current;
        if (a == null) return;
        a.runOnUiThread(() -> {
            if (a.input != null) a.input.sync(text, selStart, selEnd, compStart, compEnd, gen, textChanged, restart);
        });
    }

    /**
     * The IME's view of the focused Tang field: an exact mirror of its text,
     * selection and composing span (docs/design/text-fields.md §5). It is never
     * cleared after a commit, so Gboard's suggestions, autocorrect, cursor swipe
     * and backspace all act at the caret. After every IME batch (or hardware
     * key edit, or selection move) it reports a full snapshot to Rust with a
     * sequence number; Rust echoes back only when its state differs.
     */
    private final class InputProxy extends EditText {
        private long session;
        private int depth;
        private boolean suppress;
        private int seq;
        private String lastText;
        private int lastA = -1, lastB = -1, lastCs = -1, lastCe = -1;
        private InputConnection ic;

        InputProxy() {
            super(LauncherActivity.this);
            addTextChangedListener(new TextWatcher() {
                public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
                public void onTextChanged(CharSequence s, int start, int before, int count) {}
                public void afterTextChanged(Editable text) {
                    // Hardware keyboards edit the widget directly, outside the
                    // InputConnection; IME mutations are batched by depth.
                    if (depth == 0) report(1);
                }
            });
        }

        @Override protected void onSelectionChanged(int selStart, int selEnd) {
            super.onSelectionChanged(selStart, selEnd);
            if (depth == 0) report(5);
        }

        @Override public boolean onTextContextMenuItem(int id) {
            if (id == android.R.id.cut || id == android.R.id.copy || id == android.R.id.paste
                    || id == android.R.id.selectAll) {
                // Rust owns the clipboard work so both paths match.
                nativeIme(session, 8, "", id, 0, -1, -1, ++seq);
                return true;
            }
            return super.onTextContextMenuItem(id);
        }

        void reset(long nextSession) {
            suppress = true;
            depth++;
            getText().clear();
            depth = 0;
            suppress = false;
            session = nextSession;
            lastText = "";
            lastA = lastB = 0;
            lastCs = lastCe = -1;
        }

        void sync(String text, int s, int e, int cs, int ce, int gen, boolean textChanged, boolean restart) {
            // Rust's state always wins: it already applied every report it
            // drained, and drops the ones still queued from before this sync
            // once it sees the kind-9 confirmation below.
            suppress = true;
            depth++;
            try {
                Editable ed = getText();
                if (!ed.toString().equals(text)) ed.replace(0, ed.length(), text);
                int n = ed.length();
                Selection.setSelection(ed, Math.max(0, Math.min(s, n)), Math.max(0, Math.min(e, n)));
                if (ic != null) {
                    if (cs >= 0 && ce > cs && ce <= n) ic.setComposingRegion(cs, ce);
                    else ic.finishComposingText();
                } else {
                    BaseInputConnection.removeComposingSpans(ed);
                }
            } finally {
                depth--;
                suppress = false;
            }
            Editable ed = getText();
            lastText = ed.toString();
            lastA = Selection.getSelectionStart(ed);
            lastB = Selection.getSelectionEnd(ed);
            lastCs = BaseInputConnection.getComposingSpanStart(ed);
            lastCe = BaseInputConnection.getComposingSpanEnd(ed);
            InputMethodManager imm = (InputMethodManager) getSystemService(INPUT_METHOD_SERVICE);
            if (textChanged || restart) imm.restartInput(this);
            else imm.updateSelection(this, lastA, lastB, lastCs, lastCe);
            nativeIme(session, 9, "", gen, 0, -1, -1, ++seq);
        }

        private void endEdit(int kind) {
            if (--depth != 0) return;
            if (KT) android.util.Log.i("tang", "KT " + System.nanoTime() + " java-edit kind=" + kind);
            report(kind);
        }

        /** Send the mirror's state if it changed since the last report. */
        private void report(int kind) {
            if (suppress) return;
            Editable ed = getText();
            String t = ed.toString();
            int a = Selection.getSelectionStart(ed), b = Selection.getSelectionEnd(ed);
            int cs = BaseInputConnection.getComposingSpanStart(ed), ce = BaseInputConnection.getComposingSpanEnd(ed);
            if (t.equals(lastText) && a == lastA && b == lastB && cs == lastCs && ce == lastCe) return;
            lastText = t; lastA = a; lastB = b; lastCs = cs; lastCe = ce;
            nativeIme(session, kind, t, Math.max(0, a), Math.max(0, b), cs, ce, ++seq);
        }

        @Override public boolean onKeyPreIme(int code, KeyEvent event) {
            if (code == KeyEvent.KEYCODE_BACK && event.getAction() == KeyEvent.ACTION_UP) {
                nativeIme(session, 4, "", 0, 0, -1, -1, ++seq);
            }
            return super.onKeyPreIme(code, event);
        }

        @Override public InputConnection onCreateInputConnection(EditorInfo info) {
            InputConnection connection = super.onCreateInputConnection(info);
            if (connection == null) return null;
            final long connectionSession = session;
            ic = new InputConnectionWrapper(connection, false) {
                private boolean live() { return connectionSession == session; }
                @Override public boolean beginBatchEdit() {
                    if (!live()) return false;
                    depth++;
                    return super.beginBatchEdit();
                }
                @Override public boolean endBatchEdit() {
                    if (!live()) return false;
                    boolean result = super.endBatchEdit();
                    if (depth > 0) endEdit(1);
                    return result;
                }
                @Override public boolean setComposingText(CharSequence text, int cursor) {
                    if (!live()) return false;
                    depth++;
                    try { return super.setComposingText(text, cursor); } finally { endEdit(0); }
                }
                @Override public boolean setComposingRegion(int start, int end) {
                    if (!live()) return false;
                    depth++;
                    try { return super.setComposingRegion(start, end); } finally { endEdit(0); }
                }
                @Override public boolean finishComposingText() {
                    if (!live()) return false;
                    depth++;
                    try { return super.finishComposingText(); } finally { endEdit(6); }
                }
                @Override public boolean commitText(CharSequence text, int cursor) {
                    if (!live()) return false;
                    depth++;
                    try { return super.commitText(text, cursor); } finally { endEdit(1); }
                }
                @Override public boolean setSelection(int start, int end) {
                    if (!live()) return false;
                    depth++;
                    try { return super.setSelection(start, end); } finally { endEdit(5); }
                }
                @Override public boolean deleteSurroundingText(int before, int after) {
                    if (!live()) return false;
                    depth++;
                    try { return super.deleteSurroundingText(before, after); } finally { endEdit(2); }
                }
                @Override public boolean deleteSurroundingTextInCodePoints(int before, int after) {
                    if (!live()) return false;
                    depth++;
                    try { return super.deleteSurroundingTextInCodePoints(before, after); } finally { endEdit(3); }
                }
                @Override public boolean sendKeyEvent(KeyEvent event) {
                    if (!live()) return false;
                    if (event.getKeyCode() == KeyEvent.KEYCODE_ENTER) {
                        if (event.getAction() == KeyEvent.ACTION_DOWN) commitText("\n", 1);
                        return true;
                    }
                    // DEL and DPAD (Gboard swipe on some versions) edit or move
                    // the mirror; the watcher / onSelectionChanged report it.
                    return super.sendKeyEvent(event);
                }
                @Override public boolean performContextMenuAction(int id) {
                    if (!live()) return false;
                    if (id == android.R.id.cut || id == android.R.id.copy || id == android.R.id.paste
                            || id == android.R.id.selectAll) {
                        nativeIme(session, 8, "", id, 0, -1, -1, ++seq);
                        return true;
                    }
                    return super.performContextMenuAction(id);
                }
                @Override public boolean performEditorAction(int action) {
                    if (!live()) return false;
                    finishComposingText();
                    // Every editor action, DONE (the ✓ key) included, submits the
                    // field; only Back (onKeyPreIme) just closes the keyboard.
                    // DONE used to blur without submitting: "Add a feed by URL"
                    // could not be sent (user, 2026-11-30).
                    nativeIme(session, 7, "", action, 0, -1, -1, ++seq);
                    return true;
                }
            };
            return ic;
        }
    }


    // ── natives (crates/android-bridge/src/entry.rs) ──
    private static native void nativeOnCreate(Activity self);
    private static native void nativeSurface(Object surface, float density);
    private static native void nativeSurfaceDestroyed(Object surface);
    private static native void nativeDestroyed(Activity self);
    private static native void nativeResumed();
    private static native void nativePaused();
    private static native boolean nativeMotion(int action, int index, float[] xy);
    private static native void nativeKey(int code, int action, int meta);
    private static native void nativeIme(long session, int kind, String text, int a, int b, int compStart, int compEnd, int seq);
    private static native void nativeInsets(int top, int bottom, int left, int right, int ime);
    private static native void nativeHome();
    private static native void nativeBack();
}
