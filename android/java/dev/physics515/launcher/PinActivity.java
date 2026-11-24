package dev.physics515.launcher;

import android.app.Activity;
import android.appwidget.AppWidgetManager;
import android.appwidget.AppWidgetProviderInfo;
import android.content.Intent;
import android.content.pm.LauncherApps;
import android.content.pm.ShortcutInfo;
import android.os.Bundle;
import android.os.Process;
import android.os.UserManager;
import android.util.Log;

/**
 * Receives "Add to Home screen" requests (LauncherApps.PinItemRequest:
 * CONFIRM_PIN_SHORTCUT / CONFIRM_PIN_APPWIDGET). No UI of its own: it parks
 * the request, wakes Tang's home, and Tang shows its own confirm sheet, then
 * calls pinAccept / pinDecline.
 */
public class PinActivity extends Activity {
    private static final String TAG = "TangPin";
    static LauncherApps.PinItemRequest pending;

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        try {
            LauncherApps la = getSystemService(LauncherApps.class);
            LauncherApps.PinItemRequest req = la.getPinItemRequest(getIntent());
            if (req != null && req.isValid()) {
                UserManager um = getSystemService(UserManager.class);
                if (req.getRequestType() == LauncherApps.PinItemRequest.REQUEST_TYPE_SHORTCUT) {
                    ShortcutInfo s = req.getShortcutInfo();
                    if (s != null) {
                        pending = req;
                        CharSequence label = s.getShortLabel() != null ? s.getShortLabel() : s.getLongLabel();
                        LauncherBridge.nativePinRequested(0, s.getPackage(), s.getId(),
                            label == null ? s.getId() : label.toString(), um.getSerialNumberForUser(s.getUserHandle()));
                    }
                } else if (req.getRequestType() == LauncherApps.PinItemRequest.REQUEST_TYPE_APPWIDGET) {
                    AppWidgetProviderInfo info = req.getAppWidgetProviderInfo(this);
                    if (info != null) {
                        pending = req;
                        String label;
                        try { label = info.loadLabel(getPackageManager()); } catch (Exception e) { label = info.provider.getShortClassName(); }
                        LauncherBridge.nativePinRequested(1, info.provider.getPackageName(), info.provider.flattenToString(),
                            label, um.getSerialNumberForUser(info.getProfile()));
                    }
                }
            }
        } catch (Exception e) {
            Log.w(TAG, "pin request", e);
        }
        // Back to home, where the confirm sheet is drawn.
        startActivity(new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME)
            .setPackage(getPackageName()).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        finish();
    }

    /** Accept the parked shortcut request; true when the system pinned it. */
    static boolean acceptShortcut() {
        LauncherApps.PinItemRequest r = pending;
        pending = null;
        try { return r != null && r.isValid() && r.accept(); } catch (Exception e) { Log.w(TAG, "accept", e); return false; }
    }

    /** Accept the parked widget request with an already bound widget id. */
    static boolean acceptWidget(int appWidgetId) {
        LauncherApps.PinItemRequest r = pending;
        pending = null;
        Bundle extras = new Bundle();
        extras.putInt(AppWidgetManager.EXTRA_APPWIDGET_ID, appWidgetId);
        try { return r != null && r.isValid() && r.accept(extras); } catch (Exception e) { Log.w(TAG, "accept widget", e); return false; }
    }

    static void decline() { pending = null; }
}
