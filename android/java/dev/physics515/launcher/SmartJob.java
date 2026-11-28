package dev.physics515.launcher;

import android.app.job.JobInfo;
import android.app.job.JobParameters;
import android.app.job.JobScheduler;
import android.app.job.JobService;
import android.content.ComponentName;
import android.content.Context;
import android.util.Log;

/**
 * Smart topics (Phase 7.5): embeds new feed articles about once an hour when the phone is
 * NOT charging (while charging, passes run right after each refresh instead). No network,
 * battery-not-low only, no wake locks. The work is Rust: nativeSmartPass.
 */
public final class SmartJob extends JobService {
    static final int JOB_ID = 7003;
    private static final String TAG = "tang";
    static { System.loadLibrary("launcher"); }

    static native int nativeSmartPass(String filesDir);

    static void configure(Context c, boolean on) {
        JobScheduler js = c.getSystemService(JobScheduler.class);
        if (!on) { js.cancel(JOB_ID); return; }
        if (js.getPendingJob(JOB_ID) != null) return;
        js.schedule(new JobInfo.Builder(JOB_ID, new ComponentName(c, SmartJob.class))
                .setRequiresBatteryNotLow(true)
                .setPeriodic(3600_000L, 15 * 60_000L)
                .setPersisted(true)
                .build());
    }

    @Override public boolean onStartJob(JobParameters p) {
        new Thread(() -> {
            try { nativeSmartPass(getFilesDir().getAbsolutePath()); } catch (Throwable t) { Log.w(TAG, "smart job: " + t); }
            jobFinished(p, false);
        }, "smart").start();
        return true;
    }

    @Override public boolean onStopJob(JobParameters p) { return true; }
}
