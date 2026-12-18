package com.wansaw.netapp.ui

import androidx.compose.foundation.border
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Lock
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.RefreshCw
import com.composables.icons.lucide.ShieldCheck
import com.composables.icons.lucide.Wifi
import com.composables.icons.lucide.Zap
import com.wansaw.netapp.ClientController
import com.wansaw.netapp.ConnectOptions
import com.wansaw.netapp.Platform
import com.wansaw.netapp.WifiNet
import com.wansaw.netapp.bool
import com.wansaw.netapp.dnsProviders
import com.wansaw.netapp.formatBytes
import com.wansaw.netapp.formatDuration
import com.wansaw.netapp.int
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private val modeChoices = listOf("Auto detect" to "auto", "WireGuard" to "wireguard", "SOCKS5 proxy" to "socks5", "HTTP proxy" to "http")

@Composable
fun ConnectScreen(p: Platform, client: ClientController, wide: Boolean, onMessage: (String) -> Unit) {
    val st by client.state.collectAsState()
    val scope = rememberCoroutineScope()
    var nets by remember { mutableStateOf<List<WifiNet>>(emptyList()) }
    var netspotSsid by remember { mutableStateOf("") }
    var scanning by remember { mutableStateOf(false) }
    var scanError by remember { mutableStateOf("") }
    var selected by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }

    suspend fun refresh(rescan: Boolean) {
        scanning = true
        val r = client.scan(rescan)
        nets = r.networks; netspotSsid = r.netspotSsid; scanError = r.error
        if (selected == null) selected = r.networks.firstOrNull { it.connected }?.ssid ?: r.networks.firstOrNull { it.ssid == netspotSsid }?.ssid
        scanning = false
    }
    LaunchedEffect(st.helperUp) { if (st.helperUp) refresh(false) }
    LaunchedEffect(st.connected) { if (!st.connected && st.helperUp) { delay(1500); refresh(false) } }

    if (!st.helperUp) {
        NsCard(Modifier.fillMaxWidth(), selected = true) {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                CardTitle("NetSpot service is not running", "Joining Wi-Fi and creating the tunnel need the background service.")
                T("It is installed with the app. Start it again with the button below, or reboot.", 13, NS.text2)
                SmallButton("Restart Service", filled = true) { scope.launch { client.restartHelper()?.let(onMessage) } }
            }
        }
        return
    }

    val sel = nets.firstOrNull { it.ssid == selected }
    val listCard: @Composable (Modifier) -> Unit = { m ->
        NsCard(m) {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) { T("Available Networks", 16, weight = FontWeight.SemiBold) }
                    NsIcon(Lucide.RefreshCw, if (scanning) NS.accent else NS.text2, 20.dp, "Refresh networks", Modifier.tap { scope.launch { refresh(true) } })
                }
                if (scanError.isNotEmpty()) T(scanError, 12, NS.error)
                if (nets.isEmpty() && !scanning) T("No networks found. Check that Wi-Fi is on.", 13, NS.text2)
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    nets.forEach { n -> NetRow(n, n.ssid == selected, n.ssid == netspotSsid) { selected = n.ssid } }
                }
            }
        }
    }

    val formCard: @Composable (Modifier) -> Unit = { m ->
        if (st.connected) StatusCard(m, st.ssid, st.host, st.port, st.mode, st.seconds, st.rx, st.tx, busy) {
            scope.launch { busy = true; client.disconnect()?.let(onMessage); busy = false }
        } else if (sel == null) {
            NsCard(m) { T("Pick a network on the left.", 14, NS.text2) }
        } else {
            ConnectForm(m, p, sel, sel.ssid == netspotSsid, busy) { opts ->
                scope.launch {
                    busy = true
                    val err = client.connect(opts)
                    busy = false
                    if (err != null) {
                        // The system no longer has the password (profile removed), so ask for it again.
                        if (err.contains("needs a password")) p.prefs.put("known.${sel.ssid}", "0")
                        onMessage(err)
                    }
                }
            }
        }
    }

    if (wide) {
        Row(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            Box(Modifier.weight(0.9f).verticalScroll(rememberScrollState())) { listCard(Modifier.fillMaxWidth()) }
            Box(Modifier.weight(1.1f).verticalScroll(rememberScrollState())) { formCard(Modifier.fillMaxWidth()) }
        }
    } else {
        Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            listCard(Modifier.fillMaxWidth())
            formCard(Modifier.fillMaxWidth())
        }
    }
}

@Composable
private fun NetRow(n: WifiNet, selected: Boolean, verified: Boolean, onClick: () -> Unit) {
    val shape = RoundedCornerShape(12.dp)
    Row(
        Modifier.fillMaxWidth().background(NS.raised, shape).border(1.dp, if (selected) NS.accent else NS.outline, shape).tap(onClick = onClick).padding(horizontal = 14.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(5.dp)) {
            T(n.ssid, 14, weight = FontWeight.Bold, maxLines = 1)
            if (verified) Chip("NetSpot Verified", NS.accent, outline = true, icon = Lucide.ShieldCheck)
            if (selected && n.secured) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                NsIcon(Lucide.Lock, NS.text2, 12.dp); T("Secure (${n.security.split(' ').first().ifEmpty { "WPA2" }})", 12, NS.text2)
            }
        }
        if (n.connected) T("Connected", 12, NS.success)
        SignalBars(n.signal, if (verified || n.connected) NS.success else NS.text2)
        if (n.secured && !selected) NsIcon(Lucide.Lock, NS.text2, 14.dp, "Secured network")
    }
}

@Composable
private fun StatusCard(m: Modifier, ssid: String, host: String, port: Int, mode: String, seconds: Long, rx: Long, tx: Long, busy: Boolean, onDisconnect: () -> Unit) {
    NsCard(m, selected = true) {
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            CardTitle("Connected to $ssid", "All apps on this computer use the shared internet", Lucide.Wifi)
            Chip("Tunnel active", NS.success, dot = true)
            val modeText = when (mode) { "wireguard" -> "WireGuard"; "socks5" -> "SOCKS5 proxy"; "http" -> "HTTP proxy"; "direct" -> "Direct (no tunnel)"; else -> mode }
            Row { T("Host", 13, NS.text2, modifier = Modifier.width(90.dp)); SelectableText("$host:$port") }
            Row { T("Mode", 13, NS.text2, modifier = Modifier.width(90.dp)); T(modeText, 13) }
            Row { T("Time", 13, NS.text2, modifier = Modifier.width(90.dp)); T(formatDuration(seconds), 13) }
            Row { T("Traffic", 13, NS.text2, modifier = Modifier.width(90.dp)); T("↓ ${formatBytes(rx)}   ↑ ${formatBytes(tx)}", 13) }
            PrimaryButton("Disconnect", Modifier.fillMaxWidth(), busy = busy, danger = true, onClick = onDisconnect)
        }
    }
}

@Composable
private fun ConnectForm(m: Modifier, p: Platform, net: WifiNet, verified: Boolean, busy: Boolean, onConnect: (ConnectOptions) -> Unit) {
    var pass by remember(net.ssid) { mutableStateOf("") }
    var dnsIdx by remember { mutableStateOf(p.prefs.int("dns.provider", 0)) }
    var customDns by remember { mutableStateOf(p.prefs.get("dns.custom", "")) }
    var encrypted by remember { mutableStateOf(p.prefs.bool("dns.encrypted", true)) }
    var ads by remember { mutableStateOf(p.prefs.bool("ads.enabled", true)) }
    var anti by remember { mutableStateOf(p.prefs.bool("anti.on", true)) }
    var ipv6 by remember { mutableStateOf(p.prefs.bool("anti.ipv6", false)) }
    var auto by remember(net.ssid) { mutableStateOf(p.prefs.get("auto.ssid", "") == net.ssid) }
    var advanced by remember { mutableStateOf(false) }
    var modeIdx by remember { mutableStateOf(0) }
    var host by remember { mutableStateOf("") }
    var port by remember { mutableStateOf("") }
    var passError by remember { mutableStateOf<String?>(null) }
    var dnsError by remember { mutableStateOf<String?>(null) }
    var advError by remember { mutableStateOf<String?>(null) }

    NsCard(m) {
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            CardTitle("Connect to ${net.ssid}", if (verified) "NetSpot host detected on this network" else null, Lucide.Wifi)
            if (net.secured && !net.connected) {
                val saved = p.prefs.get("known.${net.ssid}", "") == "1"
                Field(
                    if (saved) "Password (saved)" else "Password", pass, { pass = it }, secret = true, error = passError,
                    placeholder = if (saved) "Saved. Leave empty to use it" else "Network password",
                )
                if (saved) T("The saved password is used when this stays empty. Type a new one to replace it.", 12, NS.text2)
            }
            val names = dnsProviders.map { it.first }
            Dropdown("DNS Provider", names, dnsIdx, { dnsIdx = it })
            if (dnsProviders[dnsIdx].second.isEmpty()) Field("Custom DNS server (IPv4)", customDns, { customDns = it.trim() }, error = dnsError, placeholder = "e.g. 1.1.1.1")
            T("DNS Mode", 12, NS.text2)
            Segmented(listOf("Encrypted (DoH/DoT)", "Normal (UDP)"), if (encrypted) 0 else 1, { encrypted = it == 0 })
            SwitchRow("Block Ads & Malware", ads, { ads = it }, trailing = if (ads) "Enabled" else "Off")
            T("Anti-Throttle Options", 12, NS.text2)
            CheckRow("Auto TTL 65 & MTU 1380 (Anti-Throttling)", anti, { anti = it })
            CheckRow("Enable IPv6", ipv6, { ipv6 = it })
            CheckRow("Auto-Connect to this network", auto, { auto = it })
            Row(Modifier.tap { advanced = !advanced }.padding(vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                T(if (advanced) "Advanced ▾" else "Advanced ▸", 12, NS.accent)
            }
            if (advanced) {
                Dropdown("Mode", modeChoices.map { it.first }, modeIdx, { modeIdx = it })
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Field("Host (optional)", host, { host = it.trim() }, Modifier.weight(1f), placeholder = "gateway")
                    Field("Port", port, { port = it.filter(Char::isDigit).take(5) }, Modifier.width(110.dp), numeric = true, placeholder = "4146")
                }
                if (advError != null) T(advError!!, 12, NS.error)
            }
            PrimaryButton("Connect & Optimize", Modifier.fillMaxWidth(), icon = Lucide.Zap, busy = busy) {
                passError = if (net.secured && !net.connected && pass.isEmpty() && !p.prefs.get("known.${net.ssid}", "").equals("1")) "Enter the network password" else
                    if (pass.isNotEmpty() && pass.length !in 8..63) "Use 8 to 63 characters" else null
                val dnsIp = if (dnsProviders[dnsIdx].second.isEmpty()) customDns else dnsProviders[dnsIdx].second
                dnsError = if (dnsIp.isNotEmpty() && !Regex("""^(\d{1,3}\.){3}\d{1,3}$""").matches(dnsIp)) "Enter an IPv4 address" else null
                val portNum = if (port.isEmpty()) 0 else port.toIntOrNull() ?: -1
                advError = if (portNum !in 0..65535) "Port must be 0 to 65535" else null
                if (passError != null || dnsError != null || advError != null) return@PrimaryButton
                p.prefs.put("dns.provider", dnsIdx.toString()); p.prefs.put("dns.custom", customDns); p.prefs.put("dns.encrypted", encrypted.toString())
                p.prefs.put("ads.enabled", ads.toString()); p.prefs.put("anti.on", anti.toString()); p.prefs.put("anti.ipv6", ipv6.toString())
                p.prefs.put("auto.ssid", if (auto) net.ssid else if (p.prefs.get("auto.ssid", "") == net.ssid) "" else p.prefs.get("auto.ssid", ""))
                if (net.secured) p.prefs.put("known.${net.ssid}", "1")
                onConnect(
                    ConnectOptions(
                        ssid = net.ssid, password = pass, security = net.security, mode = modeChoices[modeIdx].second, host = host, port = portNum,
                        dns = dnsIp, dnsTls = encrypted && dnsIp.isNotEmpty() && dnsProviders[dnsIdx].third.isNotEmpty(), dnsHost = dnsProviders[dnsIdx].third,
                        blockAds = ads, antiThrottle = anti,
                        ttl = p.prefs.int("anti.ttl", 65), hopLimit = p.prefs.int("anti.hop", 65), mtu = p.prefs.int("anti.mtu", 1380),
                        ipv6 = ipv6, autoConnect = auto,
                    ),
                )
            }
        }
    }
}
