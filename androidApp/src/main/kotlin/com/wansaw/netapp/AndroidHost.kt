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
        val hotspot: Hotspot = when (method.id) { "local" -> localCustom; "direct" -> direct; else -> localSystem }
        active = hotspot
        val result = hotspot.start(o)
        val info = result.getOrElse {
            active = null
            _state.value = HostState(error = it.message.orEmpty())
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
        // Refresh block lists in the background; the cached copy is already loaded.
        if (o.blockAds && o.listUrls.isNotEmpty()) scope.launch { syncLists(o.listUrls) }
    }

    override suspend fun stop() {
        poller?.cancel()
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

    fun notificationText(): String {
        val s = _state.value
        val modeName = when (s.mode) { "auto" -> "Auto"; "wireguard" -> "WireGuard"; "socks5" -> "SOCKS5"; "http" -> "HTTP"; else -> s.mode }
        return "Mode: $modeName • Port: ${s.port} • ${s.devices} ${if (s.devices == 1) "device" else "devices"} • ↓ ${formatBytes(s.rx)} ↑ ${formatBytes(s.tx)}"
    }
}
