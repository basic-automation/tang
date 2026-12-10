package dev.physics515.tang;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.widget.Toast;

/**
 * "Open with Tang" / "Share to Tang" for .ics files: copy into the import
 * inbox, then go home, where the Calendars sheet opens on the new calendar.
 * No UI of its own: a translucent theme, since NoDisplay must finish() before onResume and the copy runs on a thread (2 MB cap).
 */
public final class CalendarImportActivity extends Activity {
    @SuppressWarnings("deprecation") // the typed overload is API 33; minSdk is 31
    private static Uri getStream(Intent in) {
        Object o = in.getParcelableExtra(Intent.EXTRA_STREAM);
        return o instanceof Uri ? (Uri) o : null;
    }

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        Intent in = getIntent();
        Uri u = null;
        if (in != null && Intent.ACTION_VIEW.equals(in.getAction())) u = in.getData();
        else if (in != null && Intent.ACTION_SEND.equals(in.getAction())) u = getStream(in);
        final Uri uri = u;
        if (uri == null) { finish(); return; }
        new Thread(() -> {
            boolean ok = CalendarImport.copy(getApplicationContext(), uri);
            runOnUiThread(() -> {
                if (!ok) Toast.makeText(this, "Couldn't read that calendar file", Toast.LENGTH_SHORT).show();
                else startActivity(new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME).setPackage(getPackageName()).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
                finish();
            });
        }, "calendar-import").start();
    }
}
