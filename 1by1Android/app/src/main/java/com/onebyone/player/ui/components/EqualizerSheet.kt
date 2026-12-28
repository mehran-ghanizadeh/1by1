package com.onebyone.player.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import com.onebyone.player.ui.theme.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import com.onebyone.player.audio.EqConstants
import com.onebyone.player.ui.theme.LocalOneByOnePalette
import java.util.Locale
import kotlin.math.roundToInt

/**
 * Equalizer panel laid out exactly like 1by1Rust render_eq_panel():
 * floating bordered panel anchored above the transport area, transparent click-outside scrim,
 * header = "Equalizer" + pill switch + preset dropdown + reset icon + close icon,
 * dB scale (+12 / 0 / -12) + 10 vertical bands, then Speed and Pitch rows.
 */
@Composable
fun EqualizerSheet(
    eqEnabled: Boolean,
    eqGains: List<Float>,
    speed: Float,
    pitch: Float,
    onToggleEq: (Boolean) -> Unit,
    onBandChange: (Int, Float) -> Unit,
    onSelectPreset: (String) -> Unit,
    onResetEq: () -> Unit,
    onSpeedChange: (Float) -> Unit,
    onPitchChange: (Float) -> Unit,
    onSpeedPitchChangeFinished: () -> Unit = {},
    onResetSpeedPitch: () -> Unit,
    onDismiss: () -> Unit,
    bottomInset: Dp = 100.dp,
) {
    val palette = LocalOneByOnePalette.current
    var presetMenuOpen by remember { mutableStateOf(false) }

    val gainsArray = remember(eqGains) {
        FloatArray(EqConstants.BAND_COUNT) { i -> eqGains.getOrElse(i) { 0f } }
    }
    val currentPreset = remember(gainsArray) { EqConstants.presetForGains(gainsArray) }
    val dim = if (eqEnabled) 1f else 0.45f

    Box(modifier = Modifier.fillMaxSize()) {
        // click-outside scrim: closes the panel (and its preset menu) without touching any setting
        Box(
            modifier = Modifier
                .fillMaxSize()
                .flatClickable {
                    presetMenuOpen = false
                    onDismiss()
                },
        )

        Box(
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .fillMaxWidth()
                .padding(start = 6.dp, end = 6.dp, bottom = bottomInset),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .floatingShadow(10.dp)
                    .clip(RoundedCornerShape(10.dp))
                    .background(palette.bg)
                    .border(1.dp, palette.subtle, RoundedCornerShape(10.dp))
                    .flatClickable { presetMenuOpen = false }
                    .padding(12.dp),
            ) {
                // ---------- header ----------
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        text = "Equalizer",
                        color = palette.fg,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        softWrap = false,
                        modifier = Modifier.padding(end = 2.dp),
                    )
                    // pill switch: 2 x 1.125 rem, thumb 0.875 rem
                    Box(
                        modifier = Modifier
                            .size(width = 32.dp, height = 18.dp)
                            .clip(CircleShape)
                            .background(if (eqEnabled) palette.accent else palette.subtle)
                            .flatClickable { onToggleEq(!eqEnabled) },
                    ) {
                        Box(
                            modifier = Modifier
                                .align(if (eqEnabled) Alignment.CenterEnd else Alignment.CenterStart)
                                .padding(horizontal = 2.dp)
                                .size(14.dp)
                                .clip(CircleShape)
                                .background(if (eqEnabled) palette.bg else palette.fg),
                        )
                    }
                    Spacer(Modifier.weight(1f))
                    // preset dropdown + Reset + Close, grouped flush against the far right edge
                    Row(
                        modifier = Modifier
                            .widthIn(min = 40.dp, max = 144.dp)
                            .height(26.dp)
                            .clip(RoundedCornerShape(4.dp))
                            .border(1.dp, if (presetMenuOpen) palette.accent else palette.subtle, RoundedCornerShape(4.dp))
                            .flatClickable { presetMenuOpen = !presetMenuOpen }
                            .padding(start = 8.dp, end = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            text = currentPreset,
                            color = palette.fg,
                            fontSize = 12.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f, fill = false),
                        )
                        WinIcon(WinIcons.ChevronDown, palette.fg, 12.dp)
                    }
                    WinSmallIconButton(WinIcons.Reset, "Reset", iconSize = 13.dp, onClick = {
                        presetMenuOpen = false
                        onResetEq()
                        onResetSpeedPitch()
                    })
                    WinSmallIconButton(WinIcons.Close, "Close", iconSize = 11.dp, onClick = {
                        presetMenuOpen = false
                        onDismiss()
                    })
                }

                Spacer(Modifier.height(8.dp))

                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .weight(1f, fill = false)
                        .verticalScroll(rememberScrollState()),
                ) {
                    // ---------- dB scale + bands ----------
                    Row(modifier = Modifier.fillMaxWidth()) {
                        Column(modifier = Modifier.width(24.dp).padding(end = 4.dp)) {
                            Spacer(Modifier.height(15.dp))
                            Column(
                                modifier = Modifier.fillMaxWidth().height(140.dp),
                                verticalArrangement = Arrangement.SpaceBetween,
                                horizontalAlignment = Alignment.End,
                            ) {
                                Text("+12", color = palette.fg.copy(alpha = 0.4f), fontSize = 9.sp)
                                Text("0", color = palette.fg.copy(alpha = 0.4f), fontSize = 9.sp)
                                Text("-12", color = palette.fg.copy(alpha = 0.4f), fontSize = 9.sp)
                            }
                        }
                        Row(
                            modifier = Modifier.weight(1f).alpha(dim),
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            for (b in 0 until EqConstants.BAND_COUNT) {
                                val g = eqGains.getOrElse(b) { 0f }
                                val readout = if (g.absoluteRoundZero()) "0" else {
                                    val v = g.roundToInt()
                                    if (v > 0) "+$v" else "$v"
                                }
                                Column(
                                    modifier = Modifier.weight(1f),
                                    horizontalAlignment = Alignment.CenterHorizontally,
                                ) {
                                    Box(Modifier.height(15.dp), contentAlignment = Alignment.Center) {
                                        Text(readout, color = palette.accent, fontSize = 9.5.sp, maxLines = 1)
                                    }
                                    VerticalEqSlider(
                                        value = g,
                                        onValueChange = { onBandChange(b, it) },
                                        activeColor = palette.accent,
                                        inactiveColor = palette.subtle,
                                        thumbColor = palette.accent,
                                        enabled = eqEnabled,
                                        modifier = Modifier.fillMaxWidth().height(140.dp),
                                    )
                                    Box(Modifier.height(16.dp), contentAlignment = Alignment.Center) {
                                        Text(
                                            EqConstants.BAND_LABELS[b],
                                            color = palette.fg.copy(alpha = 0.8f),
                                            fontSize = 10.sp,
                                            maxLines = 1,
                                        )
                                    }
                                }
                            }
                        }
                    }

                    Spacer(Modifier.height(8.dp))

                    // ---------- Speed & Pitch ----------
                    EqHorizontalRow(
                        label = "Speed",
                        value = speed,
                        range = 0.5f..2.0f,
                        readout = String.format(Locale.US, "%.2fx", speed),
                        onChange = onSpeedChange,
                        onChangeFinished = onSpeedPitchChangeFinished,
                    )
                    Spacer(Modifier.height(6.dp))
                    EqHorizontalRow(
                        label = "Pitch",
                        value = pitch,
                        range = 0.5f..2.0f,
                        readout = String.format(Locale.US, "%.2fx", pitch),
                        onChange = onPitchChange,
                        onChangeFinished = onSpeedPitchChangeFinished,
                    )
                }
            }

            // ---------- preset menu: directly under the trigger, right edges aligned ----------
            if (presetMenuOpen) {
                Column(
                    modifier = Modifier
                        .align(Alignment.TopEnd)
                        .zIndex(10f)
                        .padding(top = 42.dp, end = 12.dp + 28.dp + 6.dp + 28.dp + 6.dp)
                        .width(144.dp)
                        .floatingShadow(6.dp)
                        .clip(RoundedCornerShape(6.dp))
                        .background(palette.bg)
                        .border(1.dp, palette.subtle, RoundedCornerShape(6.dp))
                        .padding(4.dp),
                ) {
                    EqConstants.PRESETS.forEach { preset ->
                        val selected = preset.name == currentPreset
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .height(24.dp)
                                .clip(RoundedCornerShape(4.dp))
                                .background(if (selected) palette.accent.copy(alpha = 0.18f) else palette.bg.copy(alpha = 0f))
                                .flatClickable {
                                    presetMenuOpen = false
                                    onSelectPreset(preset.name)
                                }
                                .padding(horizontal = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Box(
                                modifier = Modifier
                                    .size(8.dp)
                                    .clip(CircleShape)
                                    .then(if (selected) Modifier.background(palette.accent) else Modifier),
                            )
                            Text(
                                text = preset.name,
                                color = if (selected) palette.accent else palette.fg,
                                fontSize = 12.sp,
                                maxLines = 1,
                            )
                        }
                    }
                }
            }
        }
    }
}

private fun Float.absoluteRoundZero(): Boolean = kotlin.math.abs(this) < 0.05f

@Composable
private fun EqHorizontalRow(
    label: String,
    value: Float,
    range: ClosedFloatingPointRange<Float>,
    readout: String,
    onChange: (Float) -> Unit,
    onChangeFinished: () -> Unit = {},
) {
    val palette = LocalOneByOnePalette.current
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(label, color = palette.fg.copy(alpha = 0.75f), fontSize = 11.5.sp, modifier = Modifier.width(42.dp))
        OneByOneSlider(
            value = value,
            onValueChange = onChange,
            onValueChangeFinished = onChangeFinished,
            valueRange = range,
            activeColor = palette.accent,
            inactiveColor = palette.subtle,
            modifier = Modifier.weight(1f),
            touchHeight = 22.dp,
        )
        Text(
            readout,
            color = palette.fg.copy(alpha = 0.85f),
            fontSize = 11.5.sp,
            textAlign = TextAlign.Start,
            maxLines = 1,
            modifier = Modifier.width(52.dp),
        )
    }
}
