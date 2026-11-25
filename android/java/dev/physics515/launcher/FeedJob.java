package dev.physics515.launcher;

import android.app.job.JobInfo;
import android.app.job.JobParameters;
import android.app.job.JobScheduler;
import android.app.job.JobService;
import android.content.ComponentName;
import android.content.Context;
import android.util.Log;

/**
 * −1 feed refresh (Phase 7). Periodic JobScheduler job constrained to charging AND
 * unmetered, every 2 h at most often: no alarms, no wake locks, no foreground service.
 * The work itself (HTTPS, conditional GET, backoff, store) is Rust: nativeRefresh.
 */
public final class FeedJob extends JobService {
    static final int JOB_ID = 7001;
    private static final String TAG = "tang";
    static { System.loadLibrary("launcher"); }

    static native int nativeRefresh(String filesDir, String ctx);

    static void configure(Context c, boolean on) {
        JobScheduler js = c.getSystemService(JobScheduler.class);
        if (!on) { js.cancel(JOB_ID); return; }
        if (js.getPendingJob(JOB_ID) != null) return;
        js.schedule(new JobInfo.Builder(JOB_ID, new ComponentName(c, FeedJob.class))
                .setRequiresCharging(true)
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_UNMETERED)
                .setPeriodic(2 * 3600_000L)
                .setPersisted(true)
                .build());
    }

    @Override public boolean onStartJob(JobParameters p) {
        new Thread(() -> {
            int n = -1;
            try { n = nativeRefresh(getFilesDir().getAbsolutePath(), context()); } catch (Throwable t) { Log.w(TAG, "feed job: " + t); }
            jobFinished(p, n < 0);
        }, "feed").start();
        return true;
    }

    /** "screen,charging,unmetered" as 0/1 at job start, for the exit-test log. */
    private String context() {
        android.os.PowerManager pm = getSystemService(android.os.PowerManager.class);
        android.os.BatteryManager bm = getSystemService(android.os.BatteryManager.class);
        android.net.ConnectivityManager cm = getSystemService(android.net.ConnectivityManager.class);
        android.net.NetworkCapabilities nc = cm.getNetworkCapabilities(cm.getActiveNetwork());
        boolean screen = pm != null && pm.isInteractive();
        // "Plugged in" is what the job constraint means; isCharging() is false when a full battery pauses charging.
        android.content.Intent b = registerReceiver(null, new android.content.IntentFilter(android.content.Intent.ACTION_BATTERY_CHANGED));
        boolean charging = (b != null && b.getIntExtra(android.os.BatteryManager.EXTRA_PLUGGED, 0) != 0) || (bm != null && bm.isCharging());
        boolean unmetered = nc != null && nc.hasCapability(android.net.NetworkCapabilities.NET_CAPABILITY_NOT_METERED);
        return (screen ? 1 : 0) + "," + (charging ? 1 : 0) + "," + (unmetered ? 1 : 0);
    }

    @Override public boolean onStopJob(JobParameters p) { return true; }
}
