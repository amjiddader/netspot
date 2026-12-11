package com.wansaw.netapp

import kotlinx.coroutines.flow.StateFlow

/** Key-value settings, backed by a properties file on desktop and SharedPreferences on Android. */
interface Prefs {
    fun get(key: String, default: String): String
    fun put(key: String, value: String)
}

fun Prefs.bool(key: String, default: Boolean) = get(key, default.toString()) == "true"
fun Prefs.int(key: String, default: Int) = get(key, default.toString()).toIntOrNull() ?: default

/** Block-list URLs the user switched on, plus the custom one. */
fun Prefs.enabledListUrls(): List<String> = buildList {
    adLists.forEach { if (bool("list.${it.first}", it.first != "malware")) add(it.third) }
    get("list.custom", "").trim().takeIf { it.startsWith("https://") }?.let { add(it) }
}

/** Options for a reconnect without the form (Auto-Connect). The password is already stored by NetworkManager. */
fun Prefs.savedConnectOptions(ssid: String): ConnectOptions {
    val p = dnsProviders[int("dns.provider", 0).coerceIn(0, dnsProviders.lastIndex)]
    val custom = get("dns.custom", "")
    val ip = if (p.second.isEmpty()) custom else p.second
    return ConnectOptions(
        ssid = ssid, password = "", security = "", mode = "auto", host = "", port = 0,
        dns = ip, dnsTls = bool("dns.encrypted", true) && ip.isNotEmpty() && p.third.isNotEmpty(), dnsHost = p.third,
        blockAds = bool("ads.enabled", true), antiThrottle = bool("anti.on", true),
        ttl = int("anti.ttl", 65), hopLimit = int("anti.hop", 65), mtu = int("anti.mtu", 1380),
        ipv6 = bool("anti.ipv6", false), autoConnect = true,
    )
}

data class HostOptions(
    val method: String,      // local | direct | system (see HostMethod)
    val mode: String,        // auto | wireguard | socks5 | http
    val port: Int,
    val ssid: String,
    val password: String,    // empty = open network
    val band: Int,           // 0 auto, 1 = 2.4 GHz, 2 = 5 GHz
    val blockAds: Boolean,
    val listUrls: List<String>,
)

data class HostState(
    val running: Boolean = false,
    val starting: Boolean = false,
    val devices: Int = 0,
    val rx: Long = 0,
    val tx: Long = 0,
    val ssid: String = "",
    val password: String = "",
    val ip: String = "",
    val port: Int = 0,
    val mode: String = "",
    val rules: Int = 0,
    val error: String = "",
    /** Not an error: for example "this phone ignored the custom name". */
    val notice: String = "",
    /** The phone's own internet stopped working while sharing. Shown on the screen and in the notification. */
    val warning: String = "",
    /** What stopped the start: "" (nothing special), "wifi_off" or "busy" (the system hotspot or Wi-Fi Direct is using Wi-Fi). */
    val problem: String = "",
    /** Wi-Fi is switched off right now. Only filled in after a failed start. */
    val wifiOff: Boolean = false,
)

/** One way of creating the Wi-Fi network. Unsupported ones are shown grayed out with [reason]. */
data class HostMethod(
    val id: String,
    val title: String,
    val caption: String,
    val supported: Boolean,
    val reason: String = "",
    /** The user can choose name and password. */
    val custom: Boolean,
    /** An open network is not possible, a password is required. */
    val needsPassword: Boolean,
    /** Fixed text the system puts in front of the name the user types. */
    val ssidPrefix: String = "",
    val hasBand: Boolean,
)

data class ListSyncResult(val total: Int, val counts: List<Int>, val failed: Int, val error: String = "")

/** Android only. */
interface HostController {
    val state: StateFlow<HostState>
    val methods: List<HostMethod>
    /** For example "Android 16 (API 36.0)". Shown so the user can see why a type is unavailable. */
    val androidInfo: String
    val defaultSsid: String
    fun suggestPassword(): String
    /** True when Android may still pause the app's network in the background (battery optimisation is on for it). */
    fun batteryOptimized(): Boolean
    /** Opens a system screen where the user fixes a [HostState.problem]: "wifi" (Wi-Fi switch) or "hotspot" (mobile hotspot). */
    fun openSettings(what: String)
    /** Called every second while a problem is shown, so the message disappears once the user turned Wi-Fi on. */
    suspend fun recheck()
    suspend fun start(o: HostOptions)
    suspend fun stop()
    suspend fun syncLists(urls: List<String>): ListSyncResult
}

data class WifiNet(
    val ssid: String,
    val signal: Int,
    val secured: Boolean,
    val security: String,
    val connected: Boolean,
)

data class ScanResult(val networks: List<WifiNet>, val netspotSsid: String, val error: String = "")

data class ConnectOptions(
    val ssid: String,
    val password: String,
    val security: String,
    val mode: String,        // auto | wireguard | socks5 | http
    val host: String,
    val port: Int,
    val dns: String,
    val dnsTls: Boolean,
    val dnsHost: String,
    val blockAds: Boolean,
    val antiThrottle: Boolean,
    val ttl: Int,
    val hopLimit: Int,
    val mtu: Int,
    val ipv6: Boolean,
    val autoConnect: Boolean,
)

data class ClientState(
    val helperUp: Boolean = false,
    val connected: Boolean = false,
    val ssid: String = "",
    val host: String = "",
    val port: Int = 0,
    val mode: String = "",
    val seconds: Long = 0,
    val rx: Long = 0,
    val tx: Long = 0,
    val currentSsid: String = "",
)

/** Linux and Windows. Talks to the privileged helper. */
interface ClientController {
    val state: StateFlow<ClientState>
    suspend fun scan(rescan: Boolean): ScanResult
    /** Returns an error text, or null on success. */
    suspend fun connect(o: ConnectOptions): String?
    suspend fun disconnect(): String?
    suspend fun restartHelper(): String?
    suspend fun setLaunchAtLogin(on: Boolean)
}

class Platform(
    val isDesktop: Boolean,
    val prefs: Prefs,
    val host: HostController?,
    val client: ClientController?,
    val appVersion: String,
    val openUrl: (String) -> Unit = {},
)

val dnsProviders = listOf(
    Triple("Cloudflare (1.1.1.1)", "1.1.1.1", "cloudflare-dns.com"),
    Triple("Quad9 (9.9.9.9)", "9.9.9.9", "dns.quad9.net"),
    Triple("Google (8.8.8.8)", "8.8.8.8", "dns.google"),
    Triple("AdGuard (94.140.14.14)", "94.140.14.14", "dns.adguard-dns.com"),
    Triple("Custom", "", ""),
)

val adLists = listOf(
    Triple("adguard", "AdGuard DNS Filter", "https://adguardteam.github.io/AdGuardSDNSFilter/Filters/filter.txt"),
    Triple("oisd", "OISD Basic", "https://small.oisd.nl/domainswild2"),
    Triple("malware", "Malware & Trackers", "https://raw.githubusercontent.com/StevenBlack/hosts/master/hosts"),
)

fun formatBytes(n: Long): String = when {
    n < 1024 -> "$n B"
    n < 1024 * 1024 -> "${n / 1024} KB"
    n < 1024L * 1024 * 1024 -> "%.1f MB".format(n / 1048576.0)
    else -> "%.2f GB".format(n / 1073741824.0)
}

fun formatDuration(s: Long): String = "%d:%02d:%02d".format(s / 3600, (s / 60) % 60, s % 60)

/** Bytes per second, for example "850 KB/s" or "4.2 MB/s". */
fun formatSpeed(bytesPerSecond: Long): String = when {
    bytesPerSecond < 1024 -> "$bytesPerSecond B/s"
    bytesPerSecond < 1024 * 1024 -> "${bytesPerSecond / 1024} KB/s"
    else -> "%.1f MB/s".format(bytesPerSecond / 1048576.0)
}
