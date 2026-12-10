package com.wansaw.netapp.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextObfuscationMode
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.ChevronDown
import com.composables.icons.lucide.Eye
import com.composables.icons.lucide.EyeOff
import com.composables.icons.lucide.Lock
import com.composables.icons.lucide.Lucide
import com.wansaw.netapp.resources.Res
import com.wansaw.netapp.resources.logo
import org.jetbrains.compose.resources.painterResource

@Composable
fun NsIcon(v: ImageVector, tint: Color = NS.text2, size: Dp = 20.dp, desc: String? = null, modifier: Modifier = Modifier) {
    Image(v, desc, modifier.size(size), colorFilter = ColorFilter.tint(tint))
}

@Composable
fun T(
    text: String,
    size: Int = 14,
    color: Color = NS.text,
    weight: FontWeight = FontWeight.Normal,
    modifier: Modifier = Modifier,
    maxLines: Int = Int.MAX_VALUE,
) {
    BasicText(text, modifier, TextStyle(color = color, fontSize = size.sp, fontWeight = weight), maxLines = maxLines, overflow = TextOverflow.Ellipsis)
}

fun Modifier.tap(enabled: Boolean = true, role: Role = Role.Button, onClick: () -> Unit): Modifier = this.clickable(
    enabled = enabled, role = role, onClick = onClick,
    interactionSource = MutableInteractionSource(), indication = null,
)

@Composable
fun NsCard(modifier: Modifier = Modifier, selected: Boolean = false, pad: Dp = 18.dp, border: Color? = null, content: @Composable () -> Unit) {
    val shape = RoundedCornerShape(14.dp)
    Box(
        modifier.background(NS.surface, shape)
            .border(1.dp, border ?: if (selected) NS.accent else NS.outline, shape)
            .padding(pad),
    ) { content() }
}

@Composable
fun CardTitle(title: String, subtitle: String? = null, icon: ImageVector? = null) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        if (icon != null) NsIcon(icon, NS.accent, 20.dp)
        Column {
            T(title, 16, weight = FontWeight.SemiBold)
            if (subtitle != null) T(subtitle, 12, NS.text2)
        }
    }
}

@Composable
fun PrimaryButton(
    label: String,
    modifier: Modifier = Modifier,
    icon: ImageVector? = null,
    enabled: Boolean = true,
    busy: Boolean = false,
    pill: Boolean = false,
    danger: Boolean = false,
    onClick: () -> Unit,
) {
    val shape = RoundedCornerShape(if (pill) 50 else 12)
    val fill: Brush = if (danger) SolidColor(NS.raised) else if (pill) SolidColor(NS.accent) else NS.gradient
    val fg = if (danger) NS.error else NS.onAccent
    Box(
        modifier.height(if (pill) 52.dp else 48.dp).clip(shape)
            .background(fill, shape)
            .let { if (danger) it.border(1.dp, NS.error, shape) else it }
            .tap(enabled && !busy, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(horizontal = 24.dp)) {
            if (icon != null && !busy) NsIcon(icon, fg, 20.dp)
            T(if (busy) "PLEASE WAIT…" else label.uppercase(), 14, fg, FontWeight.Bold)
        }
        if (!enabled) Box(Modifier.matchParentSizeCompat().background(Color(0x66000000), shape))
    }
}

private fun Modifier.matchParentSizeCompat(): Modifier = this.fillMaxWidth().height(52.dp)

@Composable
fun SmallButton(label: String, filled: Boolean = false, enabled: Boolean = true, onClick: () -> Unit) {
    val shape = RoundedCornerShape(8.dp)
    Box(
        Modifier.clip(shape).background(if (filled) NS.accent else NS.raised, shape)
            .border(1.dp, if (filled) NS.accent else NS.outline, shape)
            .tap(enabled, onClick = onClick).padding(horizontal = 14.dp, vertical = 8.dp),
    ) { T(label, 12, if (filled) NS.onAccent else NS.text, FontWeight.Medium) }
}

@Composable
fun Chip(text: String, color: Color = NS.text2, dot: Boolean = false, outline: Boolean = false, icon: ImageVector? = null) {
    val shape = RoundedCornerShape(50)
    Row(
        Modifier.background(NS.raised, shape).let { if (outline) it.border(1.dp, color, shape) else it }.padding(horizontal = 10.dp, vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        if (dot) Box(Modifier.size(8.dp).background(color, CircleShape))
        if (icon != null) NsIcon(icon, color, 14.dp)
        T(text, 12, color, FontWeight.Medium)
    }
}

@Composable
fun Segmented(options: List<String>, selected: Int, onSelect: (Int) -> Unit, modifier: Modifier = Modifier) {
    val shape = RoundedCornerShape(10.dp)
    Row(modifier.background(NS.raised, shape).border(1.dp, NS.outline, shape).padding(3.dp)) {
        options.forEachIndexed { i, label ->
            val on = i == selected
            Box(
                Modifier.weight(1f).clip(RoundedCornerShape(8.dp)).background(if (on) NS.accent else Color.Transparent)
                    .tap(role = Role.RadioButton) { onSelect(i) }.padding(vertical = 9.dp, horizontal = 6.dp),
                contentAlignment = Alignment.Center,
            ) { T(label, 12, if (on) NS.onAccent else NS.text2, FontWeight.SemiBold, maxLines = 1) }
        }
    }
}

@Composable
fun SwitchRow(label: String, checked: Boolean, onChange: (Boolean) -> Unit, caption: String? = null, trailing: String? = null, enabled: Boolean = true) {
    Row(Modifier.fillMaxWidth().tap(enabled, Role.Switch) { onChange(!checked) }.padding(vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            T(label, 14)
            if (caption != null) T(caption, 12, NS.text2)
        }
        if (trailing != null) {
            T(trailing, 12, NS.text2)
            Spacer(Modifier.width(10.dp))
        }
        val x by animateDpAsState(if (checked) 18.dp else 2.dp)
        val track by animateColorAsState(if (checked) NS.accent else NS.outline)
        Box(Modifier.size(42.dp, 24.dp).background(track, CircleShape)) {
            Box(Modifier.offset(x, 2.dp).size(20.dp).background(if (checked) NS.onAccent else NS.text2, CircleShape))
        }
    }
}

@Composable
fun CheckRow(label: String, checked: Boolean, onChange: (Boolean) -> Unit, info: String? = null) {
    Row(Modifier.fillMaxWidth().tap(role = Role.Checkbox) { onChange(!checked) }.padding(vertical = 5.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(
            Modifier.size(20.dp).clip(RoundedCornerShape(5.dp)).background(if (checked) NS.accent else Color.Transparent)
                .border(1.dp, if (checked) NS.accent else NS.text2, RoundedCornerShape(5.dp)),
            contentAlignment = Alignment.Center,
        ) { if (checked) NsIcon(Lucide.Check, NS.onAccent, 14.dp) }
        Spacer(Modifier.width(10.dp))
        Column {
            T(label, 14)
            if (info != null) T(info, 12, NS.text2)
        }
    }
}

@Composable
fun Field(
    label: String,
    value: String,
    onChange: (String) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    secret: Boolean = false,
    numeric: Boolean = false,
    placeholder: String = "",
    leading: ImageVector? = null,
    error: String? = null,
) {
    var hidden by remember { mutableStateOf(true) }
    val shape = RoundedCornerShape(10.dp)
    Column(modifier) {
        T(label, 12, NS.text2, modifier = Modifier.padding(bottom = 4.dp))
        Row(
            Modifier.fillMaxWidth().background(NS.raised, shape).border(1.dp, if (error != null) NS.error else NS.outline, shape).padding(horizontal = 12.dp, vertical = 11.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (leading != null) {
                NsIcon(leading, NS.text2, 18.dp)
                Spacer(Modifier.width(10.dp))
            }
            Box(Modifier.weight(1f)) {
                if (value.isEmpty() && placeholder.isNotEmpty()) T(placeholder, 14, NS.text2)
                BasicTextField(
                    value, onChange, Modifier.fillMaxWidth(), enabled = enabled, singleLine = true,
                    textStyle = TextStyle(color = if (enabled) NS.text else NS.text2, fontSize = 14.sp),
                    cursorBrush = SolidColor(NS.accent),
                    visualTransformation = if (secret && hidden) PasswordVisualTransformation() else VisualTransformation.None,
                    keyboardOptions = KeyboardOptions(keyboardType = if (numeric) KeyboardType.Number else if (secret) KeyboardType.Password else KeyboardType.Text),
                )
            }
            if (secret) {
                Spacer(Modifier.width(8.dp))
                NsIcon(if (hidden) Lucide.Eye else Lucide.EyeOff, NS.text2, 18.dp, if (hidden) "Show password" else "Hide password", Modifier.tap { hidden = !hidden })
            } else if (!enabled && leading == null) {
                NsIcon(Lucide.Lock, NS.text2, 14.dp)
            }
        }
        if (error != null) T(error, 12, NS.error, modifier = Modifier.padding(top = 3.dp))
    }
}

@Composable
fun Dropdown(
    label: String,
    options: List<String>,
    selected: Int,
    onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier,
    leading: ImageVector? = null,
    /** Disabled options are grayed out and cannot be picked. */
    isEnabled: (Int) -> Boolean = { true },
    /** Small second line under an option (why it is unavailable, or what it does). */
    subtitle: (Int) -> String = { "" },
) {
    var open by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(10.dp)
    Column(modifier) {
        T(label, 12, NS.text2, modifier = Modifier.padding(bottom = 4.dp))
        Row(
            Modifier.fillMaxWidth().background(NS.raised, shape).border(1.dp, if (open) NS.accent else NS.outline, shape)
                .tap(role = Role.DropdownList) { open = !open }.padding(horizontal = 12.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (leading != null) {
                NsIcon(leading, NS.text2, 18.dp)
                Spacer(Modifier.width(10.dp))
            }
            T(options.getOrElse(selected) { "" }, 14, modifier = Modifier.weight(1f), maxLines = 1)
            NsIcon(Lucide.ChevronDown, NS.text2, 18.dp)
        }
        if (open) {
            Column(Modifier.fillMaxWidth().padding(top = 4.dp).background(NS.raised, shape).border(1.dp, NS.outline, shape)) {
                options.forEachIndexed { i, o ->
                    val on = isEnabled(i)
                    Column(Modifier.fillMaxWidth().tap(on, Role.Button) { onSelect(i); open = false }.padding(horizontal = 12.dp, vertical = 11.dp)) {
                        T(o, 14, if (!on) NS.outline else if (i == selected) NS.accent else NS.text)
                        val sub = subtitle(i)
                        if (sub.isNotEmpty()) T(sub, 12, if (on) NS.text2 else NS.outline)
                    }
                }
            }
        }
    }
}

@Composable
fun SignalBars(strength: Int, color: Color) {
    val level = when { strength >= 75 -> 4; strength >= 50 -> 3; strength >= 25 -> 2; strength > 0 -> 1; else -> 0 }
    Row(horizontalArrangement = Arrangement.spacedBy(2.dp), verticalAlignment = Alignment.Bottom, modifier = Modifier.height(16.dp)) {
        for (i in 1..4) Box(Modifier.width(4.dp).height((4 + i * 3).dp).background(if (i <= level) color else NS.outline, RoundedCornerShape(1.dp)))
    }
}

@Composable
fun SelectableText(text: String, size: Int = 14, color: Color = NS.text, weight: FontWeight = FontWeight.Normal) {
    SelectionContainer { T(text, size, color, weight) }
}

@Composable
fun Canvas2(modifier: Modifier, draw: androidx.compose.ui.graphics.drawscope.DrawScope.() -> Unit) = Canvas(modifier, draw)

@Composable
fun logoPainter() = painterResource(Res.drawable.logo)
