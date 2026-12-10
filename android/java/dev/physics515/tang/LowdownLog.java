package dev.physics515.tang;

import android.content.Context;
import android.os.PowerManager;

import java.io.File;
import java.io.FileWriter;

/**
 * Phase 6 exit-test log: one CSV line per lowdown / weather event,
 * "unix_ms,screen_on,event". Phase 9 adds ranking lines whose event is
 * "rank:kind:score:rank:compose_us:outcome" (outcome shown / tapped / muted). Lets a normal day of use show whether Tang ever
 * does lowdown or weather work with the screen off (scripts/lowdown-battery.sh
 * pulls it with dumpsys batterystats). Capped at 256 KB (oldest half dropped).
 */
final class LowdownLog {
    private static final long CAP = 256 * 1024;

    private LowdownLog() {}

    static synchronized void log(Context c, String event) {
        if (c == null) return;
        try {
            PowerManager pm = c.getSystemService(PowerManager.class);
            boolean on = pm != null && pm.isInteractive();
            File f = new File(c.getFilesDir(), "lowdown-log.csv");
            if (f.length() > CAP) trim(f);
            try (FileWriter w = new FileWriter(f, true)) {
                w.write(System.currentTimeMillis() + "," + (on ? 1 : 0) + "," + event.replace(',', ';') + "\n");
            }
        } catch (Exception ignored) {
            // Logging must never break the lowdown.
        }
    }

    private static void trim(File f) throws Exception {
        byte[] all = java.nio.file.Files.readAllBytes(f.toPath());
        int from = all.length / 2;
        while (from < all.length && all[from] != '\n') from++;
        java.nio.file.Files.write(f.toPath(), java.util.Arrays.copyOfRange(all, Math.min(from + 1, all.length), all.length));
    }
}
