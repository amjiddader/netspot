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
import androidx.compose.foundation.layout.fillMaxSize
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
import com.wansaw.netapp.HostMethod
import com.wansaw.netapp.HostOptions
import com.wansaw.netapp.Platform
import com.wansaw.netapp.bool
import com.wansaw.netapp.enabledListUrls
import com.wansaw.netapp.formatBytes
import com.wansaw.netapp.int
import androidx.compose.foundation.background
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import com.wansaw.netapp.HostState
import io.github.alexzhirkevich.qrose.options.QrBrush
import io.github.alexzhirkevich.qrose.options.solid
import io.github.alexzhirkevich.qrose.rememberQrCodePainter
import kotlinx.coroutines.delay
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
    val methods = host.methods
    val firstOk = methods.indexOfFirst { it.supported }.coerceAtLeast(0)
    var methodIdx by remember {
        val saved = methods.indexOfFirst { it.id == p.prefs.get("host.method", "") }
        mutableStateOf(if (saved >= 0 && methods[saved].supported) saved else firstOk)
    }
    val method = methods[methodIdx]

    var mode by remember { mutableStateOf(p.prefs.get("host.mode", "auto")) }
    var port by remember { mutableStateOf(p.prefs.get("host.port", "4146")) }
    var band by remember { mutableStateOf(p.prefs.int("host.band", 0)) }
    // Each type keeps its own name and password, so switching types never loses what you typed.
    var ssid by remember(method.id) { mutableStateOf(p.prefs.get("host.${method.id}.ssid", "").ifEmpty { host.defaultSsid.take(32 - method.ssidPrefix.length) }) }
    var pass by remember(method.id) {
        val saved = p.prefs.get("host.${method.id}.pass", "")
        val first = if (method.needsPassword && saved.isEmpty() && !p.prefs.get("host.${method.id}.seen", "").equals("1")) host.suggestPassword() else saved
        if (first != saved) p.prefs.put("host.${method.id}.pass", first)
        mutableStateOf(first)
    }
    var portError by remember { mutableStateOf<String?>(null) }
    var ssidError by remember { mutableStateOf<String?>(null) }
    var passError by remember { mutableStateOf<String?>(null) }
    val maxName = 32 - method.ssidPrefix.length

    // While a problem is shown, look again every second so "Wi-Fi is off" goes away once Wi-Fi is on.
    LaunchedEffect(st.problem) {
        while (st.problem.isNotEmpty()) { delay(1000); host.recheck() }
    }

    val start: () -> Unit = start@{
        val portNum = port.toIntOrNull()
        portError = if (portNum == null || portNum !in 1024..65535) "Use a port from 1024 to 65535" else null
        ssidError = if (method.custom && ssid.isBlank()) "Enter a network name" else null
        passError = when {
            !method.custom -> null
            method.needsPassword && pass.length !in 8..63 -> "Use 8 to 63 characters"
            pass.isNotEmpty() && pass.length !in 8..63 -> "Use 8 to 63 characters, or leave empty for an open network"
            else -> null
        }
        if (portError != null || ssidError != null || passError != null) return@start
        p.prefs.put("host.port", port); p.prefs.put("host.method", method.id)
        if (method.custom) {
            p.prefs.put("host.${method.id}.ssid", ssid); p.prefs.put("host.${method.id}.pass", pass); p.prefs.put("host.${method.id}.seen", "1")
        }
        scope.launch {
            host.start(HostOptions(method.id, mode, portNum!!, ssid.trim(), pass, band, p.prefs.bool("ads.enabled", true), p.prefs.enabledListUrls()))
        }
    }

    Column(Modifier.fillMaxSize().padding(if (wide) 0.dp else 4.dp), horizontalAlignment = Alignment.CenterHorizontally) {
    Column(Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(14.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        if (st.running) RunningHero() else IdleLogo()
        Chip(
            if (st.running) "Sharing • ${st.devices} ${if (st.devices == 1) "Device" else "Devices"} Connected" else "Ready to Share • 0 Devices Connected",
            if (st.running) NS.success else NS.text2, dot = true,
        )
        if (st.error.isNotEmpty()) ProblemCard(st, host)
        if (st.notice.isNotEmpty()) T(st.notice, 13, NS.accent)

        if (st.running) {
            if (st.warning.isNotEmpty()) WarningCard(st.warning, host)
            else if (host.batteryOptimized() && p.prefs.get("battery.asked", "") != "1") BatteryCard(p, host)
            ShareCard(st, onCopy)
        } else {
            NsCard(Modifier.fillMaxWidth()) {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    val locked = st.starting
                    Dropdown(
                        "Hotspot Type", methods.map { it.title }, methodIdx,
                        { if (!locked && methods[it].supported) { methodIdx = it; p.prefs.put("host.method", methods[it].id); ssidError = null; passError = null } },
                        isEnabled = { methods[it].supported },
                        subtitle = { if (methods[it].supported) methods[it].caption else methods[it].reason },
                    )
                    T(host.androidInfo, 12, NS.text2)
                    Dropdown("Mode", modes.map { it.first }, modes.indexOfFirst { it.second == mode }.coerceAtLeast(0), { if (!locked) { mode = modes[it].second; p.prefs.put("host.mode", mode) } })
                    Field("Port", port, { if (!locked) port = it.filter(Char::isDigit).take(5) }, enabled = !locked, numeric = true, leading = Lucide.Hash, error = portError)
                    Field(
                        if (method.ssidPrefix.isEmpty()) "Network Name (SSID)" else "Network Name (starts with ${method.ssidPrefix})",
                        ssid, { if (!locked) ssid = it.filter { c -> c.code in 32..126 }.take(maxName) },
                        enabled = !locked && method.custom, leading = Lucide.Smartphone, error = ssidError,
                        placeholder = if (method.custom) "" else "Chosen by Android",
                    )
                    if (method.ssidPrefix.isNotEmpty() && ssid.isNotEmpty()) T("Full name: ${method.ssidPrefix}$ssid", 12, NS.text2)
                    Field(
                        "Password", pass, { if (!locked) pass = it.filter { c -> c.code in 32..126 }.take(63) },
                        enabled = !locked && method.custom, secret = true, leading = Lucide.Lock,
                        placeholder = if (!method.custom) "Chosen by Android" else if (method.needsPassword) "8 to 63 characters" else "None (open network)",
                        error = passError,
                    )
                    if (!method.custom) T("Android makes a new name and password every time sharing starts. NetSpot shows them, with a QR code, once it is running.", 12, NS.text2)
                    if (method.custom && !method.needsPassword) T("Leave the password empty for an open network. Anyone nearby could then use your data.", 12, NS.text2)
                    if (method.hasBand) {
                        T("Band", 12, NS.text2)
                        Segmented(listOf("Auto", "2.4G", "5G"), band, { if (!locked) { band = it; p.prefs.put("host.band", it.toString()) } })
                    }
                }
            }
        }
        Spacer(Modifier.height(4.dp))
    }
    // The button stays on screen however long the content above gets.
    Spacer(Modifier.height(10.dp))
    if (st.running) PrimaryButton("Stop Hotspot", Modifier.width(260.dp), icon = Lucide.Power, pill = true, danger = true) { scope.launch { host.stop() } }
    else PrimaryButton("Start Hotspot", Modifier.width(260.dp), icon = Lucide.Power, pill = true, busy = st.starting, onClick = start)
    Spacer(Modifier.height(6.dp))
    }
}

/** What went wrong, and a button that opens the system screen where the user fixes it. */
@Composable
private fun ProblemCard(st: HostState, host: HostController) {
    NsCard(Modifier.fillMaxWidth(), pad = 14.dp, border = NS.error) {
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            T(st.error, 13)
            if (st.problem == "busy" || st.wifiOff) {
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    if (st.problem == "busy") SmallButton("Open hotspot settings") { host.openSettings("hotspot") }
                    if (st.wifiOff) SmallButton("Enable Wi-Fi", filled = true) { host.openSettings("wifi") }
                }
            }
        }
    }
}

/** The phone's own internet stopped. Says why when it can, and what to do. */
@Composable
private fun WarningCard(text: String, host: HostController) {
    NsCard(Modifier.fillMaxWidth(), pad = 14.dp, border = NS.error) {
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            T("No internet on this phone", 14, NS.error, FontWeight.SemiBold)
            T(text, 13)
            if (text.contains("background")) SmallButton("Allow in background", filled = true) { host.openSettings("battery") }
        }
    }
}

/** One-time offer: without it Android may pause the phone's network after a while with the screen off. */
@Composable
private fun BatteryCard(p: Platform, host: HostController) {
    var gone by remember { mutableStateOf(false) }
    if (gone) return
    NsCard(Modifier.fillMaxWidth(), pad = 14.dp) {
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            T("Keep sharing when the screen is off", 14, weight = FontWeight.SemiBold)
            T("Android can pause the phone's internet after a while with the screen off, and connected computers then lose their connection. Allow NetSpot to run in the background to prevent this.", 12, NS.text2)
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                SmallButton("Allow", filled = true) { p.prefs.put("battery.asked", "1"); gone = true; host.openSettings("battery") }
                SmallButton("Not now") { p.prefs.put("battery.asked", "1"); gone = true }
            }
        }
    }
}

/** Connection details with the QR code on a white card (scanners need a light background and a quiet border). */
@Composable
private fun ShareCard(st: HostState, onCopy: (String) -> Unit) {
    NsCard(Modifier.fillMaxWidth(), selected = true) {
        Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Box(Modifier.fillMaxWidth()) { CardTitle("Connect a device", "Scan this code with NetSpot or Join") }
            val code = "netspot://join?ssid=${enc(st.ssid)}&pass=${enc(st.password)}&ip=${st.ip}&port=${st.port}"
            val painter = rememberQrCodePainter(code) {
                colors {
                    dark = QrBrush.solid(Color.Black)
                    light = QrBrush.solid(Color.White)
                }
            }
            Box(Modifier.size(180.dp).background(Color.White, RoundedCornerShape(14.dp)).padding(10.dp)) {
                Image(painter, "QR code with the network name, password and address", Modifier.fillMaxSize())
            }
            Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Info("Network", st.ssid)
                Info("Password", st.password.ifEmpty { "None (open)" })
                Info("Address", "${st.ip.ifEmpty { "see Wi-Fi settings" }}:${st.port}")
                Info("Mode", modes.firstOrNull { it.second == st.mode }?.first ?: st.mode)
                Info("Traffic", "↓ ${formatBytes(st.rx)}  ↑ ${formatBytes(st.tx)}")
                if (st.rules > 0) Info("Ad rules", "%,d".format(st.rules))
                Spacer(Modifier.height(4.dp))
                SmallButton("Copy details") { onCopy("Network: ${st.ssid}\nPassword: ${st.password.ifEmpty { "(none)" }}\nAddress: ${st.ip}:${st.port}") }
            }
        }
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

/** Idle: only a small logo (about 80% smaller than the old 190 dp hero). The big animation is for when sharing is on. */
@Composable
private fun IdleLogo() {
    Box(Modifier.fillMaxWidth().height(40.dp), contentAlignment = Alignment.Center) {
        Image(painterResource(Res.drawable.logo), null, Modifier.size(38.dp))
    }
}

/** Sharing: the logo pulses inside a turning gradient ring with two ripples spreading outward. */
@Composable
private fun RunningHero() {
    val t = rememberInfiniteTransition()
    val ripple by t.animateFloat(0f, 1f, infiniteRepeatable(tween(2600, easing = LinearEasing), RepeatMode.Restart))
    val spin by t.animateFloat(0f, 360f, infiniteRepeatable(tween(6000, easing = LinearEasing), RepeatMode.Restart))
    val pulse by t.animateFloat(0.94f, 1.06f, infiniteRepeatable(tween(1300), RepeatMode.Reverse))
    Box(Modifier.size(150.dp), contentAlignment = Alignment.Center) {
        for (k in 0..1) {
            val phase = (ripple + k * 0.5f) % 1f
            Box(Modifier.size(150.dp).scale(0.5f + phase * 0.5f).alpha((1f - phase) * 0.8f).border(2.dp, NS.accent, CircleShape))
        }
        Box(Modifier.size(100.dp).rotate(spin).border(3.dp, Brush.sweepGradient(listOf(NS.accent, NS.vpn, NS.accent)), CircleShape))
        Image(painterResource(Res.drawable.logo), "NetSpot is sharing", Modifier.size(80.dp).scale(pulse))
    }
}
