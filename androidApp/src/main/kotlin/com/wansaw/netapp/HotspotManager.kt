package com.wansaw.netapp

import android.annotation.SuppressLint
import android.content.Context
import android.net.wifi.SoftApConfiguration
import android.net.wifi.WifiManager
import android.net.wifi.WifiSsid
import android.os.Build
import java.net.Inet4Address
import java.net.NetworkInterface
import kotlin.coroutines.resume
import kotlinx.coroutines.suspendCancellableCoroutine

/** Result of bringing the hotspot up: the network the phone really created. */
data class HotspotInfo(val ssid: String, val password: String, val ip: String)

/**
 * Local-only hotspot (no internet of its own): NetSpot supplies the internet through its engine.
 *
 * Android 16 minor 1 (API 36.1) lets the app choose name, password (or none) and band. Older versions
 * give a generated name and password, which are shown to the user.
 */
class HotspotManager(private val context: Context) {
    private val wifi = context.applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
    private var reservation: WifiManager.LocalOnlyHotspotReservation? = null

    /** Android 16 QPR1: `SoftApConfiguration.Builder.setWifiSsid` exists from API 36.1. */
    val canConfigure: Boolean
        get() = Build.VERSION.SDK_INT >= 36 && Build.VERSION.SDK_INT_FULL >= Build.VERSION_CODES_FULL.BAKLAVA_1

    @SuppressLint("MissingPermission")
    suspend fun start(o: HostOptions): Result<HotspotInfo> = suspendCancellableCoroutine { cont ->
        stop()
        val callback = object : WifiManager.LocalOnlyHotspotCallback() {
            override fun onStarted(r: WifiManager.LocalOnlyHotspotReservation) {
                reservation = r
                val (ssid, pass) = readNetwork(r, o.ssid)
                if (cont.isActive) cont.resume(Result.success(HotspotInfo(ssid, pass, hotspotIp())))
            }

            override fun onStopped() { reservation = null }

            override fun onFailed(reason: Int) {
                val text = when (reason) {
                    ERROR_NO_CHANNEL -> "No Wi-Fi channel is available. Turn off the phone's own hotspot and try again."
                    ERROR_TETHERING_DISALLOWED -> "Hotspots are blocked on this phone or by your carrier."
                    ERROR_INCOMPATIBLE_MODE -> "Wi-Fi is busy in another mode. Turn off Wi-Fi Direct or the system hotspot and try again."
                    else -> "Android could not start the hotspot (code $reason)."
                }
                if (cont.isActive) cont.resume(Result.failure(IllegalStateException(text)))
            }
        }
        try {
            if (canConfigure) {
                val b = SoftApConfiguration.Builder().setWifiSsid(WifiSsid.fromBytes(o.ssid.toByteArray(Charsets.UTF_8)))
                if (o.password.isEmpty()) b.setPassphrase(null, SoftApConfiguration.SECURITY_TYPE_OPEN)
                else b.setPassphrase(o.password, SoftApConfiguration.SECURITY_TYPE_WPA2_PSK)
                val band = when (o.band) {
                    1 -> SoftApConfiguration.BAND_2GHZ
                    2 -> SoftApConfiguration.BAND_5GHZ
                    else -> null
                }
                if (band != null) b.setChannels(android.util.SparseIntArray().apply { put(band, 0) })
                wifi.startLocalOnlyHotspotWithConfiguration(b.build(), context.mainExecutor, callback)
            } else {
                wifi.startLocalOnlyHotspot(callback, null)
            }
        } catch (e: SecurityException) {
            cont.resume(Result.failure(IllegalStateException("Allow nearby devices and location access, then try again.")))
        } catch (e: Exception) {
            cont.resume(Result.failure(IllegalStateException(e.message ?: "Could not start the hotspot.")))
        }
        cont.invokeOnCancellation { stop() }
    }

    /** Name and password of the hotspot Android created. The API differs by version. */
    @Suppress("DEPRECATION")
    private fun readNetwork(r: WifiManager.LocalOnlyHotspotReservation, fallbackSsid: String): Pair<String, String> {
        if (Build.VERSION.SDK_INT >= 30) {
            val cfg = r.softApConfiguration
            val ssid = if (Build.VERSION.SDK_INT >= 33) cfg.wifiSsid?.toString() else cfg.ssid
            return (ssid?.trim('"') ?: fallbackSsid) to cfg.passphrase.orEmpty()
        }
        val w = r.wifiConfiguration
        return (w?.SSID?.trim('"') ?: fallbackSsid) to (w?.preSharedKey?.trim('"').orEmpty())
    }

    fun stop() {
        runCatching { reservation?.close() }
        reservation = null
    }

    /** IPv4 address of the hotspot interface (the address clients use as their gateway). */
    fun hotspotIp(): String {
        val list = runCatching { NetworkInterface.getNetworkInterfaces().toList() }.getOrDefault(emptyList())
        // Local-only hotspots use `wlan1` or `softap0`; tethering uses `ap0`. Wi-Fi client is `wlan0`.
        val candidates = list.filter { it.isUp && !it.isLoopback && (it.name.startsWith("ap") || it.name.startsWith("softap") || it.name == "wlan1" || it.name.startsWith("swlan")) }
        for (ni in candidates) {
            ni.inetAddresses.toList().filterIsInstance<Inet4Address>().firstOrNull()?.let { return it.hostAddress.orEmpty() }
        }
        // Some phones run the hotspot on wlan0. The hotspot gateway is the phone itself, almost always x.x.x.1.
        for (ni in list.filter { it.isUp && it.name.startsWith("wlan") }) {
            ni.inetAddresses.toList().filterIsInstance<Inet4Address>().map { it.hostAddress.orEmpty() }.firstOrNull { it.endsWith(".1") }?.let { return it }
        }
        return ""
    }
}
