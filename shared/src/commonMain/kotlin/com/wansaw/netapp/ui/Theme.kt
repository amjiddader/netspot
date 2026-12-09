package com.wansaw.netapp.ui

import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color

object NS {
    val bg = Color(0xFF11141B)
    val surface = Color(0xFF1C2126)
    val raised = Color(0xFF222A30)
    val outline = Color(0xFF2D3A42)
    val text = Color(0xFFF1F5F9)
    val text2 = Color(0xFF94A3B8)
    val accent = Color(0xFF19D8F9)
    val accentEnd = Color(0xFF48B8F6)
    val accentSoft = Color(0xFF4EE4F0)
    val vpn = Color(0xFFFA3796)
    val success = Color(0xFF40B96B)
    val error = Color(0xFFEF4444)
    val onAccent = Color(0xFF0B1217)
    val gradient get() = Brush.horizontalGradient(listOf(accentSoft, accentEnd))
    val brand get() = Brush.horizontalGradient(listOf(accent, vpn))
}
