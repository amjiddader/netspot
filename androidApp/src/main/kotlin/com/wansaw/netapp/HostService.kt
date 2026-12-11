package com.wansaw.netapp

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

/** Keeps the process alive and shows the "NetSpot is sharing internet" notification while the hotspot runs. */
class HostService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private var wake: PowerManager.WakeLock? = null
    private var wifiLock: WifiManager.WifiLock? = null
    private var job: kotlinx.coroutines.Job? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            val host = (application as NetspotApp).host
            scope.launch { host.stop() }
            return START_NOT_STICKY
        }
        val nm = getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel(CHANNEL, "Sharing", NotificationManager.IMPORTANCE_LOW))
        if (Build.VERSION.SDK_INT >= 29) startForeground(ID, build(), ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE) else startForeground(ID, build())

        wake = (getSystemService(POWER_SERVICE) as PowerManager).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "netspot:host").apply { setReferenceCounted(false); acquire() }
        // HIGH_PERF keeps the radio awake with the screen off. (Android 10+ renames it to LOW_LATENCY, which only works
        // while the screen is on, so ask for both: Android uses the right one at the right time.)
        val wm = applicationContext.getSystemService(WIFI_SERVICE) as WifiManager
        wifiLock = wm.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "netspot:host").apply { setReferenceCounted(false); acquire() }

        job?.cancel()
        job = scope.launch {
            while (isActive) {
                nm.notify(ID, build())
                delay(1000)
            }
        }
        return START_NOT_STICKY
    }

    private fun build(): Notification {
        val app = application as NetspotApp
        val text = app.host.notificationText()
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val stop = PendingIntent.getService(this, 1, Intent(this, HostService::class.java).setAction(ACTION_STOP), PendingIntent.FLAG_IMMUTABLE)
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_stat_netspot)
            // Line 1 is the title and line 2 the text, so both show without expanding the notification.
            .setContentTitle(text.substringBefore('\n'))
            .setContentText(text.substringAfter('\n', ""))
            .setSubText("NetSpot is sharing internet")
            .setStyle(Notification.BigTextStyle().setBigContentTitle("NetSpot is sharing internet").bigText(text))
            .setContentIntent(open)
            .setOngoing(true)
            .addAction(Notification.Action.Builder(null, "Stop", stop).build())
            .build()
    }

    override fun onDestroy() {
        scope.cancel()
        runCatching { wake?.release() }
        runCatching { wifiLock?.release() }
        super.onDestroy()
    }

    companion object {
        const val ACTION_STOP = "com.wansaw.netapp.STOP"
        private const val CHANNEL = "sharing"
        private const val ID = 4146
    }
}
