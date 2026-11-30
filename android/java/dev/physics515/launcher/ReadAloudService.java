package dev.physics515.launcher;

import android.app.Service;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.IBinder;

/**
 * Read this thang: the mediaPlayback foreground service that keeps the phone voice reading
 * with the screen off. All logic lives in {@link ReadAloud}; this only holds the notification
 * and forwards its buttons.
 */
public final class ReadAloudService extends Service {
    static volatile boolean running;

    @Override public void onCreate() {
        super.onCreate();
        ReadAloud.attach(this);
        startForeground(ReadAloud.NOTIF_ID, ReadAloud.notification(this), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
        running = true;
        // Stopped before we came up (fast Play → Stop / Done / Error): leave now, notification too.
        if (!ReadAloud.wanted) stopSelf();
    }

    @Override public int onStartCommand(Intent i, int flags, int startId) {
        if (i != null && i.getAction() != null) ReadAloud.onServiceAction(i.getAction());
        return START_NOT_STICKY;
    }

    @Override public void onDestroy() {
        running = false;
        stopForeground(STOP_FOREGROUND_REMOVE);
        super.onDestroy();
    }

    @Override public IBinder onBind(Intent i) { return null; }
}
