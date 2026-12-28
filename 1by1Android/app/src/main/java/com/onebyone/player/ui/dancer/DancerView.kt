package com.onebyone.player.ui.dancer

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableDoubleStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.onebyone.player.ui.theme.LocalOneByOnePalette
import com.onebyone.player.ui.theme.Text
import kotlin.math.roundToInt
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import com.onebyone.player.ui.cassette.CassetteMotion
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Lazily loads only the currently selected dancer's 30 frames on Dispatchers.IO.
 */
@Composable
fun rememberDancerFrames(dancerId: String): List<ImageBitmap> {
    val context = LocalContext.current.applicationContext
    val safeId = DancerCatalog.sanitize(dancerId)
    var frames by remember(safeId) { mutableStateOf<List<ImageBitmap>>(emptyList()) }
    LaunchedEffect(safeId) {
        frames = withContext(Dispatchers.IO) {
            DancerBitmapCache.loadFrames(context, safeId)
        }
    }
    return frames
}

/**
 * Lazily loads the small 96x89 preview bitmap for Settings -> Display on Dispatchers.IO.
 */
@Composable
fun rememberDancerPreview(dancerId: String): ImageBitmap? {
    val context = LocalContext.current.applicationContext
    val safeId = DancerCatalog.sanitize(dancerId)
    var preview by remember(safeId) { mutableStateOf<ImageBitmap?>(null) }
    LaunchedEffect(safeId) {
        preview = if (DancerCatalog.isDancer(safeId)) {
            withContext(Dispatchers.IO) {
                DancerBitmapCache.loadPreview(context, safeId)
            }
        } else {
            null
        }
    }
    return preview
}

/**
 * Frame clock for the 30-frame dancer loop:
 * - advances at BASE_FPS * playbackSpeed while Playing
 * - freezes on the current frame while Paused
 * - resets to frame 0 when Stopped
 */
@Composable
fun rememberDancerFrameIndex(
    motion: CassetteMotion,
    playbackSpeed: Float,
): Int {
    var phase by remember { mutableDoubleStateOf(0.0) }
    val currentSpeed by rememberUpdatedState(playbackSpeed)
    LaunchedEffect(motion) {
        when (motion) {
            CassetteMotion.Stopped -> phase = 0.0
            CassetteMotion.Paused -> {}
            CassetteMotion.Playing -> {
                var last = -1L
                while (true) {
                    withFrameNanos { now ->
                        if (last >= 0L) {
                            val dtSec = (now - last) / 1_000_000_000.0
                            phase = DancerCatalog.advanceFramePhase(
                                currentPhase = phase,
                                dtSeconds = dtSec,
                                playbackSpeed = currentSpeed,
                                isPlaying = true,
                                isStopped = false,
                            )
                        }
                        last = now
                    }
                }
            }
        }
    }
    return DancerCatalog.frameIndexForPhase(phase)
}

/**
 * Animated dancer stage for the expanded view and lockscreen.
 *
 * The 576x532 frame is contain-fitted and BOTTOM aligned (see [DancerStageLayout]), so the
 * character's feet (baseline y = 512) rest right above the bottom of the stage, directly above the
 * track seek slider. A soft elliptical contact shadow is drawn under the feet, similar to the soft
 * drop shadow of the cassette.
 */
@Composable
fun ExpandedDancer(
    dancerId: String,
    motion: CassetteMotion,
    playbackSpeed: Float,
    modifier: Modifier = Modifier,
    showShadow: Boolean = true,
) {
    val safeId = DancerCatalog.sanitize(dancerId)
    val frames = rememberDancerFrames(safeId)
    val preview = rememberDancerPreview(safeId)
    val frameIndex = rememberDancerFrameIndex(motion, playbackSpeed)
    val bitmap = frames.getOrNull(frameIndex) ?: frames.firstOrNull() ?: preview
    BoxWithConstraints(modifier = modifier.clipToBounds()) {
        val density = LocalDensity.current
        val availW = with(density) { maxWidth.toPx() }
        val availH = with(density) { maxHeight.toPx() }
        val rect = DancerStageLayout.fittedBottomRect(availW, availH, safeId)
        if (showShadow && rect.w > 0f && rect.h > 0f) {
            Canvas(modifier = Modifier.fillMaxSize()) {
                drawDancerContactShadow(rect)
            }
        }
        if (bitmap != null && rect.w > 0f && rect.h > 0f) {
            Image(
                bitmap = bitmap,
                contentDescription = DancerCatalog.optionFor(safeId).displayName,
                contentScale = ContentScale.FillBounds,
                filterQuality = FilterQuality.High,
                modifier = Modifier
                    .offset { IntOffset(rect.x.roundToInt(), rect.y.roundToInt()) }
                    .size(with(density) { rect.w.toDp() }, with(density) { rect.h.toDp() }),
            )
        }
    }
}

/**
 * Soft neutral ground / contact shadow: a radial gradient ellipse centred just under the feet
 * baseline, fading smoothly to transparent (same soft neutral look as the cassette drop shadow).
 */
fun androidx.compose.ui.graphics.drawscope.DrawScope.drawDancerContactShadow(rect: DancerStageLayout.Rect) {
    val sh = DancerStageLayout.shadowFor(rect)
    if (sh.rx <= 0f || sh.ry <= 0f) return
    val center = Offset(sh.cx, sh.cy)
    val brush = Brush.radialGradient(
        colorStops = arrayOf(
            0f to Color.Black.copy(alpha = 0.34f),
            0.45f to Color.Black.copy(alpha = 0.20f),
            0.75f to Color.Black.copy(alpha = 0.08f),
            1f to Color.Transparent,
        ),
        center = center,
        radius = sh.rx,
    )
    scale(scaleX = 1f, scaleY = sh.ry / sh.rx, pivot = center) {
        drawCircle(brush = brush, radius = sh.rx, center = center)
    }
}

/**
 * Track title / artist shown at the top of the dancer stage (dancer animations only), so the
 * vertical order is: title -> dancer -> seek slider -> transport buttons.
 */
@Composable
fun DancerTrackTitle(
    title: String,
    subtitle: String,
    modifier: Modifier = Modifier,
) {
    val palette = LocalOneByOnePalette.current
    Column(
        modifier = modifier
            .fillMaxWidth()
            // Keep clear of the orientation-lock button in the top-right corner.
            .padding(start = 40.dp, end = 40.dp, top = 4.dp, bottom = 2.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(
            text = title,
            color = palette.fg,
            fontSize = 15.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
        )
        if (subtitle.isNotBlank()) {
            Text(
                text = subtitle,
                color = palette.fg.copy(alpha = 0.65f),
                fontSize = 12.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                textAlign = TextAlign.Center,
            )
        }
    }
}
