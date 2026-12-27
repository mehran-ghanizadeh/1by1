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
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.roundToInt

/** Playback state as far as the cassette animation cares. */
enum class CassetteMotion { Playing, Paused, Stopped }

/** Label content of the expanded cassette. */
data class CassetteLabel(val line1: String, val line2: String, val cover: ImageBitmap?)

/** Loaded artwork + the shell tinted for the current track. */
class CassetteResources(val art: CassetteArt, val shell: ImageBitmap, val hue: Float?, val shellColor: CassetteShellColor = CassetteShellColor.Slate)

/**
 * Loads the static cassette art once and re-tints the single shell whenever [trackKey] changes
 * (new random hue, at least 40 degrees from the previous one). All decoding / tinting runs off
 * the main thread; the previous colour stays visible until the new one is ready.
 */
@Composable
fun rememberCassetteResources(track: com.onebyone.player.model.TrackItem?, shellPreference: String = "Random"): CassetteResources? {
    val context = LocalContext.current.applicationContext
    var art by remember { mutableStateOf<CassetteArt?>(null) }
    var res by remember { mutableStateOf<CassetteResources?>(null) }
    val app = context as? OneByOneApplication
    val tracker = remember { CassetteHueTracker() }
    val shellTracker = remember { CassetteShellTracker() }
    LaunchedEffect(Unit) {
        art = withContext(Dispatchers.Default) {
            CassetteArt.getOrLoad(context)?.also { it.shadowBitmap() }
        }
    }
    val loadedArt = art
    LaunchedEffect(loadedArt, track?.id, track?.uri, shellPreference) {
        val (hue, color) = if (app != null) {
            withContext(Dispatchers.IO) { app.resolveCassetteStyle(track, shellPreference) }
        } else {
            shellTracker.setPreference(shellPreference)
            tracker.syncTrack(track?.id)
            shellTracker.syncTrack(track?.id)
            tracker.hue to shellTracker.shell
        }
        val a = loadedArt ?: return@LaunchedEffect
        val cur = res
        if (cur == null || cur.hue != hue || cur.shellColor != color) {
            val bmp = withContext(Dispatchers.Default) { a.tintedShell(hue, color).asImageBitmap() }
            res = CassetteResources(a, bmp, hue, color)
        }
    }
    return res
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

// ---------------------------------------------------------------------------------------------
// Tape look: concentric ridges (period 8.4 source px) between light (180,125,65) and dark
// (120,78,30) brown, plus a vertical shading that darkens the top and bottom of the window.
// ---------------------------------------------------------------------------------------------

private val tapeBrush: Brush by lazy {
    val rMax = CassetteModel.SPOOL_R_MAX
    val n = 240
    val stops = Array(n + 1) { i ->
        val d = rMax * i / n
        val s = 0.5f + 0.5f * cos(d / 8.4f * 2f * PI.toFloat())
        val light = floatArrayOf(180f, 125f, 65f)
        val dark = floatArrayOf(120f, 78f, 30f)
        val c = FloatArray(3) { k -> dark[k] + (light[k] - dark[k]) * s }
        (d / rMax) to Color(c[0] / 255f, c[1] / 255f, c[2] / 255f, 1f)
    }
    Brush.radialGradient(colorStops = stops, center = Offset.Zero, radius = rMax)
}

private val windowShadeBrush: Brush by lazy {
    // shade(t) = 1 - 0.38*clamp((0.18-t)/0.18) - 0.42*clamp((t-0.82)/0.18); drawn as black with alpha 1-shade.
    val n = 32
    val stops = Array(n + 1) { i ->
        val t = i / n.toFloat()
        val shade = 1f - 0.38f * ((0.18f - t) / 0.18f).coerceIn(0f, 1f) - 0.42f * ((t - 0.82f) / 0.18f).coerceIn(0f, 1f)
        t to Color.Black.copy(alpha = (1f - shade).coerceIn(0f, 1f))
    }
    Brush.verticalGradient(colorStops = stops, startY = CassetteModel.WIN[1], endY = CassetteModel.WIN[3])
}

/**
 * Draws the cassette (static tinted shell + live overlay: progress-driven tape spools and the
 * rotating white reels) fitted with contain into the current draw area. Everything is drawn as
 * vectors / filtered bitmaps in source coordinates, so it is anti-aliased at any size.
 */
fun DrawScope.drawCassette(
    res: CassetteResources,
    progress: Float,
    angleDeg: Float,
    shadow: Boolean = false,
) {
    val fitted = CassetteModel.fittedCassetteRect(size.width, size.height)
    if (fitted.w <= 0f || fitted.h <= 0f) return
    if (shadow) drawCassetteShadow(res, fitted)
    val sx = fitted.w / CassetteModel.SRC_W
    val sy = fitted.h / CassetteModel.SRC_H
    withTransform({
        translate(fitted.x, fitted.y)
        scale(sx, sy, pivot = Offset.Zero)
    }) {
        val shell = res.shell
        drawImage(
            image = shell,
            srcOffset = IntOffset.Zero,
            srcSize = IntSize(shell.width, shell.height),
            dstOffset = IntOffset.Zero,
            dstSize = IntSize(CassetteModel.SRC_W.roundToInt(), CassetteModel.SRC_H.roundToInt()),
            filterQuality = FilterQuality.High,
        )
        drawOverlay(res, progress, angleDeg)
    }
}


/**
 * Soft drop shadow behind the cassette (expanded view only), following its silhouette and offset
 * downwards, exactly like 1by1Rust render_expanded_cassette().
 */
private fun DrawScope.drawCassetteShadow(res: CassetteResources, fitted: CRect) {
    val shadow = res.art.shadowImage()
    val padX = fitted.w * CassetteArt.SHADOW_PAD / CassetteModel.SRC_W
    val padY = fitted.h * CassetteArt.SHADOW_PAD / CassetteModel.SRC_H
    drawImage(
        image = shadow,
        srcOffset = IntOffset.Zero,
        srcSize = IntSize(shadow.width, shadow.height),
        dstOffset = IntOffset((fitted.x - padX).roundToInt(), (fitted.y - padY).roundToInt()),
        dstSize = IntSize((fitted.w + 2f * padX).roundToInt(), (fitted.h + 2f * padY).roundToInt()),
        filterQuality = FilterQuality.High,
    )
}
private fun DrawScope.drawOverlay(res: CassetteResources, progress: Float, angleDeg: Float) {
    val win = CassetteModel.WIN
    val (rl, rr) = CassetteModel.spoolRadii(progress)
    val windowPath = Path().apply {
        addRoundRect(
            RoundRect(
                left = win[0], top = win[1], right = win[2], bottom = win[3],
                cornerRadius = CornerRadius(CassetteModel.WIN_RADIUS, CassetteModel.WIN_RADIUS),
            ),
        )
    }
    // Wound tape rolls, clipped to the window interior. The gap between them stays transparent.
    clipPath(windowPath) {
        val (lx, ly) = CassetteModel.REEL_LEFT
        val (rx, ry) = CassetteModel.REEL_RIGHT
        withTransform({ translate(lx, ly) }) {
            drawCircle(brush = tapeBrush, radius = rl, center = Offset.Zero)
        }
        withTransform({ translate(rx, ry) }) {
            drawCircle(brush = tapeBrush, radius = rr, center = Offset.Zero)
        }
        drawRect(
            brush = windowShadeBrush,
            topLeft = Offset(win[0], win[1]),
            size = Size(win[2] - win[0], win[3] - win[1]),
            blendMode = BlendMode.SrcAtop,
        )
    }
    // Rotating reels (sprites already masked to the reel disk).
    drawReel(res.art.reelLeftImage, CassetteArt.REEL_LEFT_ORIGIN, CassetteModel.REEL_LEFT, angleDeg)
    drawReel(res.art.reelRightImage, CassetteArt.REEL_RIGHT_ORIGIN, CassetteModel.REEL_RIGHT, angleDeg)
}

private fun DrawScope.drawReel(img: ImageBitmap, origin: Pair<Float, Float>, center: Pair<Float, Float>, angleDeg: Float) {
    rotate(degrees = angleDeg, pivot = Offset(center.first, center.second)) {
        drawImage(
            image = img,
            srcOffset = IntOffset.Zero,
            srcSize = IntSize(img.width, img.height),
            dstOffset = IntOffset(origin.first.roundToInt(), origin.second.roundToInt()),
            dstSize = IntSize(img.width, img.height),
            filterQuality = FilterQuality.High,
        )
    }
}

/** The cassette picture alone (mini cassette in the now-playing row). */
@Composable
fun CassetteImage(
    res: CassetteResources,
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
    res: CassetteResources,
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

