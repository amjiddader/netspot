package com.wansaw.netapp.desktop

import com.wansaw.netapp.ClientController
import com.wansaw.netapp.ClientState
import com.wansaw.netapp.ConnectOptions
import com.wansaw.netapp.ScanResult
import com.wansaw.netapp.WifiNet
import java.io.File
import java.net.StandardProtocolFamily
import java.net.UnixDomainSocketAddress
import java.nio.ByteBuffer
import java.nio.channels.Channels
import java.nio.channels.SocketChannel
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put

/** Talks to `netspot-helper` over `/run/netspot/helper.sock` (Linux). */
class HelperClient : ClientController {
    private val _state = MutableStateFlow(ClientState())
    override val state: StateFlow<ClientState> = _state
    private val isWindows = System.getProperty("os.name").lowercase().contains("win")
    private val sock = File(System.getenv("NETSPOT_DEV_SOCKET")?.takeIf { it.isNotEmpty() } ?: "/run/netspot/helper.sock")

    /** One request and one reply line. The helper closes the connection after it. */
    private fun call(cmd: JsonObject, timeoutMs: Long = 90_000): JsonObject {
        val line = (cmd.toString() + "\n").toByteArray()
        val out = StringBuilder()
        val deadline = System.currentTimeMillis() + timeoutMs
        if (isWindows) {
            // A named pipe opens like a file. Data is exchanged on one handle: write the request, then read the reply.
            java.io.RandomAccessFile("""\\.\pipe\netspot-helper""", "rw").use { f ->
                f.write(line)
                val buf = ByteArray(8192)
                while (!out.contains('\n')) {
                    if (System.currentTimeMillis() > deadline) error("The service did not answer in time")
                    val n = f.read(buf)
                    if (n < 0) break
                    out.append(String(buf, 0, n))
                }
            }
        } else {
            SocketChannel.open(StandardProtocolFamily.UNIX).use { ch ->
                ch.connect(UnixDomainSocketAddress.of(sock.toPath()))
                ch.write(ByteBuffer.wrap(line))
                ch.configureBlocking(true)
                val buf = ByteBuffer.allocate(8192)
                while (!out.contains('\n')) {
                    if (System.currentTimeMillis() > deadline) error("The service did not answer in time")
                    buf.clear()
                    val n = ch.read(buf)
                    if (n < 0) break
                    out.append(String(buf.array(), 0, n))
                }
            }
        }
        return Json.parseToJsonElement(out.toString().trim()).jsonObject
    }

    private suspend fun ask(cmd: JsonObject): Result<JsonObject> = withContext(Dispatchers.IO) { runCatching { call(cmd) } }

    private fun JsonObject.str(k: String) = this[k]?.jsonPrimitive?.contentOrNull ?: ""
    private fun JsonObject.long(k: String) = this[k]?.jsonPrimitive?.longOrNull ?: 0L

    /** Polls `status` forever. Call once from the app. */
    suspend fun poll() {
        while (true) {
            val r = ask(buildJsonObject { put("op", "status") })
            _state.value = r.fold(
                { o ->
                    ClientState(
                        helperUp = true,
                        connected = o["connected"]?.jsonPrimitive?.booleanOrNull == true,
                        ssid = o.str("ssid"), host = o.str("host"), port = o.long("port").toInt(), mode = o.str("mode"),
                        seconds = o.long("seconds"), rx = o.long("rx"), tx = o.long("tx"), currentSsid = o.str("ssid"),
                    )
                },
                { ClientState(helperUp = false) },
            )
            delay(if (_state.value.connected) 1000 else 2500)
        }
    }

    override suspend fun scan(rescan: Boolean): ScanResult {
        val r = ask(buildJsonObject { put("op", "scan"); put("rescan", rescan) }).getOrElse { return ScanResult(emptyList(), "", it.message ?: "Scan failed") }
        if (r["ok"]?.jsonPrimitive?.booleanOrNull != true) return ScanResult(emptyList(), "", r.str("error"))
        val nets = (r["networks"] as? JsonArray).orEmpty().map { e ->
            val o = e.jsonObject
            WifiNet(o.str("ssid"), o.long("signal").toInt(), o["secured"]?.jsonPrimitive?.booleanOrNull == true, o.str("security"), o["connected"]?.jsonPrimitive?.booleanOrNull == true)
        }
        return ScanResult(nets, r.str("netspot"))
    }

    override suspend fun connect(o: ConnectOptions): String? {
        val r = ask(
            buildJsonObject {
                put("op", "connect"); put("ssid", o.ssid); put("password", o.password); put("security", o.security)
                put("autoconnect", o.autoConnect); put("mode", o.mode); put("host", o.host); put("port", o.port)
                put("dns", o.dns); put("dns_tls", o.dnsTls); put("dns_host", o.dnsHost); put("block_ads", o.blockAds)
                put("anti_throttle", o.antiThrottle); put("ttl", o.ttl); put("hop_limit", o.hopLimit); put("mtu", o.mtu); put("ipv6", o.ipv6)
            },
        ).getOrElse { return "The NetSpot service is not reachable. ${it.message.orEmpty()}".trim() }
        return if (r["ok"]?.jsonPrimitive?.booleanOrNull == true) null else r.str("error").ifEmpty { "Connection failed" }
    }

    override suspend fun disconnect(): String? {
        val r = ask(buildJsonObject { put("op", "disconnect") }).getOrElse { return it.message }
        return if (r["ok"]?.jsonPrimitive?.booleanOrNull == true) null else r.str("error")
    }

    override suspend fun restartHelper(): String? = withContext(Dispatchers.IO) {
        if (isWindows) return@withContext runCatching {
            // Restarting a service needs administrator rights. `Start-Process -Verb RunAs` shows the Windows prompt.
            val script = "Start-Process -Verb RunAs -Wait -WindowStyle Hidden -FilePath sc.exe -ArgumentList 'stop','NetSpotHelper'; " +
                "Start-Process -Verb RunAs -Wait -WindowStyle Hidden -FilePath sc.exe -ArgumentList 'start','NetSpotHelper'"
            val p = ProcessBuilder("powershell", "-NoProfile", "-NonInteractive", "-Command", script).redirectErrorStream(true).start()
            val text = p.inputStream.bufferedReader().readText()
            if (!p.waitFor(90, TimeUnit.SECONDS)) { p.destroyForcibly(); "Timed out waiting for the administrator prompt" }
            else if (p.exitValue() == 0) null else text.trim().ifEmpty { "Could not restart the service" }
        }.getOrElse { it.message ?: "Could not restart the service" }
        runCatching {
            // A polkit rule shipped with the package lets local users restart this one unit. Fall back to a password prompt.
            fun run(vararg cmd: String): Pair<Int, String> {
                val p = ProcessBuilder(*cmd).redirectErrorStream(true).start()
                val out = p.inputStream.bufferedReader().readText()
                if (!p.waitFor(60, TimeUnit.SECONDS)) { p.destroyForcibly(); return -1 to "Timed out" }
                return p.exitValue() to out.trim()
            }
            val first = run("systemctl", "restart", "netspot-helper.service")
            if (first.first == 0) null else {
                val second = run("pkexec", "systemctl", "restart", "netspot-helper.service")
                if (second.first == 0) null else second.second.ifEmpty { first.second }.ifEmpty { "Could not restart the service" }
            }
        }.getOrElse { it.message ?: "Could not restart the service" }
    }

    override suspend fun setLaunchAtLogin(on: Boolean) = withContext(Dispatchers.IO) {
        if (isWindows) {
            // The launcher that started this JVM (netspot.exe).
            val exe = ProcessHandle.current().info().command().orElse(null) ?: return@withContext
            val args = if (on) arrayOf("reg", "add", "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run", "/v", "NetSpot", "/t", "REG_SZ", "/d", "\"$exe\"", "/f")
            else arrayOf("reg", "delete", "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run", "/v", "NetSpot", "/f")
            runCatching { ProcessBuilder(*args).redirectErrorStream(true).start().waitFor() }
            return@withContext
        }
        val dir = File(System.getProperty("user.home"), ".config/autostart")
        val f = File(dir, "netspot.desktop")
        if (on) {
            dir.mkdirs()
            f.writeText("[Desktop Entry]\nType=Application\nName=NetSpot\nExec=/opt/netspot/bin/netspot\nIcon=netspot\nX-GNOME-Autostart-enabled=true\n")
        } else f.delete()
        Unit
    }
}
