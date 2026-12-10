package com.wansaw.netapp.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Github
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Settings
import com.composables.icons.lucide.ShieldCheck
import com.wansaw.netapp.Platform
import com.wansaw.netapp.adLists
import com.wansaw.netapp.bool
import com.wansaw.netapp.enabledListUrls
import com.wansaw.netapp.int
import kotlinx.coroutines.launch

private const val REPO_URL = "https://github.com/amjiddader/netspot"

@Composable
fun SettingsScreen(p: Platform, wide: Boolean, onMessage: (String) -> Unit, onTrayChange: (Boolean) -> Unit) {
    val scope = rememberCoroutineScope()
    val clientState = p.client?.state?.collectAsState()
    val hostState = p.host?.state?.collectAsState()

    var adsOn by remember { mutableStateOf(p.prefs.bool("ads.enabled", true)) }
    val listOn = remember { adLists.associate { it.first to mutableStateOf(p.prefs.bool("list.${it.first}", it.first != "malware")) } }
    var custom by remember { mutableStateOf(p.prefs.get("list.custom", "")) }
    var customError by remember { mutableStateOf<String?>(null) }
    var syncing by remember { mutableStateOf(false) }
    var counts by remember { mutableStateOf(adLists.associate { it.first to p.prefs.int("count.${it.first}", 0) }) }
    var lastSync by remember { mutableStateOf(p.prefs.get("sync.text", "Not synced yet")) }
    var autoUpdate by remember { mutableStateOf(p.prefs.bool("ads.auto", true)) }

    var ttl by remember { mutableStateOf(p.prefs.get("anti.ttl", "65")) }
    var hop by remember { mutableStateOf(p.prefs.get("anti.hop", "65")) }
    var mtu by remember { mutableStateOf(p.prefs.get("anti.mtu", "1380")) }
    var port by remember { mutableStateOf(p.prefs.get("host.port", "4146")) }
    var noV6 by remember { mutableStateOf(!p.prefs.bool("anti.ipv6", false)) }
    var startup by remember { mutableStateOf(p.prefs.bool("sys.startup", false)) }
    var tray by remember { mutableStateOf(p.prefs.bool("sys.tray", false)) }

    fun numError(v: String, lo: Int, hi: Int): String? = v.toIntOrNull().let { if (it == null || it !in lo..hi) "$lo to $hi" else null }


    val adCard: @Composable () -> Unit = {
        NsCard(Modifier.fillMaxWidth()) {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                CardTitle("AdBlocker Profiles", "Block ads, trackers, and malware at the network level", Lucide.ShieldCheck)
                SwitchRow("AdBlocker", adsOn, { adsOn = it; p.prefs.put("ads.enabled", it.toString()) })
                if (p.host != null) {
                    adLists.forEach { (id, title, _) ->
                        val on = listOn.getValue(id)
                        SwitchRow(title, on.value, { on.value = it; p.prefs.put("list.$id", it.toString()) }, enabled = adsOn,
                            trailing = counts[id]?.takeIf { it > 0 }?.let { "%,d rules".format(it) })
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.Bottom) {
                        Field("Custom list URL (https)", custom, { custom = it.trim(); customError = null }, Modifier.weight(1f), error = customError, placeholder = "https://…")
                        SmallButton(if (syncing) "Syncing…" else "Sync Now", filled = true, enabled = !syncing && adsOn) {
                            if (custom.isNotEmpty() && !custom.startsWith("https://")) { customError = "Use an https:// address"; return@SmallButton }
                            p.prefs.put("list.custom", custom)
                            scope.launch {
                                syncing = true
                                val all = p.prefs.enabledListUrls()
                                val r = p.host.syncLists(all)
                                val builtIn = adLists.filter { listOn.getValue(it.first).value }
                                counts = counts + builtIn.withIndex().associate { (i, l) -> l.first to (r.counts.getOrNull(i) ?: 0) }
                                counts.forEach { (k, v) -> p.prefs.put("count.$k", v.toString()) }
                                lastSync = if (r.error.isNotEmpty()) "Sync failed: ${r.error}" else "Rules compiled: %,d${if (r.failed > 0) " • ${r.failed} list(s) failed, cached copy used" else ""}".format(r.total)
                                p.prefs.put("sync.text", lastSync)
                                if (r.error.isNotEmpty()) onMessage(r.error)
                                syncing = false
                            }
                        }
                    }
                    T(lastSync, 12, NS.text2)
                    SwitchRow("Auto-update AdBlock rules", autoUpdate, { autoUpdate = it; p.prefs.put("ads.auto", it.toString()) }, caption = "Each time sharing starts")
                } else {
                    T("The phone that shares the connection downloads and applies the block lists. This switch tells it whether to block ads for this computer.", 12, NS.text2)
                }
            }
        }
    }

    val sysCard: @Composable () -> Unit = {
        val up = clientState?.value?.helperUp == true
        NsCard(Modifier.fillMaxWidth()) {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                CardTitle("System Integration", "Manage background service and application behavior", Lucide.Settings)
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Column(Modifier.weight(1f)) { T("Background Service", 14) }
                    Chip(if (up) "Running" else "Stopped", if (up) NS.success else NS.error, dot = true)
                    SmallButton("Restart Service") { scope.launch { p.client?.restartHelper()?.let(onMessage) } }
                }
                SwitchRow("Launch at Startup", startup, { startup = it; p.prefs.put("sys.startup", it.toString()); scope.launch { p.client?.setLaunchAtLogin(it) } })
                SwitchRow("Minimize to System Tray", tray, { tray = it; p.prefs.put("sys.tray", it.toString()); onTrayChange(it) })
                Chip("Service v${p.appVersion} (${if (up) "Active, Privileged" else "Not running"})", NS.text2)
            }
        }
    }

    val tuneCard: @Composable () -> Unit = {
        NsCard(Modifier.fillMaxWidth()) {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                CardTitle("Anti-Throttle & Kernel Tuning", "Bypass carrier rate limits and packet inspection")
                if (p.isDesktop) {
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Field("IPv4 TTL", ttl, { ttl = it.filter(Char::isDigit).take(3); numError(ttl, 1, 255) ?: p.prefs.put("anti.ttl", ttl) }, Modifier.weight(1f), numeric = true, error = numError(ttl, 1, 255))
                        Field("IPv6 Hop Limit", hop, { hop = it.filter(Char::isDigit).take(3); numError(hop, 1, 255) ?: p.prefs.put("anti.hop", hop) }, Modifier.weight(1f), numeric = true, error = numError(hop, 1, 255))
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Field("Interface MTU", mtu, { mtu = it.filter(Char::isDigit).take(4); numError(mtu, 576, 1500) ?: p.prefs.put("anti.mtu", mtu) }, Modifier.weight(1f), numeric = true, error = numError(mtu, 576, 1500))
                        Field("Default Bind Port", port, { port = it.filter(Char::isDigit).take(5); numError(port, 1024, 65535) ?: p.prefs.put("host.port", port) }, Modifier.weight(1f), numeric = true, error = numError(port, 1024, 65535))
                    }
                    SwitchRow("Disable IPv6 while connected", noV6, { noV6 = it; p.prefs.put("anti.ipv6", (!it).toString()) })
                    val ok = numError(ttl, 1, 255) == null && numError(mtu, 576, 1500) == null
                    Chip(if (ok) "Optimized for Mobile Hotspot Sharing (TTL=$ttl, MTU=$mtu)" else "Check the values above", if (ok) NS.accent else NS.error)
                } else {
                    Field("Default Bind Port", port, { port = it.filter(Char::isDigit).take(5); numError(port, 1024, 65535) ?: p.prefs.put("host.port", port) }, numeric = true, error = numError(port, 1024, 65535))
                    T("TTL and MTU tuning is applied on the computer that connects. Set it there.", 12, NS.text2)
                }
            }
        }
    }

    val aboutCard: @Composable () -> Unit = {
        NsCard(Modifier.fillMaxWidth().tap { p.openUrl(REPO_URL) }) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    CardTitle("About")
                    T("NetSpot ${p.appVersion}", 13)
                    T("wansaw.com • free and open source", 12, NS.text2)
                    T("github.com/amjiddader/netspot", 12, NS.accent)
                }
                NsIcon(Lucide.Github, NS.accent, 24.dp, "Open the NetSpot project page on GitHub")
            }
        }
    }

    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        if (wide) {
            Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(16.dp)) { adCard(); if (p.isDesktop) sysCard() }
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(16.dp)) { tuneCard(); aboutCard() }
            }
        } else {
            adCard(); tuneCard(); aboutCard()
        }
    }
}
