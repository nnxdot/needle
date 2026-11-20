package fyi.nnx.needle.amtest

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat

/**
 * Debug builds only. A media foreground service while the Apple Music test plays, so Android
 * neither freezes nor stops the app with the screen off: the stand-in for Needle's own
 * playback service. The player itself lives in [AmTest].
 */
class AmTestService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val manager = getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(NotificationChannel(CHANNEL, "Apple Music test", NotificationManager.IMPORTANCE_LOW))
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, AmTestActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val notification = NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(fyi.nnx.needle.R.drawable.ic_tile)
            .setContentTitle("Needle AM test")
            .setContentText("Apple Music test player. Stop it in the test screen.")
            .setContentIntent(open)
            .setOngoing(true)
            .setSilent(true)
            .build()
        val type = if (android.os.Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK else 0
        ServiceCompat.startForeground(this, ID, notification, type)
        return START_NOT_STICKY
    }

    private companion object {
        const val CHANNEL = "needle-am-test"
        const val ID = 7311
    }
}
