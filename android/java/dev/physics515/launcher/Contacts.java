package dev.physics515.launcher;

import android.Manifest;
import android.app.Activity;
import android.content.ContentResolver;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.net.Uri;
import android.provider.ContactsContract;
import android.util.Log;

/**
 * Contacts in search (Phase 8). Read-only: names and lookup keys, only while
 * READ_CONTACTS is granted and the user turned "Contacts in search" on.
 * Nothing leaves the phone; the list lives in memory.
 */
final class Contacts {
    private static final String TAG = "TangContacts";
    private static Context ctx;

    static void attach(Context c) { ctx = c.getApplicationContext(); }

    static boolean granted() {
        return ctx != null && ctx.checkSelfPermission(Manifest.permission.READ_CONTACTS) == PackageManager.PERMISSION_GRANTED;
    }

    /** "id \t lookup \t name" lines; "" without access. */
    static String list() {
        if (!granted()) return "";
        StringBuilder out = new StringBuilder();
        ContentResolver cr = ctx.getContentResolver();
        String[] cols = { ContactsContract.Contacts._ID, ContactsContract.Contacts.LOOKUP_KEY, ContactsContract.Contacts.DISPLAY_NAME_PRIMARY };
        try (Cursor c = cr.query(ContactsContract.Contacts.CONTENT_URI, cols, null, null, null)) {
            if (c == null) return "";
            while (c.moveToNext()) {
                String name = c.getString(2);
                if (name == null || name.isEmpty()) continue;
                out.append(c.getLong(0)).append('\t').append(c.getString(1)).append('\t')
                   .append(name.replace('\t', ' ').replace('\n', ' ')).append('\n');
            }
        } catch (Exception e) {
            Log.w(TAG, "list: " + e);
        }
        return out.toString();
    }

    /** Open the contact card in the Contacts app. */
    static boolean open(long id, String lookup) {
        Activity a = LauncherActivity.live();
        if (a == null) return false;
        Uri u = ContactsContract.Contacts.getLookupUri(id, lookup);
        Intent i = new Intent(Intent.ACTION_VIEW, u).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        try { a.startActivity(i); return true; } catch (Exception e) { Log.w(TAG, "open: " + e); return false; }
    }
}
