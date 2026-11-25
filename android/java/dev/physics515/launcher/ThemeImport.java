package dev.physics515.launcher;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.provider.DocumentsContract;
import android.util.Log;

import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;

/**
 * Phase 5: "Import…" in the theme picker. The user picks an Omarchy theme
 * folder through SAF; its colors.toml, tang.toml and backgrounds/ are copied
 * into cache/theme-import/<name>/ (read once, no persistent grant). Rust picks
 * the folder up on the following resume, validates and WCAG-adjusts it, and
 * moves it into the themes dir.
 */
final class ThemeImport {
    private static final String TAG = "tang";
    static final int REQ = 0x5301;
    private static Context ctx;

    static void attach(Context c) { ctx = c.getApplicationContext(); }

    static boolean pick() {
        Activity a = LauncherActivity.live();
        if (a == null) return false;
        Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE);
        i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        a.runOnUiThread(() -> {
            try { a.startActivityForResult(i, REQ); } catch (Exception e) { Log.w(TAG, "theme import: " + e); }
        });
        return true;
    }

    static boolean onActivityResult(int req, int res, Intent data) {
        if (req != REQ) return false;
        if (res == Activity.RESULT_OK && data != null && data.getData() != null) {
            Uri tree = data.getData();
            new Thread(() -> copy(tree), "theme-import").start();
        }
        return true;
    }

    private static void copy(Uri tree) {
        try {
            String rootId = DocumentsContract.getTreeDocumentId(tree);
            String name = rootId.substring(rootId.lastIndexOf('/') + 1).replaceAll("[^A-Za-z0-9._-]", "-");
            if (name.contains(":")) name = name.substring(name.indexOf(':') + 1);
            if (name.isEmpty()) name = "imported";
            File out = new File(new File(ctx.getCacheDir(), "theme-import"), name);
            deleteTree(out);
            out.mkdirs();
            int n = copyDir(tree, rootId, out, 0);
            new File(out, ".ready").createNewFile();
            Log.i(TAG, "theme import: copied " + n + " files to " + out);
            // Rust finishes the import on ThemeChanged (and on the next resume).
            LauncherBridge.themeImportReady();
        } catch (Exception e) {
            Log.w(TAG, "theme import copy: " + e);
        }
    }

    /** colors.toml, tang.toml at the top; images (+ sidecar .toml) under backgrounds/. */
    private static int copyDir(Uri tree, String docId, File out, int depth) throws Exception {
        int n = 0;
        Uri kids = DocumentsContract.buildChildDocumentsUriUsingTree(tree, docId);
        try (Cursor c = ctx.getContentResolver().query(kids, new String[] {
                DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                DocumentsContract.Document.COLUMN_MIME_TYPE }, null, null, null)) {
            while (c != null && c.moveToNext()) {
                String id = c.getString(0), nm = c.getString(1), mime = c.getString(2);
                if (nm == null || nm.startsWith(".") || nm.contains("/")) continue;
                if (DocumentsContract.Document.MIME_TYPE_DIR.equals(mime)) {
                    if (depth == 0 && nm.equals("backgrounds")) {
                        File d = new File(out, nm);
                        d.mkdirs();
                        n += copyDir(tree, id, d, 1);
                    }
                    continue;
                }
                String low = nm.toLowerCase();
                boolean want = depth == 0 ? (low.equals("colors.toml") || low.equals("tang.toml"))
                        : low.matches(".*\\.(svg|png|jpe?g|webp|avif|toml)$");
                if (!want) continue;
                Uri doc = DocumentsContract.buildDocumentUriUsingTree(tree, id);
                try (InputStream in = ctx.getContentResolver().openInputStream(doc);
                     OutputStream o = new FileOutputStream(new File(out, nm))) {
                    if (in == null) continue;
                    byte[] buf = new byte[65536];
                    int r;
                    while ((r = in.read(buf)) > 0) o.write(buf, 0, r);
                    n++;
                }
            }
        }
        return n;
    }

    private static void deleteTree(File f) {
        File[] kids = f.listFiles();
        if (kids != null) for (File k : kids) deleteTree(k);
        f.delete();
    }
}
