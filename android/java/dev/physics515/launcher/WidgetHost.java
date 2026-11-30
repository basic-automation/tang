package dev.physics515.launcher;

import android.app.Activity;
import android.appwidget.AppWidgetHost;
import android.appwidget.AppWidgetHostView;
import android.appwidget.AppWidgetManager;
import android.appwidget.AppWidgetProviderInfo;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.UserHandle;
import android.util.Log;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;
import android.widget.FrameLayout;

import java.util.HashMap;
import java.util.List;

/**
 * Hosts standard Android app widgets (AppWidgetHost) as real Views laid over
 * the GPUI surface. Rust decides where each one goes (place), when they show
 * (setVisible) and receives bind / configure results and long-presses through
 * natives on LauncherBridge.
 */
final class WidgetHost {
    private static final String TAG = "TangWidgets";
    static final int HOST_ID = 0x7A4E;
    static final int REQ_BIND = 7101, REQ_CONFIGURE = 7102;

    private static AppWidgetHost host;
    private static AppWidgetManager mgr;
    private static FrameLayout root;
    private static Activity activity;
    private static final HashMap<Integer, Frame> views = new HashMap<>();
    private static int pendingId = -1;
    private static boolean visible = true;
    /**
     * Page motion last sent by Rust (C23). A frame's screen x is ALWAYS
     * baseX + curDx: position and page offset are kept apart and combined
     * only in apply(), the one place that writes translation/alpha.
     * (setX(l) used to store l in translationX, which transform() then
     * overwrote with dx: widgets jumped to x = dx / 0 after a swipe, and a
     * fresh frame refused touches until then because translationX != 0.)
     */
    private static float curDx = 0f, curAlpha = 1f;
    /**
     * setVisible() fades (nothing pops): 1 = shown, 0 = hidden. Multiplied
     * into the page-motion alpha in apply(); frames go INVISIBLE at 0.
     */
    private static float shownFrac = 1f;
    private static android.animation.ValueAnimator shownAnim;
    /** Ops posted from Rust, applied together in one UI-thread pass. */
    private static final java.util.ArrayList<Runnable> pending = new java.util.ArrayList<>();
    private static boolean flushPosted = false;
    /** `adb shell setprop log.tag.TangWidgets DEBUG` logs requested vs actual position. */
    private static boolean debug() { return Log.isLoggable(TAG, Log.DEBUG); }

    /**
     * Queue a UI-thread op. Ops Rust sends in one render (transform, retain,
     * place) land in the same flush, so no frame is drawn between them.
     */
    private static void post(Runnable r) {
        boolean schedule;
        synchronized (pending) {
            pending.add(r);
            schedule = !flushPosted;
            flushPosted = true;
        }
        if (schedule) new Handler(Looper.getMainLooper()).post(WidgetHost::flush);
    }

    private static void flush() {
        java.util.ArrayList<Runnable> ops;
        synchronized (pending) {
            ops = new java.util.ArrayList<>(pending);
            pending.clear();
            flushPosted = false;
        }
        for (Runnable r : ops) r.run();
        if (debug()) {
            for (Frame f : views.values()) {
                Log.d(TAG, "pos id=" + f.id + " want=(" + (f.baseX + curDx) + "," + f.baseY + ") base=(" + f.baseX + "," + f.baseY
                        + ") dx=" + curDx + " a=" + curAlpha + " actual=(" + f.getX() + "," + f.getY() + ") left=" + f.getLeft()
                        + " size=" + f.getWidth() + "x" + f.getHeight() + " touch=" + takesTouches()
                        + " shown=" + shownFrac + " vis=" + f.getVisibility() + " alpha=" + f.getAlpha() + " viewVis=" + f.view.getVisibility()
                        + " attached=" + f.isAttachedToWindow() + " parent=" + (f.getParent() != null));
            }
        }
    }

    /** The only writer of a frame's translation and alpha. */
    private static void apply(Frame f) {
        f.setTranslationX(f.baseX + curDx);
        f.setTranslationY(f.baseY);
        f.setAlpha(curAlpha * shownFrac);
        int want = shownFrac > 0f ? View.VISIBLE : View.INVISIBLE;
        if (f.getVisibility() != want) {
            f.setVisibility(want);
            // Layout/draw requests made while INVISIBLE are dropped: a widget
            // (resized or updated while hidden) must lay out and draw again
            // the moment it shows, or the host view stays blank.
            if (want == View.VISIBLE) { f.requestLayout(); f.invalidate(); f.view.requestLayout(); f.view.invalidate(); }
        }
    }

    /** At rest (no page offset, fully shown): widgets take their touches. */
    private static boolean takesTouches() { return Math.abs(curDx) < 0.5f && curAlpha >= 0.99f && shownFrac >= 0.99f; }
    /** Pointer that went down on a widget: the whole gesture stays with it. */
    private static boolean gestureOnWidget = false;

    static void attach(Activity a, FrameLayout r) {
        activity = a;
        root = r;
        Context ctx = a.getApplicationContext();
        if (host == null) host = new AppWidgetHost(ctx, HOST_ID);
        mgr = AppWidgetManager.getInstance(ctx);
        // Views belong to the old activity's root after a recreation.
        views.clear();
    }

    static void start() { try { if (host != null) host.startListening(); } catch (Exception e) { Log.w(TAG, "startListening", e); } }
    static void stop() { try { if (host != null) host.stopListening(); } catch (Exception e) { Log.w(TAG, "stopListening", e); } }

    /** Installed providers, one per line: provider \t label \t package \t minW dp \t minH dp \t configurable \t user serial
     *  \t minResizeW dp \t minResizeH dp \t maxResizeW dp \t maxResizeH dp \t targetCellW \t targetCellH \t resizeMode \t app label (PackageManager). */
    static String providers(Context ctx) {
        StringBuilder sb = new StringBuilder();
        android.os.UserManager um = ctx.getSystemService(android.os.UserManager.class);
        for (UserHandle u : um.getUserProfiles()) {
            List<AppWidgetProviderInfo> list;
            try { list = mgr.getInstalledProvidersForProfile(u); } catch (Exception e) { continue; }
            float density = ctx.getResources().getDisplayMetrics().density;
            for (AppWidgetProviderInfo p : list) {
                String label;
                try { label = p.loadLabel(ctx.getPackageManager()); } catch (Exception e) { label = p.provider.getShortClassName(); }
                sb.append(p.provider.flattenToString()).append('\t')
                  .append(label.replace('\t', ' ').replace('\n', ' ')).append('\t')
                  .append(p.provider.getPackageName()).append('\t')
                  .append(Math.round(p.minWidth / density)).append('\t')
                  .append(Math.round(p.minHeight / density)).append('\t')
                  .append(p.configure != null ? 1 : 0).append('\t')
                  .append(um.getSerialNumberForUser(u)).append('\t')
                  .append(Math.round(p.minResizeWidth / density)).append('\t')
                  .append(Math.round(p.minResizeHeight / density)).append('\t')
                  .append(android.os.Build.VERSION.SDK_INT >= 31 ? Math.round(p.maxResizeWidth / density) : 0).append('\t')
                  .append(android.os.Build.VERSION.SDK_INT >= 31 ? Math.round(p.maxResizeHeight / density) : 0).append('\t')
                  .append(android.os.Build.VERSION.SDK_INT >= 31 ? p.targetCellWidth : 0).append('\t')
                  .append(android.os.Build.VERSION.SDK_INT >= 31 ? p.targetCellHeight : 0).append('\t')
                  .append(p.resizeMode).append('\t')
                  .append(appLabel(ctx, p.provider.getPackageName())).append('\n');
            }
        }
        return sb.toString();
    }

    /** PackageManager application label for `pkg`, or "" (Rust builds a readable fallback). */
    private static String appLabel(Context ctx, String pkg) {
        try {
            android.content.pm.PackageManager pm = ctx.getPackageManager();
            CharSequence l = pm.getApplicationLabel(pm.getApplicationInfo(pkg, 0));
            return l == null ? "" : l.toString().replace('\t', ' ').replace('\n', ' ');
        } catch (Exception e) { return ""; }
    }

    /** Draw a provider's preview (or its icon) into `out` as w×h RGBA, fitted and centred. */
    static boolean previewInto(Context ctx, String provider, long serial, int w, int h, java.nio.ByteBuffer out) {
        try {
            android.os.UserManager um = ctx.getSystemService(android.os.UserManager.class);
            UserHandle user = um.getUserForSerialNumber(serial);
            ComponentName cn = ComponentName.unflattenFromString(provider);
            if (user == null || cn == null) return false;
            AppWidgetProviderInfo info = null;
            for (AppWidgetProviderInfo p : mgr.getInstalledProvidersForProfile(user)) {
                if (p.provider.equals(cn)) { info = p; break; }
            }
            if (info == null) return false;
            int dpi = ctx.getResources().getDisplayMetrics().densityDpi;
            android.graphics.drawable.Drawable d = info.loadPreviewImage(ctx, dpi);
            if (d == null) d = info.loadIcon(ctx, dpi);
            if (d == null) return false;
            android.graphics.Bitmap b = android.graphics.Bitmap.createBitmap(w, h, android.graphics.Bitmap.Config.ARGB_8888);
            android.graphics.Canvas c = new android.graphics.Canvas(b);
            int iw = Math.max(1, d.getIntrinsicWidth()), ih = Math.max(1, d.getIntrinsicHeight());
            float k = Math.min((float) w / iw, (float) h / ih);
            int dw = Math.round(iw * k), dh = Math.round(ih * k);
            d.setBounds((w - dw) / 2, (h - dh) / 2, (w + dw) / 2, (h + dh) / 2);
            d.draw(c);
            out.rewind();
            b.copyPixelsToBuffer(out);
            b.recycle();
            return true;
        } catch (Exception e) {
            Log.w(TAG, "preview " + provider + ": " + e);
            return false;
        }
    }

    /** Allocate an id for a pin request (the system binds it on accept). */
    static int allocate() { return host != null ? host.allocateAppWidgetId() : -1; }

    /**
     * Ids bound to Tang's host, minus one mid-bind / configure (pendingId):
     * Rust deletes the ones layout.toml no longer references (leaked ids).
     */
    static int[] boundIds() {
        if (host == null) return null; // not attached yet: Rust asks again
        int[] all;
        try { all = host.getAppWidgetIds(); } catch (Exception e) { return null; }
        int p = pendingId, n = 0;
        int[] out = new int[all.length];
        for (int id : all) if (id != p) out[n++] = id;
        return java.util.Arrays.copyOf(out, n);
    }

    static void free(int id) { try { if (host != null) host.deleteAppWidgetId(id); } catch (Exception ignored) {} }

    /** Allocate and bind a widget for `provider`; returns its id, or -1. The
     *  outcome arrives later via nativeWidgetReady (bind dialog / configure). */
    static int add(String provider, long serial) {
        if (host == null || activity == null) return -1;
        ComponentName cn = ComponentName.unflattenFromString(provider);
        android.os.UserManager um = activity.getSystemService(android.os.UserManager.class);
        UserHandle user = um.getUserForSerialNumber(serial);
        if (cn == null || user == null) return -1;
        int id = host.allocateAppWidgetId();
        pendingId = id;
        boolean bound;
        try { bound = mgr.bindAppWidgetIdIfAllowed(id, user, cn, null); } catch (Exception e) { bound = false; }
        if (bound) {
            configure(id);
        } else {
            Intent i = new Intent(AppWidgetManager.ACTION_APPWIDGET_BIND)
                .putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, id)
                .putExtra(AppWidgetManager.EXTRA_APPWIDGET_PROVIDER, cn)
                .putExtra(AppWidgetManager.EXTRA_APPWIDGET_PROVIDER_PROFILE, user);
            try { activity.startActivityForResult(i, REQ_BIND); }
            catch (Exception e) { Log.w(TAG, "bind", e); finish(id, false); }
        }
        return id;
    }

    private static void configure(int id) {
        AppWidgetProviderInfo info = mgr.getAppWidgetInfo(id);
        if (info != null && info.configure != null) {
            try { host.startAppWidgetConfigureActivityForResult(activity, id, 0, REQ_CONFIGURE, null); return; }
            catch (Exception e) { Log.w(TAG, "configure", e); }
        }
        finish(id, info != null);
    }

    private static void finish(int id, boolean ok) {
        if (!ok) { try { host.deleteAppWidgetId(id); } catch (Exception ignored) {} }
        pendingId = -1;
        LauncherBridge.nativeWidgetReady(id, ok);
    }

    /** Forwarded from LauncherActivity.onActivityResult; true if it was ours. */
    static boolean onActivityResult(int req, int res, Intent data) {
        if (req != REQ_BIND && req != REQ_CONFIGURE) return false;
        int id = data != null ? data.getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, pendingId) : pendingId;
        if (id < 0) return true;
        if (res != Activity.RESULT_OK) { finish(id, false); return true; }
        if (req == REQ_BIND) configure(id); else finish(id, true);
        return true;
    }

    /** Lay widget `id` at (l, t, w, h) physical px; dp size for the provider's options. */
    static void place(int id, int l, int t, int w, int h, int wDp, int hDp) {
        if (activity == null) return;
        post(() -> {
            Frame f = views.get(id);
            if (f == null) {
                AppWidgetProviderInfo info = mgr.getAppWidgetInfo(id);
                if (info == null) return;
                AppWidgetHostView v = host.createView(activity.getApplicationContext(), id, info);
                f = new Frame(activity, id, v);
                views.put(id, f);
                // Top-start at (0,0): layout never positions the frame, apply() does.
                root.addView(f, new FrameLayout.LayoutParams(w, h, android.view.Gravity.TOP | android.view.Gravity.START));
            }
            FrameLayout.LayoutParams lp = (FrameLayout.LayoutParams) f.getLayoutParams();
            boolean fresh = f.sentW != wDp || f.sentH != hDp;
            if (lp.width != w || lp.height != h) {
                lp.width = w; lp.height = h;
                f.setLayoutParams(lp);
            }
            if (fresh) {
                // Widgets lay themselves out from these options (Android 12+
                // responsive layouts from the size list): send them on creation
                // and on every size change.
                f.sentW = wDp; f.sentH = hDp;
                if (android.os.Build.VERSION.SDK_INT >= 31) {
                    java.util.ArrayList<android.util.SizeF> sizes = new java.util.ArrayList<>();
                    sizes.add(new android.util.SizeF(wDp, hDp));
                    try { f.view.updateAppWidgetSize(new Bundle(), sizes); } catch (Exception e) { Log.w(TAG, "updateAppWidgetSize", e); }
                } else {
                    Bundle o = new Bundle();
                    o.putInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, wDp);
                    o.putInt(AppWidgetManager.OPTION_APPWIDGET_MAX_WIDTH, wDp);
                    o.putInt(AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT, hDp);
                    o.putInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, hDp);
                    try { f.view.updateAppWidgetOptions(o); } catch (Exception ignored) {}
                }
            }
            if (fresh) { f.view.requestLayout(); f.view.invalidate(); }
            f.baseX = l;
            f.baseY = t;
            apply(f);
            f.setVisibility(visible ? View.VISIBLE : View.INVISIBLE);
        });
    }

    /** Drop views Rust no longer places (keeps ids bound). */
    static void retain(int[] ids) {
        if (activity == null) return;
        post(() -> {
            java.util.HashSet<Integer> keep = new java.util.HashSet<>();
            for (int i : ids) keep.add(i);
            for (Integer id : new java.util.ArrayList<>(views.keySet())) {
                if (!keep.contains(id)) root.removeView(views.remove(id));
            }
        });
    }

    static void remove(int id) {
        if (activity == null) return;
        post(() -> {
            Frame f = views.remove(id);
            if (f != null) root.removeView(f);
            try { host.deleteAppWidgetId(id); } catch (Exception ignored) {}
        });
    }

    /** Widgets hide while GPUI draws something over home (drawer, menus, drag). */
    static void setVisible(boolean v) {
        if (activity == null) return;
        visible = v;
        post(() -> {
            if (shownAnim != null) shownAnim.cancel();
            float to = v ? 1f : 0f;
            if (shownFrac == to) { for (Frame f : views.values()) apply(f); return; }
            // Fade with the sheet/scrim that covers (or uncovers) home; follows
            // the system animator scale (0 = instant), like every Tang motion.
            shownAnim = android.animation.ValueAnimator.ofFloat(shownFrac, to);
            shownAnim.setDuration(v ? 180 : 120);
            shownAnim.setInterpolator(new android.view.animation.DecelerateInterpolator());
            shownAnim.addUpdateListener(a -> {
                shownFrac = (float) a.getAnimatedValue();
                for (Frame f : views.values()) apply(f);
            });
            shownAnim.addListener(new android.animation.AnimatorListenerAdapter() {
                @Override public void onAnimationEnd(android.animation.Animator a) {
                    shownFrac = to;
                    for (Frame f : views.values()) apply(f);
                }
            });
            shownAnim.start();
        });
    }

    /**
     * Page motion for the widget frames (motion-entrances C23): they ride
     * the grid page's horizontal offset and fade with home, as render-thread
     * properties only (no relayout). Rust sends it only when it changes.
     */
    static void transform(float dx, float alpha) {
        if (activity == null) return;
        post(() -> {
            curDx = dx;
            curAlpha = alpha;
            for (Frame f : views.values()) apply(f);
        });
    }

    /** Should this touch go to the widget views instead of GPUI? */
    static boolean routeToViews(MotionEvent e) {
        int a = e.getActionMasked();
        if (a == MotionEvent.ACTION_DOWN) {
            gestureOnWidget = false;
            if (visible && takesTouches()) {
                for (Frame f : views.values()) {
                    // A frame mid-fade (home's search swap, a page swipe) takes no
                    // touches: GPUI's results / pages are already on top of it.
                    if (f.getVisibility() == View.VISIBLE && e.getX() >= f.getX() && e.getX() < f.getX() + f.getWidth()
                            && e.getY() >= f.getY() && e.getY() < f.getY() + f.getHeight()) {
                        gestureOnWidget = true;
                        break;
                    }
                }
            }
        }
        boolean r = gestureOnWidget;
        if (a == MotionEvent.ACTION_UP || a == MotionEvent.ACTION_CANCEL) gestureOnWidget = false;
        return r;
    }

    /** Wraps a widget view: intercepts a long-press for Tang's widget menu. */
    static final class Frame extends FrameLayout {
        final int id;
        final AppWidgetHostView view;
        int sentW = -1, sentH = -1;
        /** Grid position (physical px) from Rust; the page offset is added in apply(). */
        float baseX, baseY;
        private final Handler h = new Handler(Looper.getMainLooper());
        private float downX, downY;
        private boolean fired;
        private final Runnable longPress;

        Frame(Context c, int id, AppWidgetHostView v) {
            super(c);
            this.id = id;
            this.view = v;
            this.longPress = () -> {
                fired = true;
                performHapticFeedback(android.view.HapticFeedbackConstants.LONG_PRESS);
                LauncherBridge.nativeWidgetLongPress(id);
            };
            addView(v, new FrameLayout.LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT));
        }

        @Override public boolean onInterceptTouchEvent(MotionEvent e) {
            int slop = ViewConfiguration.get(getContext()).getScaledTouchSlop();
            switch (e.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    fired = false; downX = e.getX(); downY = e.getY();
                    h.postDelayed(longPress, ViewConfiguration.getLongPressTimeout());
                    break;
                case MotionEvent.ACTION_MOVE:
                    if (Math.abs(e.getX() - downX) > slop || Math.abs(e.getY() - downY) > slop) h.removeCallbacks(longPress);
                    break;
                case MotionEvent.ACTION_UP:
                case MotionEvent.ACTION_CANCEL:
                    h.removeCallbacks(longPress);
                    break;
            }
            return fired;
        }

        @Override public boolean onTouchEvent(MotionEvent e) {
            // After a long-press the rest of the gesture is ours (swallowed).
            if (e.getActionMasked() == MotionEvent.ACTION_UP || e.getActionMasked() == MotionEvent.ACTION_CANCEL) h.removeCallbacks(longPress);
            return fired;
        }
    }
}
