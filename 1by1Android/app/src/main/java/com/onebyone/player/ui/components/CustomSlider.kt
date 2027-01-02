package com.onebyone.player.ui.components

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlin.math.abs

/**
 * Horizontal slider identical to 1by1Rust slider()/slider_lane():
 * - track 0.25 rem (4 dp) tall, rounded, subtle colour, accent fill from the left
 * - round accent thumb 0.75 rem (12 dp) diameter, no ring
 * - lane inset by the thumb radius so the thumb edge is flush with the slider edges at 0 % / 100 %
 */
@Composable
fun OneByOneSlider(
    value: Float,
    onValueChange: (Float) -> Unit,
    modifier: Modifier = Modifier,
    valueRange: ClosedFloatingPointRange<Float> = 0f..1f,
    activeColor: Color,
    inactiveColor: Color,
    thumbColor: Color = activeColor,
    trackHeight: Dp = 4.dp,
    thumbRadius: Dp = 6.dp,
    touchHeight: Dp = 24.dp,
    enabled: Boolean = true,
    onValueChangeFinished: (() -> Unit)? = null,
) {
    val span = (valueRange.endInclusive - valueRange.start).coerceAtLeast(1e-6f)
    val fraction = com.onebyone.player.model.SafeAudio.clampProgress((value - valueRange.start) / span)
    val latestOnChange by rememberUpdatedState(onValueChange)
    val latestOnFinished by rememberUpdatedState(onValueChangeFinished)

    Canvas(
        modifier = modifier
            .fillMaxWidth()
            .height(touchHeight)
            .pointerInput(valueRange, enabled) {
                if (!enabled) return@pointerInput
                // One gesture handler for taps and drags. The down event is claimed right away, so an
                // ancestor (e.g. the vertical scroll of the equalizer panel) can never steal the pointer
                // and cancel a horizontal drag. The thumb follows the finger from the press until release.
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    down.consume()
                    fun emit(x: Float) {
                        val r = thumbRadius.toPx()
                        val usable = (size.width - 2f * r).coerceAtLeast(1f)
                        val f = ((x - r) / usable).coerceIn(0f, 1f)
                        latestOnChange(valueRange.start + f * span)
                    }
                    emit(down.position.x)
                    val pointerId = down.id
                    while (true) {
                        val event = awaitPointerEvent()
                        val change = event.changes.firstOrNull { it.id == pointerId } ?: break
                        if (!change.pressed) {
                            change.consume()
                            break
                        }
                        if (change.positionChanged()) emit(change.position.x)
                        change.consume()
                    }
                    latestOnFinished?.invoke()
                }
            },
    ) {
        val r = thumbRadius.toPx()
        val cy = size.height / 2f
        val startX = r
        val endX = (size.width - r).coerceAtLeast(r)
        val thumbX = startX + (endX - startX) * fraction
        val h = trackHeight.toPx()
        val radius = CornerRadius(h / 2f, h / 2f)

        drawRoundRect(
            color = inactiveColor,
            topLeft = Offset(startX, cy - h / 2f),
            size = Size((endX - startX).coerceAtLeast(0f), h),
            cornerRadius = radius,
        )
        if (thumbX > startX) {
            drawRoundRect(
                color = activeColor,
                topLeft = Offset(startX, cy - h / 2f),
                size = Size(thumbX - startX, h),
                cornerRadius = radius,
            )
        }
        drawCircle(color = thumbColor, radius = r, center = Offset(thumbX, cy))
    }
}

/**
 * Vertical band slider identical to 1by1Rust render_eq_panel bands:
 * - full-width 0 dB centre line (0.0625 rem) in subtle
 * - 0.25 rem wide rounded track in subtle
 * - accent fill from the centre to the handle
 * - round accent handle 0.75 rem, centred on the value (may overhang the track ends slightly)
 */
@Composable
fun VerticalEqSlider(
    value: Float,
    onValueChange: (Float) -> Unit,
    modifier: Modifier = Modifier,
    valueRange: ClosedFloatingPointRange<Float> = -12f..12f,
    activeColor: Color,
    inactiveColor: Color,
    thumbColor: Color = activeColor,
    enabled: Boolean = true,
) {
    val span = (valueRange.endInclusive - valueRange.start).coerceAtLeast(1e-6f)
    val fraction = com.onebyone.player.model.SafeAudio.clampProgress((value - valueRange.start) / span)
    val latestOnChange by rememberUpdatedState(onValueChange)

    Canvas(
        modifier = modifier
            .pointerInput(enabled, valueRange) {
                if (!enabled) return@pointerInput
                detectTapGestures { offset ->
                    val f = (1f - offset.y / size.height.toFloat()).coerceIn(0f, 1f)
                    latestOnChange(valueRange.start + f * span)
                }
            }
            .pointerInput(enabled, valueRange) {
                if (!enabled) return@pointerInput
                detectVerticalDragGestures { change, _ ->
                    change.consume()
                    val f = (1f - change.position.y / size.height.toFloat()).coerceIn(0f, 1f)
                    latestOnChange(valueRange.start + f * span)
                }
            },
    ) {
        val cx = size.width / 2f
        val h = size.height
        val thumbY = h * (1f - fraction)
        val centerY = h / 2f
        val trackW = 4.dp.toPx()
        val r = 6.dp.toPx()

        // 0 dB centre line across the whole band column
        drawRect(
            color = inactiveColor,
            topLeft = Offset(0f, centerY - 0.5.dp.toPx()),
            size = Size(size.width, 1.dp.toPx()),
        )
        // track
        drawRoundRect(
            color = inactiveColor,
            topLeft = Offset(cx - trackW / 2f, 0f),
            size = Size(trackW, h),
            cornerRadius = CornerRadius(trackW / 2f, trackW / 2f),
        )
        // fill from centre to handle
        if (abs(thumbY - centerY) > 0.5f) {
            drawRect(
                color = activeColor,
                topLeft = Offset(cx - trackW / 2f, minOf(thumbY, centerY)),
                size = Size(trackW, abs(thumbY - centerY)),
            )
        }
        drawCircle(color = thumbColor, radius = r, center = Offset(cx, thumbY))
    }
}
