package com.wansaw.netapp.desktop

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Tray
import androidx.compose.ui.window.Window
import androidx.compose.ui.window.isTraySupported
import androidx.compose.ui.window.WindowPosition
import androidx.compose.ui.window.application
import androidx.compose.ui.window.rememberWindowState
import com.wansaw.netapp.Platform
import com.wansaw.netapp.savedConnectOptions
import com.wansaw.netapp.ui.logoPainter
import com.wansaw.netapp.ui.NS
import com.wansaw.netapp.ui.NetspotApp
import com.wansaw.netapp.ui.T
import com.wansaw.netapp.ui.VpnPill
import java.awt.Toolkit
import java.awt.datatransfer.StringSelection
import java.io.File

fun main() = application {
    val home = System.getProperty("user.home")
    val prefs = remember { FilePrefs(File(home, ".config/netspot/settings.properties")) }
    val client = remember { HelperClient() }
    val platform = remember { Platform(isDesktop = true, prefs = prefs, host = null, client = client, appVersion = System.getProperty("netspot.version") ?: "dev") }
    LaunchedEffect(Unit) { client.poll() }

    // Auto-Connect: once per app run, when the Wi-Fi we are on is the one the user marked.
    val cs by client.state.collectAsState()
    val tried = remember { mutableSetOf<String>() }
    LaunchedEffect(cs.helperUp, cs.connected, cs.currentSsid) {
        val auto = prefs.get("auto.ssid", "")
        if (cs.helperUp && !cs.connected && auto.isNotEmpty() && cs.currentSsid == auto && tried.add(auto)) {
            client.connect(prefs.savedConnectOptions(auto))
        }
    }

    var trayOn by remember { mutableStateOf(prefs.get("sys.tray", "false") == "true") }
    var windowOpen by remember { mutableStateOf(true) }
    val canTray = isTraySupported && trayOn
    if (canTray) {
        Tray(
            icon = logoPainter(),
            tooltip = "NetSpot",
            onAction = { windowOpen = true },
            menu = {
                Item("Open NetSpot", onClick = { windowOpen = true })
                Item("Quit", onClick = ::exitApplication)
            },
        )
    }

    Window(
        onCloseRequest = { if (canTray) windowOpen = false else exitApplication() },
        visible = windowOpen,
        title = "NetSpot",
        icon = logoPainter(),
        state = rememberWindowState(size = DpSize(1060.dp, 640.dp), position = WindowPosition.Aligned(Alignment.Center)),
    ) {
        NetspotApp(
            platform,
            onCopy = { Toolkit.getDefaultToolkit().systemClipboard.setContents(StringSelection(it), null) },
            onTrayChange = { trayOn = it },
        ) { vpn ->
            Row(Modifier.fillMaxWidth().background(NS.surface).padding(horizontal = 14.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Image(logoPainter(), null, Modifier.size(22.dp))
                Spacer(Modifier.width(8.dp))
                T("NetSpot", 13, modifier = Modifier.weight(1f))
                VpnPill(onClick = vpn)
            }
        }
    }
}
