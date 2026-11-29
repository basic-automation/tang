package dev.physics515.launcher;

import android.app.job.JobInfo;
import android.app.job.JobParameters;
import android.app.job.JobScheduler;
import android.app.job.JobService;
import android.content.ComponentName;
import android.content.Context;
import android.content.SharedPreferences;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;
import android.util.Log;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.security.KeyStore;
import java.util.concurrent.atomic.AtomicBoolean;

import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;
import javax.net.ssl.HttpsURLConnection;

/**
 * Calendar links (docs/design/calendars.md). ICS URLs are secrets (Proton's
 * share link decrypts the calendar), so they live AES-256-GCM encrypted under
 * a non-exportable Android Keystore key; Rust never sees them at rest.
 * Periodic JobScheduler job: unmetered + battery not low, no alarms, no wake
 * locks. Conditional GET; writes files/calendars/<id>.ics atomically.
 */
public final class CalendarJob extends JobService {
    static final int JOB_ID = 6003;
    private static final String TAG = "launcher";
    private static final String KEY = "tang-calendars";
    private static final int MAX = 2 << 20;

    static SharedPreferences prefs(Context c) { return c.getSharedPreferences("calendars", MODE_PRIVATE); }
    static File dir(Context c) { File d = new File(c.getFilesDir(), "calendars"); d.mkdirs(); return d; }
    private static boolean safeId(String id) { return id != null && id.matches("[a-z0-9-]{1,32}"); }

    // ── Keystore box ────────────────────────────────────────────────────────

    private static SecretKey key() throws Exception {
        KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
        ks.load(null);
        KeyStore.Entry e = ks.getEntry(KEY, null);
        if (e instanceof KeyStore.SecretKeyEntry) return ((KeyStore.SecretKeyEntry) e).getSecretKey();
        KeyGenerator g = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        g.init(new KeyGenParameterSpec.Builder(KEY, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build());
        return g.generateKey();
    }

    static String seal(String plain) throws Exception {
        Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
        c.init(Cipher.ENCRYPT_MODE, key());
        byte[] iv = c.getIV(), ct = c.doFinal(plain.getBytes(StandardCharsets.UTF_8));
        return Base64.encodeToString(iv, Base64.NO_WRAP) + ":" + Base64.encodeToString(ct, Base64.NO_WRAP);
    }

    static String open(String sealed) throws Exception {
        String[] p = sealed.split(":", 2);
        Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
        c.init(Cipher.DECRYPT_MODE, key(), new GCMParameterSpec(128, Base64.decode(p[0], Base64.NO_WRAP)));
        return new String(c.doFinal(Base64.decode(p[1], Base64.NO_WRAP)), StandardCharsets.UTF_8);
    }

    /** Store a link (https only; Rust normalised it). */
    static boolean put(Context c, String id, String url) {
        if (!safeId(id) || url == null || !url.startsWith("https://")) return false;
        try {
            prefs(c).edit().putString("url." + id, seal(url)).remove("etag." + id).remove("lm." + id).remove("status." + id).apply();
            return true;
        } catch (Exception e) { Log.w(TAG, "calendar seal: " + e.getClass().getSimpleName()); return false; }
    }

    /** Forget a link: ciphertext, validators, status, cached file. */
    static void remove(Context c, String id) {
        if (!safeId(id)) return;
        prefs(c).edit().remove("url." + id).remove("etag." + id).remove("lm." + id).remove("status." + id).remove("at." + id).apply();
        new File(dir(c), id + ".ics").delete();
        if (ids(c).length == 0) c.getSystemService(JobScheduler.class).cancel(JOB_ID);
    }

    static String[] ids(Context c) {
        java.util.ArrayList<String> v = new java.util.ArrayList<>();
        for (String k : prefs(c).getAll().keySet()) if (k.startsWith("url.")) v.add(k.substring(4));
        java.util.Collections.sort(v);
        return v.toArray(new String[0]);
    }

    // ── schedule ────────────────────────────────────────────────────────────

    static void configure(Context c, int hours) {
        JobScheduler js = c.getSystemService(JobScheduler.class);
        if (ids(c).length == 0) { js.cancel(JOB_ID); return; }
        long ms = Math.max(1, hours) * 3600_000L;
        JobInfo pending = js.getPendingJob(JOB_ID);
        if (pending != null && pending.getIntervalMillis() == ms) return;
        prefs(c).edit().putInt("hours", Math.max(1, hours)).apply();
        js.schedule(new JobInfo.Builder(JOB_ID, new ComponentName(c, CalendarJob.class))
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_UNMETERED)
                .setRequiresBatteryNotLow(true)
                .setPeriodic(ms)
                .setPersisted(true)
                .build());
        LowdownLog.log(c, "cal-job-scheduled");
    }

    static void reschedule(Context c) { configure(c, prefs(c).getInt("hours", 6)); }

    // ── fetch ───────────────────────────────────────────────────────────────

    private static final AtomicBoolean inFlight = new AtomicBoolean();

    /** One background pass over every link (or just `only`); dropped if one runs. */
    static void fetchAsync(Context c, String only) {
        if (!inFlight.compareAndSet(false, true)) return;
        new Thread(() -> {
            try { fetchAll(c, only); } finally { inFlight.set(false); }
        }, "calendar-fetch").start();
    }

    static boolean fetchAll(Context c, String only) {
        boolean ok = true, changed = false;
        for (String id : ids(c)) {
            if (only != null && !only.isEmpty() && !only.equals(id)) continue;
            int r = fetch(c, id);
            ok &= r >= 0;
            changed |= r == 1;
        }
        if (changed) { try { LauncherBridge.nativeLowdownChanged(); } catch (Throwable t) { /* job process without the UI */ } }
        return ok;
    }

    /** -1 failed, 0 unchanged (304), 1 new file. Status "ok"/"HTTP 404"/… for the sheet. */
    static synchronized int fetch(Context c, String id) {
        SharedPreferences p = prefs(c);
        String sealed = p.getString("url." + id, null);
        if (sealed == null) return -1;
        HttpsURLConnection h = null;
        try {
            String url = open(sealed);
            h = (HttpsURLConnection) new URL(url).openConnection();
            h.setConnectTimeout(15_000);
            h.setReadTimeout(15_000);
            h.setUseCaches(false);
            h.setInstanceFollowRedirects(true);
            h.setRequestProperty("User-Agent", "Tang");
            h.setRequestProperty("Accept", "text/calendar, */*");
            File f = new File(dir(c), id + ".ics");
            if (f.exists()) {
                String et = p.getString("etag." + id, null), lm = p.getString("lm." + id, null);
                if (et != null) h.setRequestProperty("If-None-Match", et);
                if (lm != null) h.setRequestProperty("If-Modified-Since", lm);
            }
            int code = h.getResponseCode();
            long now = System.currentTimeMillis() / 1000;
            if (code == 304) {
                p.edit().putString("status." + id, "ok").putLong("at." + id, now).apply();
                LowdownLog.log(c, "cal-fetch-304");
                return 0;
            }
            if (code != 200) throw new Exception("HTTP " + code);
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            try (InputStream in = h.getInputStream()) {
                byte[] b = new byte[8192];
                int n;
                while ((n = in.read(b)) > 0) {
                    out.write(b, 0, n);
                    if (out.size() > MAX) throw new Exception("over 2 MB");
                }
            }
            String body = out.toString(StandardCharsets.UTF_8.name());
            if (!body.contains("BEGIN:VCALENDAR")) throw new Exception("not a calendar");
            File tmp = File.createTempFile("cal", ".tmp", dir(c));
            try (FileOutputStream o = new FileOutputStream(tmp)) { o.write(out.toByteArray()); }
            if (!tmp.renameTo(f)) { tmp.delete(); throw new Exception("rename"); }
            p.edit().putString("status." + id, "ok").putLong("at." + id, now)
                    .putString("etag." + id, h.getHeaderField("ETag"))
                    .putString("lm." + id, h.getHeaderField("Last-Modified")).apply();
            LowdownLog.log(c, "cal-fetch-ok");
            return 1;
        } catch (Exception e) {
            // Never log the URL: it is the secret.
            String why = e.getMessage() != null && e.getMessage().startsWith("HTTP") ? e.getMessage()
                    : e.getMessage() != null && (e.getMessage().startsWith("over") || e.getMessage().startsWith("not a")) ? e.getMessage()
                    : e.getClass().getSimpleName();
            p.edit().putString("status." + id, why).apply();
            Log.w(TAG, "calendar " + id + ": " + why);
            LowdownLog.log(c, "cal-fetch-fail");
            return -1;
        } finally {
            if (h != null) h.disconnect();
        }
    }

    /** Lines "id\tstatus\tfetched_at_s" for the sheet. */
    static String status(Context c) {
        StringBuilder b = new StringBuilder();
        SharedPreferences p = prefs(c);
        for (String id : ids(c)) b.append(id).append('\t').append(p.getString("status." + id, "")).append('\t').append(p.getLong("at." + id, 0)).append('\n');
        return b.toString();
    }

    @Override public boolean onStartJob(JobParameters p) {
        LowdownLog.log(this, "cal-job-start");
        new Thread(() -> jobFinished(p, !fetchAll(this, null)), "calendar").start();
        return true;
    }

    @Override public boolean onStopJob(JobParameters p) { return true; }
}
