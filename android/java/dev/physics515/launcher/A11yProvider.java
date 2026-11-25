package dev.physics515.launcher;

import android.app.Activity;
import android.graphics.Rect;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;
import android.view.ViewParent;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityManager;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.accessibility.AccessibilityNodeProvider;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/**
 * Phase 3.7 K: virtual accessibility nodes for the GPUI surface. Everything
 * is drawn on one SurfaceView, so TalkBack would otherwise see one blank
 * view. Rust sends the frame's nodes (bounds, role, label, flags; topmost
 * last) through {@link LauncherBridge#a11yUpdate} only when they change and
 * only while an accessibility service is on.
 *
 * Click and long click are replayed as synthetic touches at the node's
 * centre through the activity, so they reach exactly the handlers a finger
 * does; dismiss is replayed as Back. Explore-by-touch maps hover points to
 * the topmost node. Limits: no ACTION_SET_TEXT (typing goes through the IME
 * as usual) and no scroll actions yet.
 */
final class A11yProvider extends AccessibilityNodeProvider {
    static final int CLICKABLE = 1, LONG_CLICKABLE = 1 << 1, CHECKABLE = 1 << 2, CHECKED = 1 << 3,
            SELECTED = 1 << 4, DISABLED = 1 << 5, FOCUSED = 1 << 6, EDITABLE = 1 << 7,
            SCROLLABLE = 1 << 8, DISMISSABLE = 1 << 9, HEADING = 1 << 10;
    private static final int NONE = Integer.MIN_VALUE;
    private static final String[] CLASSES = {
        "android.widget.Button", "android.widget.EditText", "android.widget.ImageView",
        "android.view.View", "android.view.ViewGroup", "android.widget.Switch",
    };

    private static final class Node {
        int id, l, t, r, b, role, flags;
        String text;
    }

    private static A11yProvider live;

    private final Activity activity;
    private final View host;
    private final AccessibilityManager am;
    private final Handler main = new Handler(Looper.getMainLooper());
    private List<Node> nodes = Collections.emptyList();
    private int focused = NONE, hovered = NONE;
    private boolean changePending;

    private A11yProvider(Activity activity, View host) {
        this.activity = activity;
        this.host = host;
        this.am = activity.getSystemService(AccessibilityManager.class);
    }

    /** Install on `host` (the GPUI surface) and start reporting the service state. */
    static void attach(Activity activity, View host) {
        A11yProvider p = new A11yProvider(activity, host);
        live = p;
        host.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_YES);
        host.setAccessibilityDelegate(new View.AccessibilityDelegate() {
            @Override public AccessibilityNodeProvider getAccessibilityNodeProvider(View h) { return p; }
        });
        host.setOnHoverListener((v, e) -> p.hover(e));
        if (p.am != null) {
            p.am.addAccessibilityStateChangeListener(on -> nativeEnabled(on));
            nativeEnabled(p.am.isEnabled());
        }
    }

    /** Called from Rust (any thread): replace the node list. */
    static void update(String encoded) {
        List<Node> parsed = parse(encoded);
        A11yProvider p = live;
        if (p == null) return;
        p.main.post(() -> {
            p.nodes = parsed;
            p.contentChanged();
        });
    }

    private static List<Node> parse(String s) {
        List<Node> out = new ArrayList<>();
        if (s == null) return out;
        for (String line : s.split("\n")) {
            String[] f = line.split("\t", 8);
            if (f.length < 8) continue;
            try {
                Node n = new Node();
                n.id = Integer.parseInt(f[0]);
                n.l = Integer.parseInt(f[1]);
                n.t = Integer.parseInt(f[2]);
                n.r = Integer.parseInt(f[3]);
                n.b = Integer.parseInt(f[4]);
                n.role = Integer.parseInt(f[5]);
                n.flags = Integer.parseInt(f[6]);
                n.text = f[7];
                out.add(n);
            } catch (NumberFormatException e) {
                // Skip a malformed line; the rest still announce.
            }
        }
        return out;
    }

    /** One TYPE_WINDOW_CONTENT_CHANGED per 100 ms at most. */
    private void contentChanged() {
        if (changePending) return;
        changePending = true;
        main.postDelayed(() -> {
            changePending = false;
            if (find(focused) == null) focused = NONE;
            if (find(hovered) == null) hovered = NONE;
            host.sendAccessibilityEvent(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED);
        }, 100);
    }

    private Node find(int id) {
        if (id == NONE) return null;
        for (Node n : nodes) if (n.id == id) return n;
        return null;
    }

    private Node at(float x, float y) {
        for (int i = nodes.size() - 1; i >= 0; i--) {
            Node n = nodes.get(i);
            if (x >= n.l && x < n.r && y >= n.t && y < n.b) return n;
        }
        return null;
    }

    @Override public AccessibilityNodeInfo createAccessibilityNodeInfo(int vid) {
        if (vid == View.NO_ID) {
            AccessibilityNodeInfo info = AccessibilityNodeInfo.obtain(host);
            host.onInitializeAccessibilityNodeInfo(info);
            for (Node n : nodes) info.addChild(host, n.id);
            return info;
        }
        Node n = find(vid);
        if (n == null) return null;
        AccessibilityNodeInfo info = AccessibilityNodeInfo.obtain();
        info.setSource(host, n.id);
        info.setParent(host);
        info.setPackageName(host.getContext().getPackageName());
        info.setClassName(CLASSES[Math.max(0, Math.min(CLASSES.length - 1, n.role))]);
        if (n.role == 1) {
            info.setText(n.text);
            info.setEditable((n.flags & EDITABLE) != 0);
        } else {
            info.setContentDescription(n.text);
        }
        if (n.role == 4 && android.os.Build.VERSION.SDK_INT >= 28) info.setPaneTitle(n.text);
        if ((n.flags & HEADING) != 0 && android.os.Build.VERSION.SDK_INT >= 28) info.setHeading(true);
        int[] at = new int[2];
        host.getLocationOnScreen(at);
        info.setBoundsInScreen(new Rect(n.l + at[0], n.t + at[1], n.r + at[0], n.b + at[1]));
        info.setVisibleToUser(true);
        info.setEnabled((n.flags & DISABLED) == 0);
        info.setFocusable(true);
        info.setFocused((n.flags & FOCUSED) != 0);
        info.setSelected((n.flags & SELECTED) != 0);
        info.setCheckable((n.flags & CHECKABLE) != 0);
        info.setChecked((n.flags & CHECKED) != 0);
        info.setScrollable((n.flags & SCROLLABLE) != 0);
        info.setAccessibilityFocused(focused == n.id);
        info.addAction(focused == n.id ? AccessibilityNodeInfo.AccessibilityAction.ACTION_CLEAR_ACCESSIBILITY_FOCUS
                : AccessibilityNodeInfo.AccessibilityAction.ACTION_ACCESSIBILITY_FOCUS);
        if ((n.flags & DISABLED) == 0) {
            if ((n.flags & CLICKABLE) != 0) {
                info.setClickable(true);
                info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_CLICK);
            }
            if ((n.flags & LONG_CLICKABLE) != 0) {
                info.setLongClickable(true);
                info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_LONG_CLICK);
            }
            if ((n.flags & DISMISSABLE) != 0) {
                info.setDismissable(true);
                info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_DISMISS);
            }
        }
        return info;
    }

    @Override public boolean performAction(int vid, int action, Bundle args) {
        if (vid == View.NO_ID) return host.performAccessibilityAction(action, args);
        Node n = find(vid);
        if (n == null) return false;
        switch (action) {
            case AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS:
                if (focused == n.id) return false;
                if (focused != NONE) send(focused, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED);
                focused = n.id;
                host.invalidate();
                send(n.id, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED);
                return true;
            case AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS:
                if (focused != n.id) return false;
                focused = NONE;
                host.invalidate();
                send(n.id, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED);
                return true;
            case AccessibilityNodeInfo.ACTION_CLICK:
                if ((n.flags & (CLICKABLE | DISABLED)) != CLICKABLE) return false;
                tap(n, false);
                send(n.id, AccessibilityEvent.TYPE_VIEW_CLICKED);
                return true;
            case AccessibilityNodeInfo.ACTION_LONG_CLICK:
                if ((n.flags & (LONG_CLICKABLE | DISABLED)) != LONG_CLICKABLE) return false;
                tap(n, true);
                send(n.id, AccessibilityEvent.TYPE_VIEW_LONG_CLICKED);
                return true;
            case AccessibilityNodeInfo.ACTION_DISMISS:
                if ((n.flags & DISMISSABLE) == 0) return false;
                activity.onBackPressed();
                return true;
            default:
                return false;
        }
    }

    /** A finger tap (or long press) at the node's centre, through the activity. */
    private void tap(Node n, boolean longPress) {
        int[] at = new int[2];
        host.getLocationInWindow(at);
        float x = (n.l + n.r) / 2f + at[0], y = (n.t + n.b) / 2f + at[1];
        long down = SystemClock.uptimeMillis();
        MotionEvent d = MotionEvent.obtain(down, down, MotionEvent.ACTION_DOWN, x, y, 0);
        activity.dispatchTouchEvent(d);
        d.recycle();
        long hold = longPress ? ViewConfiguration.getLongPressTimeout() + 150 : 40;
        main.postDelayed(() -> {
            long now = SystemClock.uptimeMillis();
            MotionEvent u = MotionEvent.obtain(down, now, MotionEvent.ACTION_UP, x, y, 0);
            activity.dispatchTouchEvent(u);
            u.recycle();
        }, hold);
    }

    private boolean hover(MotionEvent e) {
        if (am == null || !am.isTouchExplorationEnabled()) return false;
        int id = NONE;
        switch (e.getActionMasked()) {
            case MotionEvent.ACTION_HOVER_ENTER:
            case MotionEvent.ACTION_HOVER_MOVE: {
                Node n = at(e.getX(), e.getY());
                if (n != null) id = n.id;
                break;
            }
            case MotionEvent.ACTION_HOVER_EXIT:
                break;
            default:
                return false;
        }
        if (id != hovered) {
            int old = hovered;
            hovered = id;
            if (id != NONE) send(id, AccessibilityEvent.TYPE_VIEW_HOVER_ENTER);
            if (old != NONE) send(old, AccessibilityEvent.TYPE_VIEW_HOVER_EXIT);
        }
        return id != NONE;
    }

    private void send(int vid, int type) {
        Node n = find(vid);
        ViewParent parent = host.getParent();
        if (n == null || parent == null || am == null || !am.isEnabled()) return;
        AccessibilityEvent ev = AccessibilityEvent.obtain(type);
        ev.setPackageName(host.getContext().getPackageName());
        ev.setClassName(CLASSES[Math.max(0, Math.min(CLASSES.length - 1, n.role))]);
        ev.setSource(host, n.id);
        ev.setContentDescription(n.text);
        ev.setEnabled((n.flags & DISABLED) == 0);
        parent.requestSendAccessibilityEvent(host, ev);
    }

    private static native void nativeEnabled(boolean on);
}
