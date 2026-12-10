package com.wansaw.netapp

import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.net.wifi.SoftApConfiguration
import android.net.wifi.WifiManager
import android.net.wifi.WifiSsid
import android.net.wifi.p2p.WifiP2pConfig
import android.net.wifi.p2p.WifiP2pGroup
import android.net.wifi.p2p.WifiP2pManager
import android.os.Build
import java.net.Inet4Address
import java.net.NetworkInterface
import kotlin.coroutines.resume
import kotlinx.coroutines.delay
import kotlinx.coroutines.suspendCancellableCoroutine

/** The network the phone really created. [notice] is a hint for the user, not an error. */
data class HotspotInfo(val ssid: String, val password: String, val ip: String, val notice: String = "")

interface Hotspot {
    suspend fun start(o: HostOptions): Result<HotspotInfo>
    fun stop()
}

/** [kind] is "busy" when the system hotspot or Wi-Fi Direct is using Wi-Fi, otherwise empty. */
class HotspotFailure(message: String, val kind: String = "") : IllegalStateException(message)

private const val BUSY_TEXT = "Wi-Fi is busy: the phone's mobile hotspot or Wi-Fi Direct is using it. Turn the mobile hotspot off and make sure Wi-Fi is on, then start again."

private fun fail(text: String, kind: String = ""): Result<HotspotInfo> = Result.failure(HotspotFailure(text, kind))

/** IPv4 address of the interface that serves the hotspot clients (their gateway). */
fun findHotspotIp(preferredInterface: String? = null): String {
    val list = runCatching { NetworkInterface.getNetworkInterfaces().toList() }.getOrDefault(emptyList())
    fun ipOf(ni: NetworkInterface) = ni.inetAddresses.toList().filterIsInstance<Inet4Address>().firstOrNull()?.hostAddress.orEmpty()
    if (preferredInterface != null) list.firstOrNull { it.name == preferredInterface }?.let { ipOf(it) }?.takeIf { it.isNotEmpty() }?.let { return it }
    // Hotspots use `ap0`, `softap0`, `wlan1`, `swlan0`; Wi-Fi Direct groups use `p2p-wlan0-0`. Wi-Fi client is `wlan0`.
    val names = { n: String -> n.startsWith("ap") || n.startsWith("softap") || n == "wlan1" || n.startsWith("swlan") || n.startsWith("p2p") }
    for (ni in list.filter { it.isUp && !it.isLoopback && names(it.name) }) ipOf(ni).takeIf { it.isNotEmpty() }?.let { return it }
    // Some phones run the hotspot on wlan0. The hotspot gateway is the phone itself, almost always x.x.x.1.
    for (ni in list.filter { it.isUp && it.name.startsWith("wlan") }) {
        ni.inetAddresses.toList().filterIsInstance<Inet4Address>().map { it.hostAddress.orEmpty() }.firstOrNull { it.endsWith(".1") }?.let { return it }
    }
    return ""
}

/**
 * Local-only hotspot (no internet of its own): NetSpot supplies the internet through its engine.
 *
 * [custom] = true asks Android for our own name, password (or none) and band. That API exists from Android 16 QPR1
 * (API 36.1). [custom] = false uses the old call: Android picks a generated name and password.
 */
class LocalHotspot(private val context: Context, private val custom: Boolean) : Hotspot {
    private val wifi = context.applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
    private var reservation: WifiManager.LocalOnlyHotspotReservation? = null

    @SuppressLint("MissingPermission")
    override suspend fun start(o: HostOptions): Result<HotspotInfo> = suspendCancellableCoroutine { cont ->
        stop()
        val callback = object : WifiManager.LocalOnlyHotspotCallback() {
            override fun onStarted(r: WifiManager.LocalOnlyHotspotReservation) {
                reservation = r
                val (ssid, pass) = readNetwork(r, o.ssid)
                // Some phone makers ignore the requested name. Say so instead of showing a wrong name.
                val notice = if (custom && (ssid != o.ssid || (o.password.isNotEmpty() && pass != o.password)))
                    "This phone ignored the name or password you chose and used \"$ssid\". Try the Wi-Fi Direct type." else ""
                if (cont.isActive) cont.resume(Result.success(HotspotInfo(ssid, pass, findHotspotIp(), notice)))
            }

            override fun onStopped() { reservation = null }

            override fun onFailed(reason: Int) {
                val result = when (reason) {
                    ERROR_NO_CHANNEL, ERROR_INCOMPATIBLE_MODE -> fail(BUSY_TEXT, "busy")
                    ERROR_TETHERING_DISALLOWED -> fail("Hotspots are blocked on this phone or by your carrier.")
                    else -> fail("Android could not start the hotspot (code $reason).")
                }
                if (cont.isActive) cont.resume(result)
            }
        }
        try {
            if (custom) {
                if (!canConfigure()) { cont.resume(fail("This phone cannot set a custom hotspot name. Choose another type.")); return@suspendCancellableCoroutine }
                val b = SoftApConfiguration.Builder().setWifiSsid(WifiSsid.fromBytes(o.ssid.toByteArray(Charsets.UTF_8)))
                if (o.password.isEmpty()) b.setPassphrase(null, SoftApConfiguration.SECURITY_TYPE_OPEN)
                else b.setPassphrase(o.password, SoftApConfiguration.SECURITY_TYPE_WPA2_PSK)
                val band = when (o.band) { 1 -> SoftApConfiguration.BAND_2GHZ; 2 -> SoftApConfiguration.BAND_5GHZ; else -> null }
                if (band != null) b.setChannels(android.util.SparseIntArray().apply { put(band, 0) })
                wifi.startLocalOnlyHotspotWithConfiguration(b.build(), context.mainExecutor, callback)
            } else {
                wifi.startLocalOnlyHotspot(callback, null)
            }
        } catch (e: SecurityException) {
            cont.resume(fail("Allow nearby devices and location access, then try again."))
        } catch (e: Throwable) {
            cont.resume(fail(e.message ?: "Could not start the hotspot."))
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

    override fun stop() {
        runCatching { reservation?.close() }
        reservation = null
    }

    companion object {
        /** `setWifiSsid` and `setPassphrase` exist from API 36.1. */
        fun canConfigure(): Boolean = Build.VERSION.SDK_INT >= 36 && Build.VERSION.SDK_INT_FULL >= Build.VERSION_CODES_FULL.BAKLAVA_1
    }
}

/**
 * Wi-Fi Direct group in legacy mode: ordinary Wi-Fi devices join it like a normal access point.
 * Android requires the name to start with `DIRECT-xy` and a password of 8 to 63 characters (an open group is not possible).
 */
class DirectHotspot(context: Context) : Hotspot {
    private val app = context.applicationContext
    private val manager = app.getSystemService(Context.WIFI_P2P_SERVICE) as? WifiP2pManager
    private var channel: WifiP2pManager.Channel? = null

    val supported: Boolean
        get() = Build.VERSION.SDK_INT >= 29 && manager != null && app.packageManager.hasSystemFeature(PackageManager.FEATURE_WIFI_DIRECT)

    /** Returns null when Android accepted the request, otherwise the failure reason code. */
    private suspend fun action(block: (WifiP2pManager.ActionListener) -> Unit): Int? = suspendCancellableCoroutine { cont ->
        try {
            block(object : WifiP2pManager.ActionListener {
                override fun onSuccess() { if (cont.isActive) cont.resume(null) }
                override fun onFailure(reason: Int) { if (cont.isActive) cont.resume(reason) }
            })
        } catch (e: Throwable) {
            if (cont.isActive) cont.resume(-1)
        }
    }

    @SuppressLint("MissingPermission")
    private suspend fun groupInfo(m: WifiP2pManager, ch: WifiP2pManager.Channel): WifiP2pGroup? = suspendCancellableCoroutine { cont ->
        try {
            m.requestGroupInfo(ch) { g -> if (cont.isActive) cont.resume(g) }
        } catch (e: Throwable) {
            if (cont.isActive) cont.resume(null)
        }
    }

    @SuppressLint("MissingPermission")
    override suspend fun start(o: HostOptions): Result<HotspotInfo> {
        val m = manager ?: return fail("This phone has no Wi-Fi Direct.")
        stop()
        val ch = m.initialize(app, app.mainLooper, null) ?: return fail("Wi-Fi Direct is not available right now.")
        channel = ch
        try {
            val name = PREFIX + o.ssid
            val cfg = try {
                WifiP2pConfig.Builder()
                    .setNetworkName(name)
                    .setPassphrase(o.password)
                    .setGroupOperatingBand(when (o.band) { 1 -> WifiP2pConfig.GROUP_OWNER_BAND_2GHZ; 2 -> WifiP2pConfig.GROUP_OWNER_BAND_5GHZ; else -> WifiP2pConfig.GROUP_OWNER_BAND_AUTO })
                    .build()
            } catch (e: Exception) {
                return fail("Wi-Fi Direct rejected the name or password: ${e.message}")
            }
            // A group left over from an earlier run would make createGroup fail with "busy".
            if (groupInfo(m, ch) != null) { action { m.removeGroup(ch, it) }; delay(700) }
            val reason = action { m.createGroup(ch, cfg, it) }
            if (reason != null) { release(); return fail(reasonText(reason), if (reason == WifiP2pManager.BUSY) "busy" else "") }
            // The group forms asynchronously. Wait until Android reports it with the real name.
            var group: WifiP2pGroup? = null
            for (i in 0 until 20) {
                group = groupInfo(m, ch)
                if (group != null && group.isGroupOwner && !group.networkName.isNullOrEmpty()) break
                group = null
                delay(600)
            }
            val g = group ?: run { release(); return fail("The Wi-Fi Direct group did not start. Check that Wi-Fi is on, then try again.") }
            val ssid = g.networkName
            val pass = g.passphrase ?: o.password
            val notice = if (ssid != name || pass != o.password) "Android changed the name or password to what is shown below." else ""
            return Result.success(HotspotInfo(ssid, pass, findHotspotIp(g.`interface`).ifEmpty { "192.168.49.1" }, notice))
        } catch (e: SecurityException) {
            release()
            return fail("Allow nearby devices and location access, then try again.")
        } catch (e: kotlinx.coroutines.CancellationException) {
            release()
            throw e
        } catch (e: Throwable) {
            release()
            return fail(e.message ?: "Could not start Wi-Fi Direct.")
        }
    }

    private fun reasonText(reason: Int): String = when (reason) {
        WifiP2pManager.P2P_UNSUPPORTED -> "This phone does not support Wi-Fi Direct."
        WifiP2pManager.BUSY -> BUSY_TEXT
        -1 -> "Allow nearby devices and location access, then try again."
        else -> "Android could not create the Wi-Fi Direct group. Make sure Wi-Fi is on and location is enabled."
    }

    @SuppressLint("MissingPermission")
    private fun release() {
        val m = manager
        val ch = channel
        channel = null
        if (m == null || ch == null) return
        val close = { if (Build.VERSION.SDK_INT >= 27) runCatching { ch.close() } }
        runCatching {
            m.removeGroup(ch, object : WifiP2pManager.ActionListener {
                override fun onSuccess() { close() }
                override fun onFailure(reason: Int) { close() }
            })
        }.onFailure { close() }
    }

    override fun stop() = release()

    companion object {
        /** The system requires `DIRECT-` plus two letters or digits. */
        const val PREFIX = "DIRECT-NS-"
    }
}
