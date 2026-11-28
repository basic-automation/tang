package dev.physics515.launcher;

import android.app.job.JobInfo;
import android.app.job.JobParameters;
import android.app.job.JobScheduler;
import android.app.job.JobService;
import android.content.ComponentName;
import android.content.Context;
import android.content.SharedPreferences;
import android.util.Log;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.net.URL;
import java.nio.charset.StandardCharsets;

import javax.net.ssl.HttpsURLConnection;

/**
 * Glance weather (Phase 6). Periodic JobScheduler job, constrained to
 * charging AND unmetered: never wakes the device, no alarms, no wake locks.
 * The URL (built and tested in Rust) carries only coordinates and units.
 * Writes files/weather.json = {"fetched_at": s, "forecast": body}.
 */
public final class WeatherJob extends JobService {
    static final int JOB_ID = 6001;
    private static final String TAG = "launcher";

    static SharedPreferences prefs(Context c) { return c.getSharedPreferences("weather", MODE_PRIVATE); }

    /** On: store the URL, schedule the job. Off: cancel and delete the cache. */
    static void configure(Context c, boolean on, String url, int hours) {
        JobScheduler js = c.getSystemService(JobScheduler.class);
        if (!on) {
            prefs(c).edit().clear().apply();
            js.cancel(JOB_ID);
            new File(c.getFilesDir(), "weather.json").delete();
            return;
        }
        JobInfo pending = js.getPendingJob(JOB_ID);
        if (pending != null && url.equals(prefs(c).getString("url", null))
                && pending.getIntervalMillis() == Math.max(1, hours) * 3600_000L) return;
        prefs(c).edit().putString("url", url).apply();
        JobInfo job = new JobInfo.Builder(JOB_ID, new ComponentName(c, WeatherJob.class))
                .setRequiresCharging(true)
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_UNMETERED)
                .setPeriodic(Math.max(1, hours) * 3600_000L)
                .setPersisted(true)
                .build();
        js.schedule(job);
    }

    static String get(String url) throws Exception {
        HttpsURLConnection h = (HttpsURLConnection) new URL(url).openConnection();
        h.setConnectTimeout(15_000);
        h.setReadTimeout(15_000);
        h.setUseCaches(false);
        h.setRequestProperty("User-Agent", "Tang");
        try (InputStream in = h.getInputStream()) {
            if (h.getResponseCode() != 200) throw new Exception("HTTP " + h.getResponseCode());
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] b = new byte[8192];
            int n;
            while ((n = in.read(b)) > 0) {
                out.write(b, 0, n);
                if (out.size() > 1 << 20) throw new Exception("response too large");
            }
            return out.toString(StandardCharsets.UTF_8.name());
        } finally {
            h.disconnect();
        }
    }

    /** Fetch now (job thread, or right after Turn on). True on success. */
    static synchronized boolean fetch(Context c) {
        String url = prefs(c).getString("url", null);
        if (url == null || !url.startsWith("https://")) return false;
        GlanceLog.log(c, "weather-fetch-start");
        try {
            String body = get(url);
            String file = "{\"fetched_at\": " + (System.currentTimeMillis() / 1000) + ", \"forecast\": " + body + "}";
            // One fetch at a time (Turn on and the first job run can overlap),
            // each through its own temp file, then an atomic rename.
            File tmp = File.createTempFile("weather", ".tmp", c.getFilesDir());
            try (FileOutputStream o = new FileOutputStream(tmp)) { o.write(file.getBytes(StandardCharsets.UTF_8)); }
            if (!tmp.renameTo(new File(c.getFilesDir(), "weather.json"))) { tmp.delete(); return false; }
            try { LauncherBridge.nativeGlanceChanged(); } catch (Throwable t) { /* job process without the UI */ }
            GlanceLog.log(c, "weather-fetch-ok");
            return true;
        } catch (Exception e) {
            Log.w(TAG, "weather: " + e);
            GlanceLog.log(c, "weather-fetch-fail");
            return false;
        }
    }

    @Override public boolean onStartJob(JobParameters p) {
        GlanceLog.log(this, "job-start");
        new Thread(() -> jobFinished(p, !fetch(this)), "weather").start();
        return true;
    }

    @Override public boolean onStopJob(JobParameters p) { return true; }
}
