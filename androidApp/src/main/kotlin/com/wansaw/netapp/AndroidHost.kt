package com.wansaw.netapp

import android.content.Context
import android.content.Intent
import android.os.Build
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put

/** Owns the hotspot and the engine. Lives as long as the process, driven by [HostService]. */
class AndroidHost(private val app: Context) : HostController {
    private val localCustom = LocalHotspot(app, custom = true)
    private val localSystem = LocalHotspot(app, custom = false)
    private val direct = DirectHotspot(app)
    private var active: Hotspot? = null
    private val watchdog = Watchdog(app) { text -> _state.update { it.copy(warning = text) } }
    private var watchdogJob: kotlinx.coroutines.Job? = null
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val _state = MutableStateFlow(HostState())
    override val state: StateFlow<HostState> = _state
    override val defaultSsid: String get() = (Build.MODEL ?: "NetSpot").filter { it.code in 32..126 }.ifEmpty { "NetSpot" }.take(32)

    override val androidInfo: String = run {
        val full = if (Build.VERSION.SDK_INT >= 36) Build.VERSION.SDK_INT_FULL else Build.VERSION.SDK_INT * 100000
        "Android ${Build.VERSION.RELEASE} (API ${full / 100000}.${full % 100000})"
    }

    override val methods: List<HostMethod> = listOf(
        HostMethod(
            "local", "Custom name and password",
            "Your own network name. Password optional (leave empty for an open network).",
            supported = LocalHotspot.canConfigure(),
            reason = "Needs Android 16 QPR1 or newer. This phone has $androidInfo.",
            custom = true, needsPassword = false, hasBand = true,
        ),
        HostMethod(
            "direct", "Wi-Fi Direct",
            "Your own password. The name starts with ${DirectHotspot.PREFIX} and a password is required.",
            supported = direct.supported,
            reason = if (Build.VERSION.SDK_INT < 29) "Needs Android 10 or newer. This phone has $androidInfo." else "This phone has no Wi-Fi Direct.",
            custom = true, needsPassword = true, ssidPrefix = DirectHotspot.PREFIX, hasBand = true,
        ),
        HostMethod(
            "system", "Android picks name and password",
            "Works on every phone. Android makes a new name and password each time you start.",
            supported = true, custom = false, needsPassword = false, hasBand = false,
        ),
    )

    override fun suggestPassword(): String {
        // No look-alike characters (0/O, 1/l/I) because people type this on another device.
        val chars = "abcdefghjkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789"
        val rnd = java.security.SecureRandom()
        return (1..10).map { chars[rnd.nextInt(chars.length)] }.joinToString("")
    }
    private val wifiManager get() = app.getSystemService(Context.WIFI_SERVICE) as android.net.wifi.WifiManager
    private fun wifiOn(): Boolean = runCatching { wifiManager.isWifiEnabled }.getOrDefault(true)

    override fun batteryOptimized(): Boolean {
        val pm = app.getSystemService(Context.POWER_SERVICE) as android.os.PowerManager
        return !pm.isIgnoringBatteryOptimizations(app.packageName)
    }

    override fun openSettings(what: String) {
        val tries = buildList {
            if (what == "battery") {
                add(Intent(android.provider.Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, android.net.Uri.parse("package:${app.packageName}")))
                add(Intent(android.provider.Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
            } else if (what == "wifi") {
                if (Build.VERSION.SDK_INT >= 30) add(Intent(android.provider.Settings.Panel.ACTION_WIFI))
                add(Intent(android.provider.Settings.ACTION_WIFI_SETTINGS))
            } else {
                add(Intent("android.settings.TETHER_SETTINGS"))
                add(Intent(android.provider.Settings.ACTION_WIRELESS_SETTINGS))
            }
            add(Intent(android.provider.Settings.ACTION_SETTINGS))
        }
        for (i in tries) {
            try { app.startActivity(i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)); return } catch (_: Exception) { }
        }
    }

    override suspend fun recheck() {
        val s = _state.value
        if (s.running || s.starting || (s.problem.isEmpty() && !s.wifiOff)) return
        val off = !wifiOn()
        _state.update { if (it.problem == "wifi_off" && !off) HostState() else it.copy(wifiOff = off) }
    }

    private val cacheDir get() = File(app.filesDir, "lists").path
    private var poller: kotlinx.coroutines.Job? = null

    private fun parseStatus(text: String): JsonObject? = runCatching { Json.parseToJsonElement(text).jsonObject }.getOrNull()

    override suspend fun start(o: HostOptions) {
        if (_state.value.running || _state.value.starting) return
        _state.value = HostState(starting = true)
        val method = methods.firstOrNull { it.id == o.method }
        if (method == null || !method.supported) {
            _state.value = HostState(error = method?.reason ?: "Unknown hotspot type.")
            return
        }
        // Wi-Fi Direct cannot work with Wi-Fi switched off, so say that before trying.
        if (method.id == "direct" && !wifiOn()) {
            _state.value = HostState(error = "Wi-Fi is off. Wi-Fi Direct needs Wi-Fi turned on. Enable Wi-Fi, then start again.", problem = "wifi_off", wifiOff = true)
            return
        }
        val hotspot: Hotspot = when (method.id) { "local" -> localCustom; "direct" -> direct; else -> localSystem }
        active = hotspot
        val result = hotspot.start(o)
        val info = result.getOrElse {
            active = null
            val busy = (it as? HotspotFailure)?.kind == "busy"
            _state.value = HostState(error = it.message.orEmpty(), problem = if (busy) "busy" else "", wifiOff = busy && !wifiOn())
            return
        }
        val engineMode = o.mode
        val config = buildJsonObject {
            put("mode", engineMode); put("port", o.port); put("bind", "0.0.0.0"); put("name", info.ssid)
            put("block_ads", o.blockAds); put("cache_dir", cacheDir)
            put("list_urls", JsonArray(o.listUrls.map { JsonPrimitive(it) }))
        }.toString()
        val status = withContext(Dispatchers.IO) { parseStatus(NetspotCore.start(config)) }
        val err = status?.get("error")?.jsonPrimitive?.contentOrNull.orEmpty()
        if (status == null || status["running"]?.jsonPrimitive?.booleanOrNull != true) {
            hotspot.stop()
            active = null
            _state.value = HostState(error = err.ifEmpty { "The sharing engine could not start." })
            return
        }
        _state.value = HostState(running = true, ssid = info.ssid, password = info.password, ip = info.ip, port = o.port, mode = engineMode, notice = info.notice)
        lastAt = 0L; lastText = ""; lastRx = 0; lastTx = 0
        app.startForegroundService(Intent(app, HostService::class.java))
        poller?.cancel()
        poller = scope.launch {
            while (isActive) {
                val s = withContext(Dispatchers.IO) { parseStatus(NetspotCore.status()) }
                if (s != null) _state.update {
                    it.copy(
                        devices = s["devices"]?.jsonPrimitive?.longOrNull?.toInt() ?: 0,
                        rx = s["rx"]?.jsonPrimitive?.longOrNull ?: 0,
                        tx = s["tx"]?.jsonPrimitive?.longOrNull ?: 0,
                        rules = s["rules"]?.jsonPrimitive?.longOrNull?.toInt() ?: 0,
                        ip = it.ip.ifEmpty { findHotspotIp() },
                    )
                }
                delay(1500)
            }
        }
        watchdogJob?.cancel()
        watchdogJob = scope.launch { watchdog.run() }
        // Refresh block lists in the background; the cached copy is already loaded.
        if (o.blockAds && o.listUrls.isNotEmpty()) scope.launch { syncLists(o.listUrls) }
    }

    override suspend fun stop() {
        poller?.cancel()
        watchdogJob?.cancel()
        withContext(Dispatchers.IO) { NetspotCore.stop() }
        active?.stop()
        active = null
        app.stopService(Intent(app, HostService::class.java))
        _state.value = HostState()
    }

    override suspend fun syncLists(urls: List<String>): ListSyncResult = withContext(Dispatchers.IO) {
        val arr = JsonArray(urls.map { JsonPrimitive(it) }).toString()
        val r = parseStatus(NetspotCore.syncLists(cacheDir, arr)) ?: return@withContext ListSyncResult(0, emptyList(), 0, "Sync failed")
        val counts = r["counts"]?.jsonArray?.map { it.jsonPrimitive.longOrNull?.toInt() ?: 0 }.orEmpty()
        val total = r["rules"]?.jsonPrimitive?.longOrNull?.toInt() ?: 0
        val failed = r["failed"]?.jsonPrimitive?.longOrNull?.toInt() ?: 0
        val errors = r["errors"]?.jsonArray?.joinToString("; ") { it.jsonPrimitive.content }.orEmpty()
        ListSyncResult(total, counts, failed, if (total == 0 && failed > 0) errors else "")
    }

    // Speed is the change in the byte counters between two notification updates.
    private var lastRx = 0L
    private var lastTx = 0L
    private var lastAt = 0L
    private var upBps = 0L
    private var downBps = 0L

    /** Two lines: "<mode> on <port> | Devices <n>" and "Speed Up <x>/s | Down <y>/s". */
    fun notificationText(): String {
        val s = _state.value
        val now = android.os.SystemClock.elapsedRealtime()
        if (lastAt == 0L || s.rx < lastRx || s.tx < lastTx) {
            upBps = 0; downBps = 0
        } else if (now - lastAt >= 500) {
            val secs = (now - lastAt) / 1000.0
            // rx = bytes coming from devices (the phone's upload side), tx = bytes sent to devices (their download).
            upBps = ((s.rx - lastRx) / secs).toLong()
            downBps = ((s.tx - lastTx) / secs).toLong()
        } else {
            return lastText
        }
        lastRx = s.rx; lastTx = s.tx; lastAt = now
        val modeName = when (s.mode) { "auto" -> "Auto"; "wireguard" -> "WireGuard"; "socks5" -> "SOCKS5"; "http" -> "HTTP"; else -> s.mode }
        lastText = "$modeName on ${s.port} | Devices ${s.devices}\n" +
            if (s.warning.isNotEmpty()) "No internet on this phone" else "Speed Up ${formatSpeed(upBps)} | Down ${formatSpeed(downBps)}"
        return lastText
    }

    private var lastText = ""
}
