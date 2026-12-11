package dev.physics515.tang;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.provider.OpenableColumns;
import android.util.Log;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;

/**
 * Import a .ics file (docs/design/calendars.md). "Import a file" in the
 * Calendars sheet opens the system picker; "Open with Tang" / "Share to Tang"
 * from Files, mail or a browser lands in {@link CalendarImportActivity}. Both
 * copy the file once into files/calendars/inbox.ics (+ inbox.name, its display
 * name) and nudge Rust, which adopts it as a calendar on the next theme/resume
 * pass. Read once, no persistent URI grant, nothing leaves the phone.
 */
final class CalendarImport {
    private static final String TAG = "tang";
    static final int REQ = 0x5302;
    private static final int MAX = 2 << 20;

    static boolean pick() {
        Activity a = LauncherActivity.live();
        if (a == null) return false;
        Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        i.addCategory(Intent.CATEGORY_OPENABLE);
        i.setType("*/*");
        // Many file managers label .ics as octet-stream; the content is checked anyway.
        i.putExtra(Intent.EXTRA_MIME_TYPES, new String[] { "text/calendar", "application/ics", "text/x-vcalendar", "application/octet-stream", "text/plain" });
        a.runOnUiThread(() -> {
            try { a.startActivityForResult(i, REQ); } catch (Exception e) { Log.w(TAG, "calendar import: " + e); }
        });
        return true;
    }

    static boolean onActivityResult(Context c, int req, int res, Intent data) {
        if (req != REQ) return false;
        if (res == Activity.RESULT_OK && data != null && data.getData() != null) {
            Uri u = data.getData();
            new Thread(() -> copy(c.getApplicationContext(), u), "calendar-import").start();
        }
        return true;
    }

    /** Copy `u` into the inbox. False when it is too big or unreadable. */
    static boolean copy(Context c, Uri u) {
        try {
            String name = "";
            try (Cursor q = c.getContentResolver().query(u, new String[] { OpenableColumns.DISPLAY_NAME }, null, null, null)) {
                if (q != null && q.moveToFirst() && q.getString(0) != null) name = q.getString(0);
            } catch (Exception ignored) { /* some providers have no columns */ }
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            try (InputStream in = c.getContentResolver().openInputStream(u)) {
                if (in == null) throw new Exception("no stream");
                byte[] b = new byte[65536];
                int n;
                while ((n = in.read(b)) > 0) {
                    out.write(b, 0, n);
                    if (out.size() > MAX) throw new Exception("over 2 MB");
                }
            }
            File dir = CalendarJob.dir(c);
            File tmp = File.createTempFile("inbox", ".tmp", dir);
            try (FileOutputStream o = new FileOutputStream(tmp)) { o.write(out.toByteArray()); }
            try (FileOutputStream o = new FileOutputStream(new File(dir, "inbox.name"))) { o.write(name.getBytes(StandardCharsets.UTF_8)); }
            if (!tmp.renameTo(new File(dir, "inbox.ics"))) { tmp.delete(); throw new Exception("rename"); }
            LowdownLog.log(c, "cal-import-copied");
            try { LauncherBridge.themeImportReady(); } catch (Throwable t) { /* UI not up yet: next resume adopts it */ }
            return true;
        } catch (Exception e) {
            Log.w(TAG, "calendar import copy: " + e.getClass().getSimpleName() + " " + e.getMessage());
            LowdownLog.log(c, "cal-import-fail");
            return false;
        }
    }
}
