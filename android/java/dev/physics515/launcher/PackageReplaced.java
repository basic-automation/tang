package dev.physics515.launcher;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** An app update drops our JobScheduler jobs: put the weather and calendar jobs back. */
public final class PackageReplaced extends BroadcastReceiver {
    @Override public void onReceive(Context c, Intent i) {
        if (Intent.ACTION_MY_PACKAGE_REPLACED.equals(i.getAction())) { WeatherJob.reschedule(c); CalendarJob.reschedule(c); }
    }
}
