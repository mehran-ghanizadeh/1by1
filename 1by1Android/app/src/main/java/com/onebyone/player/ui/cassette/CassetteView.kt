package com.onebyone.player.ui.cassette

import com.onebyone.player.OneByOneApplication
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import com.onebyone.player.ui.theme.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableDoubleStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

/** Playback state as far as the cassette animation cares. */
enum class CassetteMotion { Playing, Paused, Stopped }

/** Label content of the expanded cassette. */
data class CassetteLabel(val line1: String, val line2: String, val cover: ImageBitmap?)

/**
 * Resolves the hash-driven cassette style (shell, label and tape colours) whenever [track] changes.
 * The cassette itself is drawn as pure vectors, so no artwork has to be decoded; the previous
 * colours stay visible until the new ones are resolved.
 */
@Composable
fun rememberCassetteResources(track: com.onebyone.player.model.TrackItem?): CassetteStyle? {
    val context = LocalContext.current.applicationContext
    var res by remember { mutableStateOf<CassetteStyle?>(null) }
    val app = context as? OneByOneApplication
    LaunchedEffect(track?.id, track?.uri) {
        val style = if (app != null) {
            withContext(Dispatchers.IO) { app.resolveCassetteStyle(track) }
        } else {
            track?.let { CassetteStyle(TrackColorHash.trackColorHash(TrackColorHash.fileNameOf(it.id) ?: it.id)) }
                ?: (res ?: CassetteStyle(null))
        }
        val cur = res
        if (cur == null || cur != style) {
            res = style
        }
    }
    return res ?: CassetteStyle(null)
}

/**
 * Reel animation clock: advances while playing, freezes on pause, resets to 0 on stop.
 * Returns the current angle in degrees (clockwise).
 */
@Composable
fun rememberReelAngle(motion: CassetteMotion): Float {
    var elapsedMs by remember { mutableDoubleStateOf(0.0) }
    LaunchedEffect(motion) {
        when (motion) {
            CassetteMotion.Stopped -> elapsedMs = 0.0
            CassetteMotion.Paused -> {}
            CassetteMotion.Playing -> {
                var last = -1L
                while (true) {
                    withFrameNanos { now ->
                        if (last >= 0L) elapsedMs += (now - last) / 1_000_000.0
                        last = now
                    }
                }
            }
        }
    }
    return CassetteModel.reelAngleDeg(elapsedMs)
}

/**
 * Draws the cassette (pure vector shell + live tape spools and rotating reels) fitted with contain
 * into the current draw area. Everything is vector geometry in the 978x636 source coordinate
 * space, so it stays crisp and anti-aliased at any size.
 */
fun DrawScope.drawCassette(
    res: CassetteStyle,
    progress: Float,
    angleDeg: Float,
    shadow: Boolean = false,
) {
    val fitted = CassetteModel.fittedCassetteRect(size.width, size.height)
    if (fitted.w <= 0f || fitted.h <= 0f) return
    val sx = fitted.w / CassetteModel.SRC_W
    val sy = fitted.h / CassetteModel.SRC_H
    drawIntoCanvas { canvas ->
        val nc = canvas.nativeCanvas
        nc.save()
        nc.translate(fitted.x, fitted.y)
        nc.scale(sx, sy)
        CassetteVector.draw(nc, res, progress, angleDeg, shadow)
        nc.restore()
    }
}

/** The cassette picture alone (mini cassette in the now-playing row). */
@Composable
fun CassetteImage(
    res: CassetteStyle,
    progress: Float,
    angleDeg: Float,
    modifier: Modifier = Modifier,
) {
    Canvas(modifier = modifier) {
        drawCassette(res, progress, angleDeg)
    }
}

/**
 * Full-width expanded cassette with the playing track's title / filename (and cover art, if any)
 * written on the cream label.
 */
@Composable
fun ExpandedCassette(
    res: CassetteStyle,
    progress: Float,
    angleDeg: Float,
    label: CassetteLabel?,
    modifier: Modifier = Modifier,
    showShadow: Boolean = true,
) {
    BoxWithConstraints(modifier = modifier.clipToBounds()) {
        val density = LocalDensity.current
        val availW = with(density) { maxWidth.toPx() }
        val availH = with(density) { maxHeight.toPx() }
        val fitted = CassetteModel.fittedCassetteRect(availW, availH)
        Canvas(modifier = Modifier.fillMaxSize()) {
            drawCassette(res, progress, angleDeg, shadow = showShadow)
        }
        if (label != null && fitted.w > 0f) {
            val ink = Color(0xFF1E1B2E)
            val cover = label.cover
            val hasCover = cover != null
            if (cover != null) {
                val cr = CassetteModel.labelCoverRect(fitted)
                val radiusPx = CassetteModel.labelCoverRadiusPx(fitted.h)
                val shape = RoundedCornerShape(with(density) { radiusPx.toDp() })
                Box(
                    modifier = Modifier
                        .offset { IntOffset(cr.x.roundToInt(), cr.y.roundToInt()) }
                        .size(with(density) { cr.w.toDp() }, with(density) { cr.h.toDp() })
                        .clip(shape)
                        .border(1.dp, Color(0xFF704359).copy(alpha = 0.45f), shape),
                ) {
                    Image(
                        bitmap = cover,
                        contentDescription = null,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.fillMaxSize(),
                    )
                }
            }
            listOf(label.line1, label.line2).forEachIndexed { ix, text ->
                if (text.isBlank()) return@forEachIndexed
                val r = CassetteModel.labelLineRectFor(fitted, ix, hasCover)
                val fontPx = CassetteModel.labelFontPx(fitted.h, ix)
                Box(
                    modifier = Modifier
                        .offset { IntOffset(r.x.roundToInt(), r.y.roundToInt()) }
                        .size(with(density) { r.w.toDp() }, with(density) { r.h.toDp() }),
                    contentAlignment = if (hasCover) Alignment.BottomStart else Alignment.BottomCenter,
                ) {
                    Text(
                        text = text,
                        color = ink.copy(alpha = if (ix == 0) 0.90f else 0.78f),
                        fontSize = with(density) { fontPx.toSp() },
                        lineHeight = with(density) { (fontPx * 1.25f).toSp() },
                        fontWeight = if (ix == 0) FontWeight.Bold else FontWeight.Normal,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        textAlign = if (hasCover) TextAlign.Start else TextAlign.Center,
                    )
                }
            }
        }
    }
}

