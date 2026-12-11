package com.wansaw.netapp

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Build
import android.os.PowerManager
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

/**
 * Keeps the phone's own internet alive while sharing, and notices when it stops.
 *
 * Why this exists: with the screen off and no one touching the phone, Android lets its mobile data and Wi-Fi radio go
 * idle. Laptops then stay connected to the hotspot but nothing gets through until the phone is toggled (flight mode).
 * The foreground service and its locks help, but some phones still park the radio. A small, regular connection of the
 * phone's own keeps it awake, and when even that fails the watchdog says so instead of staying silent.
 */
class Watchdog(private val context: Context, private val onProblem: (String) -> Unit) {
    private val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
    private val pm = context.getSystemService(Context.POWER_SERVICE) as PowerManager

    /** Result of the last check: true = the phone's internet works, false = it does not, null = not checked yet. */
    @Volatile var internetOk: Boolean? = null
        private set
    @Volatile var lastLatencyMs: Long = -1
        private set

    /** True when Android has a validated internet network (mobile data or Wi-Fi) other than the hotspot itself. */
    fun systemSaysOnline(): Boolean {
        val n = cm.activeNetwork ?: return false
        val c = cm.getNetworkCapabilities(n) ?: return false
        return c.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) && c.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)
    }

    /** Runs until the calling coroutine is cancelled. Checks every [everyMs] and keeps the radio awake. */
    suspend fun run(everyMs: Long = 30_000) {
        var failures = 0
        while (true) {
            val ms = withContext(Dispatchers.IO) { NetspotCore.probeInternet(5_000) }
            lastLatencyMs = ms
            if (ms >= 0) {
                if (internetOk == false) onProblem("")
                internetOk = true
                failures = 0
            } else {
                failures++
                internetOk = false
                // Two misses in a row before saying anything: one lost packet is normal on mobile data.
                if (failures >= 2) onProblem(reason())
                // Ask Android to re-check the network right now. If the phone's connection is stuck, this makes the system
                // test it again and, if it is really gone, switch to the other network (for example mobile data).
                runCatching { cm.activeNetwork?.let { cm.reportNetworkConnectivity(it, false) } }
            }
            // Check more often while something is wrong, so recovery is noticed quickly.
            delay(if (internetOk == true) everyMs else 10_000)
        }
    }

    private fun reason(): String {
        val dozing = Build.VERSION.SDK_INT >= 23 && pm.isDeviceIdleMode
        val exempt = pm.isIgnoringBatteryOptimizations(context.packageName)
        return when {
            !systemSaysOnline() -> "The phone has no working internet. Check mobile data or the Wi-Fi it uses."
            dozing && !exempt -> "Android is saving battery and paused the phone's network. Allow NetSpot to run in the background."
            else -> "The phone's internet is not answering. If it stays like this, turn flight mode on and off."
        }
    }
}
