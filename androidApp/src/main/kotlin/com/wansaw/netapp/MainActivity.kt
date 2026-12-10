package com.wansaw.netapp

import android.Manifest
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.ui.Modifier
import com.wansaw.netapp.ui.NetspotApp as UiApp

class MainActivity : ComponentActivity() {
    private val askPermissions = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { }

    /** Only https links are opened. */
    private fun openUrl(url: String) {
        if (!url.startsWith("https://")) return
        runCatching { startActivity(Intent(Intent.ACTION_VIEW, android.net.Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        val app = application as NetspotApp
        val needed = buildList {
            if (Build.VERSION.SDK_INT >= 33) { add(Manifest.permission.NEARBY_WIFI_DEVICES); add(Manifest.permission.POST_NOTIFICATIONS) }
            else add(Manifest.permission.ACCESS_FINE_LOCATION)
        }
        val platform = Platform(isDesktop = false, prefs = app.prefs, host = app.host, client = null, appVersion = packageManager.getPackageInfo(packageName, 0).versionName ?: "", openUrl = ::openUrl)
        setContent {
            // Ask when the app opens so the system dialog never interrupts Start Hotspot.
            androidx.compose.runtime.LaunchedEffect(Unit) { askPermissions.launch(needed.toTypedArray()) }
            androidx.compose.foundation.layout.Box(Modifier.fillMaxSize().safeDrawingPadding()) {
                UiApp(platform, onCopy = {
                    (getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager).setPrimaryClip(ClipData.newPlainText("NetSpot", it))
                })
            }
        }
    }
}
