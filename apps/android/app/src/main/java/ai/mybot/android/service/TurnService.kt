package ai.mybot.android.service

import ai.mybot.android.MybotApp
import android.app.Service
import android.content.Context
import android.content.Intent
import android.net.wifi.WifiManager
import android.os.IBinder
import android.os.PowerManager
import androidx.core.content.ContextCompat

/** Keeps the process alive (and the socket open) while a turn streams. */
class TurnService : Service() {
    private var wakeLock: PowerManager.WakeLock? = null
    private var wifiLock: WifiManager.WifiLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        TurnNotifications.ensureChannels(this)
        startForeground(TurnNotifications.TURN_ID, TurnNotifications.ongoing(this, "mybot is working…"))
        acquireLocks()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            (application as MybotApp).container.turns.stop()
            stopSelf()
        }
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        releaseLocks()
        super.onDestroy()
    }

    private fun acquireLocks() {
        val power = getSystemService(POWER_SERVICE) as PowerManager
        wakeLock = power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "mybot:turn").apply {
            setReferenceCounted(false)
            acquire(15 * 60 * 1000L)
        }
        val wifi = applicationContext.getSystemService(WIFI_SERVICE) as WifiManager
        wifiLock = wifi.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "mybot:turn").apply {
            setReferenceCounted(false)
            acquire()
        }
    }

    private fun releaseLocks() {
        runCatching { wakeLock?.release() }
        runCatching { wifiLock?.release() }
        wakeLock = null
        wifiLock = null
    }

    companion object {
        const val ACTION_STOP = "ai.mybot.android.action.STOP_TURN"

        fun start(context: Context) {
            ContextCompat.startForegroundService(
                context,
                Intent(context, TurnService::class.java),
            )
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, TurnService::class.java))
        }
    }
}
