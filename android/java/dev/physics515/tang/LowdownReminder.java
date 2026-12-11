package dev.physics515.tang;

import android.app.AlarmManager;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/**
 * Phase 9 screen-off reminders (off by default, decision 2): one alarm for the next leave-by or
 * start, and one notification when it rings. Nothing is scheduled while the setting is off, so
 * the 0-wakeup battery gate holds then. The text comes from Rust at schedule time and is never logged.
 */
public class LowdownReminder extends BroadcastReceiver {
    static final String CHANNEL = "lowdown-reminders";

    private static PendingIntent pi(Context c, String text) {
        Intent i = new Intent(c, LowdownReminder.class);
        if (text != null) i.putExtra("text", text);
        return PendingIntent.getBroadcast(c, 9101, i, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
    }

    /** at ≤ 0 cancels. Exact when the user allows exact alarms, else the inexact while-idle alarm. */
    static void schedule(Context c, long at, String text) {
        AlarmManager am = c.getSystemService(AlarmManager.class);
        if (am == null) return;
        if (at <= 0) { am.cancel(pi(c, null)); LowdownLog.log(c, "reminder-cancel"); return; }
        if (am.canScheduleExactAlarms()) am.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pi(c, text));
        else am.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pi(c, text));
        LowdownLog.log(c, "reminder-scheduled");
    }

    @Override public void onReceive(Context c, Intent intent) {
        LowdownLog.log(c, "reminder-fire");
        NotificationManager nm = c.getSystemService(NotificationManager.class);
        if (nm == null || !nm.areNotificationsEnabled()) return;
        if (nm.getNotificationChannel(CHANNEL) == null) {
            nm.createNotificationChannel(new NotificationChannel(CHANNEL, "Lowdown reminders", NotificationManager.IMPORTANCE_DEFAULT));
        }
        String text = intent.getStringExtra("text");
        Intent open = c.getPackageManager().getLaunchIntentForPackage(c.getPackageName());
        PendingIntent tap = open == null ? null : PendingIntent.getActivity(c, 9102, open, PendingIntent.FLAG_IMMUTABLE);
        Notification n = new Notification.Builder(c, CHANNEL)
                .setSmallIcon(android.R.drawable.ic_lock_idle_alarm)
                .setContentTitle(text == null ? "Coming up" : text)
                .setContentIntent(tap)
                .setAutoCancel(true)
                .build();
        nm.notify(9101, n);
    }
}
