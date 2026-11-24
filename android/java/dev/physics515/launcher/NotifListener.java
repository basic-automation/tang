package dev.physics515.launcher;

import android.app.Notification;
import android.content.ComponentName;
import android.content.Context;
import android.os.Bundle;
import android.service.notification.NotificationListenerService;
import android.service.notification.StatusBarNotification;

import java.util.HashMap;

/**
 * Notification dots: keeps a per-(user, package) summary of active,
 * dismissible notifications and hands it to Rust as text lines
 * "serial \t package \t count \t title \t text".
 */
public class NotifListener extends NotificationListenerService {
    private static NotifListener live;
    /** Latest summary; kept so the launcher can fetch it once its native
     *  library is loaded (the system may bind this listener first, in a fresh
     *  process where calling a native would throw UnsatisfiedLinkError). */
    static volatile String last = "";
    /** Set by LauncherActivity after System.loadLibrary. */
    static volatile boolean nativeReady = false;

    private static void deliver(String lines) {
        last = lines;
        if (!nativeReady) return;
        try { LauncherBridge.nativeNotifications(lines); } catch (Throwable t) { nativeReady = false; }
    }

    /** Called by the launcher once Rust is up: hand over what we have. */
    static void launcherReady() {
        nativeReady = true;
        NotifListener l = live;
        if (l != null) l.publish(); else deliver(last);
    }

    @Override public void onListenerConnected() { live = this; publish(); }
    @Override public void onListenerDisconnected() { if (live == this) live = null; deliver(""); }
    @Override public void onNotificationPosted(StatusBarNotification sbn) { publish(); }
    @Override public void onNotificationRemoved(StatusBarNotification sbn) { publish(); }

    private void publish() {
        StatusBarNotification[] all;
        try { all = getActiveNotifications(); } catch (Exception e) { return; }
        if (all == null) return;
        android.os.UserManager um = getSystemService(android.os.UserManager.class);
        HashMap<String, String[]> by = new HashMap<>();
        HashMap<String, Integer> count = new HashMap<>();
        for (StatusBarNotification s : all) {
            Notification n = s.getNotification();
            // Dots are for things to look at: skip ongoing (media, calls) and group summaries.
            if (s.isOngoing() || (n.flags & Notification.FLAG_GROUP_SUMMARY) != 0) continue;
            long serial = um.getSerialNumberForUser(s.getUser());
            String key = serial + "\t" + s.getPackageName();
            count.put(key, count.getOrDefault(key, 0) + 1);
            Bundle x = n.extras;
            CharSequence title = x.getCharSequence(Notification.EXTRA_TITLE);
            CharSequence text = x.getCharSequence(Notification.EXTRA_TEXT);
            if (!by.containsKey(key)) by.put(key, new String[] { clean(title), clean(text) });
        }
        StringBuilder sb = new StringBuilder();
        for (String key : count.keySet()) {
            String[] t = by.get(key);
            sb.append(key).append('\t').append(count.get(key)).append('\t').append(t[0]).append('\t').append(t[1]).append('\n');
        }
        deliver(sb.toString());
    }

    private static String clean(CharSequence c) {
        return c == null ? "" : c.toString().replace('\t', ' ').replace('\n', ' ');
    }

    /** Is Tang allowed to read notifications? */
    static boolean enabled(Context ctx) {
        String flat = android.provider.Settings.Secure.getString(ctx.getContentResolver(), "enabled_notification_listeners");
        return flat != null && flat.contains(new ComponentName(ctx, NotifListener.class).flattenToString());
    }
}
