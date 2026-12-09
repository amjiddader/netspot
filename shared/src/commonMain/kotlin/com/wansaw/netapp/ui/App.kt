package com.wansaw.netapp.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Settings
import com.composables.icons.lucide.Shield
import com.composables.icons.lucide.Smartphone
import com.composables.icons.lucide.Wifi
import com.wansaw.netapp.Platform
import kotlinx.coroutines.delay
import com.wansaw.netapp.resources.Res
import com.wansaw.netapp.resources.logo
import org.jetbrains.compose.resources.painterResource

enum class Tab(val title: String, val icon: ImageVector) {
    Connect("Connect", Lucide.Wifi), Hotspot("Hotspot", Lucide.Smartphone), Settings("Settings", Lucide.Settings)
}

/** `titleBar` is the desktop window title bar (drawn by the window host); empty on Android. */
@Composable
fun NetspotApp(p: Platform, onCopy: (String) -> Unit = {}, onTrayChange: (Boolean) -> Unit = {}, titleBar: @Composable (vpnClick: () -> Unit) -> Unit = {}) {
    val tabs = remember {
        buildList {
            if (p.isDesktop) { add(Tab.Connect); if (p.host != null) add(Tab.Hotspot); add(Tab.Settings) }
            else { add(Tab.Hotspot); add(Tab.Connect); add(Tab.Settings) }
        }.filter { it != Tab.Connect || p.client != null }
    }
    var tab by remember { mutableStateOf(tabs.first()) }
    var message by remember { mutableStateOf<String?>(null) }
    var vpnSheet by remember { mutableStateOf(false) }
    LaunchedEffect(message) { if (message != null) { delay(6000); message = null } }

    Box(Modifier.fillMaxSize().background(NS.bg)) {
        Column(Modifier.fillMaxSize()) {
            titleBar { vpnSheet = true }
            BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
                val wide = p.isDesktop && maxWidth > 760.dp
                if (p.isDesktop) {
                    Row(Modifier.fillMaxSize()) {
                        Sidebar(p, tabs, tab) { tab = it }
                        Column(Modifier.weight(1f).fillMaxHeight().padding(24.dp)) {
                            Header(tab, p) { vpnSheet = true }
                            Spacer(Modifier.height(16.dp))
                            Body(p, tab, wide, { message = it }, onCopy, onTrayChange)
                        }
                    }
                } else {
                    Column(Modifier.fillMaxSize()) {
                        PhoneTop { vpnSheet = true }
                        Box(Modifier.weight(1f).fillMaxWidth().padding(horizontal = 16.dp)) { Body(p, tab, false, { message = it }, onCopy, onTrayChange) }
                        BottomBar(tabs, tab) { tab = it }
                    }
                }
            }
        }
        message?.let {
            Box(Modifier.align(Alignment.BottomCenter).padding(bottom = if (p.isDesktop) 24.dp else 90.dp, start = 16.dp, end = 16.dp)) {
                Row(Modifier.background(NS.raised, RoundedCornerShape(12.dp)).border(1.dp, NS.error, RoundedCornerShape(12.dp)).padding(14.dp), horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                    T(it, 13, modifier = Modifier.weight(1f, fill = false)); SmallButton("OK") { message = null }
                }
            }
        }
        if (vpnSheet) {
            Box(Modifier.fillMaxSize().background(androidx.compose.ui.graphics.Color(0xAA000000)).tap { vpnSheet = false }, contentAlignment = Alignment.Center) {
                NsCard(Modifier.padding(24.dp).width(320.dp).tap { }, selected = true) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        NsIcon(Lucide.Shield, NS.vpn, 40.dp)
                        T("VPN Mode", 18, weight = FontWeight.SemiBold)
                        Chip("Coming Soon", NS.vpn)
                        T("Remote servers and imported configs will arrive in a later version.", 13, NS.text2)
                        SmallButton("Close", filled = true) { vpnSheet = false }
                    }
                }
            }
        }
    }
}

@Composable
private fun Body(p: Platform, tab: Tab, wide: Boolean, onMessage: (String) -> Unit, onCopy: (String) -> Unit, onTrayChange: (Boolean) -> Unit) {
    when (tab) {
        Tab.Connect -> p.client?.let { ConnectScreen(p, it, wide, onMessage) }
        Tab.Hotspot -> p.host?.let { HotspotScreen(p, it, wide, onCopy) }
        Tab.Settings -> SettingsScreen(p, wide, onMessage, onTrayChange)
    }
}

@Composable
fun VpnPill(small: Boolean = false, onClick: () -> Unit) {
    Row(
        Modifier.clip(RoundedCornerShape(50)).background(NS.surface).border(1.dp, NS.vpn, RoundedCornerShape(50)).tap(onClick = onClick)
            .padding(horizontal = if (small) 10.dp else 14.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        NsIcon(Lucide.Shield, NS.vpn, 16.dp)
        if (!small) T("VPN MODE", 12, NS.vpn, FontWeight.Bold)
    }
}

@Composable
private fun Header(tab: Tab, p: Platform, onVpn: () -> Unit) {
    val (title, sub) = when (tab) {
        Tab.Connect -> "Connect" to "Join a NetSpot network and use it in every app"
        Tab.Hotspot -> "Hotspot" to "Share this device's internet connection"
        Tab.Settings -> "Settings" to "Configure hotspot sharing, anti-throttling, and ad-blocking rules"
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) { T(title, 24, weight = FontWeight.SemiBold); T(sub, 13, NS.text2) }
    }
}

@Composable
private fun Sidebar(p: Platform, tabs: List<Tab>, tab: Tab, onSelect: (Tab) -> Unit) {
    val client = p.client?.state?.collectAsState()
    val host = p.host?.state?.collectAsState()
    Column(Modifier.width(200.dp).fillMaxHeight().background(NS.surface).padding(vertical = 20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Image(painterResource(Res.drawable.logo), "NetSpot", Modifier.size(72.dp))
        Spacer(Modifier.height(4.dp))
        T("NetSpot", 15, weight = FontWeight.SemiBold)
        Spacer(Modifier.height(20.dp))
        tabs.forEach { t ->
            val on = t == tab
            Row(
                Modifier.fillMaxWidth().padding(horizontal = 10.dp, vertical = 2.dp).clip(RoundedCornerShape(10.dp)).background(if (on) NS.raised else androidx.compose.ui.graphics.Color.Transparent).tap { onSelect(t) },
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(Modifier.width(3.dp).height(36.dp).background(if (on) NS.accent else androidx.compose.ui.graphics.Color.Transparent))
                Spacer(Modifier.width(12.dp))
                NsIcon(t.icon, if (on) NS.accent else NS.text2, 20.dp)
                Spacer(Modifier.width(12.dp))
                T(t.title, 14, if (on) NS.accent else NS.text2, if (on) FontWeight.SemiBold else FontWeight.Normal)
            }
        }
        Spacer(Modifier.weight(1f))
        val up = client?.value?.helperUp == true
        val state = when {
            host?.value?.running == true -> "Connected: Hotspot Active"
            client?.value?.connected == true -> "Connected: ${client.value.ssid}"
            else -> null
        }
        Column(Modifier.padding(horizontal = 14.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Box(Modifier.size(8.dp).background(if (up || p.client == null) NS.success else NS.error, CircleShape))
                T("v${p.appVersion} • Daemon: ${if (up || p.client == null) "Running" else "Stopped"}", 11, NS.text2)
            }
            if (state != null) T(state, 11, NS.success)
        }
    }
}

@Composable
private fun PhoneTop(onVpn: () -> Unit) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
        Image(painterResource(Res.drawable.logo), null, Modifier.size(34.dp))
        Spacer(Modifier.width(10.dp))
        T("NetSpot", 18, weight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
        Box(
            Modifier.size(44.dp).clip(CircleShape).background(NS.vpn).tap(onClick = onVpn),
            contentAlignment = Alignment.Center,
        ) { NsIcon(Lucide.Shield, androidx.compose.ui.graphics.Color.White, 22.dp, "VPN mode, coming soon") }
    }
}

@Composable
private fun BottomBar(tabs: List<Tab>, tab: Tab, onSelect: (Tab) -> Unit) {
    Row(Modifier.fillMaxWidth().background(NS.surface).border(1.dp, NS.outline).padding(vertical = 6.dp)) {
        tabs.forEach { t ->
            val on = t == tab
            Column(Modifier.weight(1f).tap { onSelect(t) }.padding(vertical = 6.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Box(Modifier.width(22.dp).height(3.dp).background(if (on) NS.accent else androidx.compose.ui.graphics.Color.Transparent, RoundedCornerShape(2.dp)))
                NsIcon(t.icon, if (on) NS.accent else NS.text2, 22.dp, t.title)
                T(t.title, 11, if (on) NS.accent else NS.text2)
            }
        }
    }
}
