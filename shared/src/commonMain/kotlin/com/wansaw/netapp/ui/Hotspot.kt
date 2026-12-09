package com.wansaw.netapp.ui

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.scale
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.border
import androidx.compose.ui.unit.dp
import androidx.compose.ui.text.font.FontWeight
import com.composables.icons.lucide.Hash
import com.composables.icons.lucide.Lock
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Smartphone
import com.composables.icons.lucide.Wifi
import com.composables.icons.lucide.Power
import com.composables.icons.lucide.Radio
import com.wansaw.netapp.HostController
import com.wansaw.netapp.HostOptions
import com.wansaw.netapp.Platform
import com.wansaw.netapp.bool
import com.wansaw.netapp.enabledListUrls
import com.wansaw.netapp.formatBytes
import com.wansaw.netapp.int
import io.github.alexzhirkevich.qrose.rememberQrCodePainter
import kotlinx.coroutines.launch
import com.wansaw.netapp.resources.Res
import com.wansaw.netapp.resources.logo
import org.jetbrains.compose.resources.painterResource

private val modes = listOf(
    "Auto (WireGuard + SOCKS5 + HTTP)" to "auto",
    "WireGuard" to "wireguard",
    "SOCKS5" to "socks5",
    "HTTP Proxy" to "http",
)

@Composable
fun HotspotScreen(p: Platform, host: HostController, wide: Boolean, onCopy: (String) -> Unit) {
    val st by host.state.collectAsState()
    val scope = rememberCoroutineScope()
    var mode by remember { mutableStateOf(p.prefs.get("host.mode", "auto")) }
    var port by remember { mutableStateOf(p.prefs.get("host.port", "4146")) }
    var ssid by remember { mutableStateOf(p.prefs.get("host.ssid", "").ifEmpty { host.defaultSsid }) }
    var pass by remember { mutableStateOf(p.prefs.get("host.pass", "")) }
    var band by remember { mutableStateOf(p.prefs.int("host.band", 0)) }
    var portError by remember { mutableStateOf<String?>(null) }
    var ssidError by remember { mutableStateOf<String?>(null) }
    var passError by remember { mutableStateOf<String?>(null) }
    val locked = st.running || st.starting

    Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(if (wide) 0.dp else 4.dp), verticalArrangement = Arrangement.spacedBy(14.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Hero(st.running)
        Chip(
            if (st.running) "Sharing • ${st.devices} ${if (st.devices == 1) "Device" else "Devices"} Connected" else "Ready to Share • 0 Devices Connected",
            if (st.running) NS.success else NS.text2, dot = true,
        )
        if (st.error.isNotEmpty()) T(st.error, 13, NS.error)

        val shown = st.running
        if (shown) {
            NsCard(Modifier.fillMaxWidth(), selected = true) {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    CardTitle("Connect a device", "Scan this code with NetSpot on a laptop, or join the network by hand")
                    val code = "netspot://join?ssid=${enc(st.ssid)}&pass=${enc(st.password)}&ip=${st.ip}&port=${st.port}"
                    Row(horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically) {
                        Image(rememberQrCodePainter(code), "QR code with the network name, password and address", Modifier.size(120.dp).clip(androidx.compose.foundation.shape.RoundedCornerShape(8.dp)))
                        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            Info("Network", st.ssid)
                            Info("Password", st.password.ifEmpty { "None (open)" })
                            Info("Address", "${st.ip.ifEmpty { "see Wi-Fi settings" }}:${st.port}")
                            Info("Mode", modes.firstOrNull { it.second == st.mode }?.first ?: st.mode)
                            Info("Traffic", "↓ ${formatBytes(st.rx)}  ↑ ${formatBytes(st.tx)}")
                            if (st.rules > 0) Info("Ad rules", st.rules.toString())
                            SmallButton("Copy details") { onCopy("Network: ${st.ssid}\nPassword: ${st.password.ifEmpty { "(none)" }}\nAddress: ${st.ip}:${st.port}") }
                        }
                    }
                }
            }
        }

        NsCard(Modifier.fillMaxWidth()) {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Dropdown("Mode", modes.map { it.first }, modes.indexOfFirst { it.second == mode }.coerceAtLeast(0), { if (!locked) { mode = modes[it].second; p.prefs.put("host.mode", mode) } })
                Field("Port", port, { if (!locked) port = it.filter(Char::isDigit).take(5) }, enabled = !locked, numeric = true, leading = Lucide.Hash, error = portError)
                Field("Network Name (SSID)", ssid, { if (!locked) ssid = it.take(32) }, enabled = !locked && host.canSetSsid, leading = Lucide.Smartphone, error = ssidError,
                    placeholder = if (host.canSetSsid) "" else "Chosen by Android")
                Field("Password", pass, { if (!locked) pass = it.take(63) }, enabled = !locked && host.canSetSsid, secret = true, leading = Lucide.Lock,
                    placeholder = if (host.canSetSsid) "None (open network)" else "Chosen by Android", error = passError)
                if (!host.canSetSsid) T("This Android version picks the network name and password itself. NetSpot shows them after you start.", 12, NS.text2)
                if (host.canSetSsid) {
                    T("Band", 12, NS.text2)
                    Segmented(listOf("Auto", "2.4G", "5G"), band, { if (!locked) { band = it; p.prefs.put("host.band", it.toString()) } })
                }
            }
        }

        PrimaryButton(
            if (st.running) "Stop Hotspot" else "Start Hotspot", Modifier.width(260.dp), icon = Lucide.Power, pill = true,
            busy = st.starting, danger = st.running,
        ) {
            if (st.running) { scope.launch { host.stop() }; return@PrimaryButton }
            val portNum = port.toIntOrNull()
            portError = if (portNum == null || portNum !in 1024..65535) "Use a port from 1024 to 65535" else null
            ssidError = if (host.canSetSsid && ssid.isBlank()) "Enter a network name" else null
            passError = if (host.canSetSsid && pass.isNotEmpty() && pass.length !in 8..63) "Use 8 to 63 characters, or leave empty for an open network" else null
            if (portError != null || ssidError != null || passError != null) return@PrimaryButton
            p.prefs.put("host.port", port); p.prefs.put("host.ssid", ssid); p.prefs.put("host.pass", pass)
            scope.launch { host.start(HostOptions(mode, portNum!!, ssid.trim(), pass, band, p.prefs.bool("ads.enabled", true), p.prefs.enabledListUrls())) }
        }
        Spacer(Modifier.height(8.dp))
    }
}

private fun enc(s: String) = buildString {
    for (b in s.encodeToByteArray()) {
        val c = b.toInt().toChar()
        if (c.isLetterOrDigit() || c in "-_.~") append(c) else append("%" + (b.toInt() and 0xff).toString(16).padStart(2, '0').uppercase())
    }
}

@Composable
private fun Info(k: String, v: String) {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        T(k, 12, NS.text2, modifier = Modifier.width(64.dp))
        SelectableText(v, 13, NS.text, FontWeight.Medium)
    }
}

@Composable
private fun Hero(active: Boolean) {
    val t = rememberInfiniteTransition()
    val r by t.animateFloat(0f, 1f, infiniteRepeatable(tween(2400, easing = LinearEasing), RepeatMode.Restart))
    Box(Modifier.size(190.dp), contentAlignment = Alignment.Center) {
        if (active) {
            for (k in 0..1) {
                val phase = (r + k * 0.5f) % 1f
                Box(Modifier.size(190.dp).scale(0.55f + phase * 0.45f).alpha(1f - phase).border(2.dp, NS.accent, CircleShape))
            }
        } else {
            Box(Modifier.size(170.dp).alpha(0.25f).border(1.dp, NS.accent, CircleShape))
        }
        Image(painterResource(Res.drawable.logo), null, Modifier.size(120.dp))
    }
}
