package com.onebyone.player.ui.components

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import com.onebyone.player.ui.theme.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import com.onebyone.player.model.FolderItem
import com.onebyone.player.model.TrackItem
import com.onebyone.player.ui.theme.LocalOneByOnePalette
import kotlinx.coroutines.launch
import java.util.Locale
import kotlin.math.roundToInt

/**
 * Pure helper functions for Fast Scroller bubble labels and track-to-thumb alignment math.
 */
object FastScrollerHelpers {
    const val MIN_ITEMS_TO_SHOW = 20

    fun leadingLabel(name: String): String {
        val trimmed = name.trim()
        if (trimmed.isEmpty()) return "#"
        val first = trimmed.firstOrNull { ch ->
            ch.isLetterOrDigit()
        } ?: return "#"
        return when {
            first.isDigit() -> "#"
            first in 'a'..'z' -> first.uppercaseChar().toString()
            first in 'A'..'Z' -> first.toString()
            else -> first.toString().uppercase(Locale.ROOT)
        }
    }

    fun bubbleText(
        itemIndex: Int,
        folders: List<FolderItem>,
        tracks: List<TrackItem>,
    ): String {
        if (itemIndex < folders.size) {
            val folder = folders.getOrNull(itemIndex) ?: return ""
            return leadingLabel(folder.name)
        }
        val trackIdx = (itemIndex - folders.size).coerceIn(0, (tracks.size - 1).coerceAtLeast(0))
        val track = tracks.getOrNull(trackIdx) ?: return ""
        val letter = leadingLabel(track.displayName)
        return "$letter · ${trackIdx + 1}"
    }

    /**
     * Computes vertical pixel offset for the draggable handle within the track rail so that:
     * - fraction == 0f -> 0 (handle top aligns with rail top)
     * - fraction == 1f -> trackHeightPx - thumbHeightPx (handle bottom aligns with rail bottom)
     */
    fun computeThumbOffsetPx(
        fraction: Float,
        trackHeightPx: Int,
        thumbHeightPx: Float,
    ): Int {
        val maxOffset = (trackHeightPx - thumbHeightPx).coerceAtLeast(0f)
        return (fraction.coerceIn(0f, 1f) * maxOffset).roundToInt()
    }

    /**
     * Converts a pointer Y coordinate inside the track into a normalized [0f..1f] scroll fraction.
     */
    fun computeFractionFromTouchY(
        touchYPx: Float,
        trackHeightPx: Int,
        thumbHeightPx: Float,
    ): Float {
        val usable = (trackHeightPx - thumbHeightPx).coerceAtLeast(1f)
        return ((touchYPx - thumbHeightPx / 2f) / usable).coerceIn(0f, 1f)
    }

    /**
     * Computes normalized [0f..1f] list scroll fraction. Snaps to 1f when the list cannot scroll
     * forward any further so the handle reaches the bottom edge of the rail cleanly.
     */
    fun computeListFraction(
        firstVisibleIndex: Int,
        visibleCount: Int,
        totalItems: Int,
        canScrollForward: Boolean,
    ): Float {
        if (totalItems <= 1) return 0f
        if (!canScrollForward && firstVisibleIndex > 0) return 1f
        val maxFirst = (totalItems - visibleCount.coerceAtLeast(1)).coerceAtLeast(1)
        return (firstVisibleIndex.toFloat() / maxFirst.toFloat()).coerceIn(0f, 1f)
    }
}

@Composable
fun TrackListFastScroller(
    listState: LazyListState,
    folders: List<FolderItem>,
    tracks: List<TrackItem>,
    modifier: Modifier = Modifier,
    minItemsToShow: Int = FastScrollerHelpers.MIN_ITEMS_TO_SHOW,
) {
    val totalItems = folders.size + tracks.size
    if (totalItems < minItemsToShow) return

    val palette = LocalOneByOnePalette.current
    val scope = rememberCoroutineScope()
    val density = LocalDensity.current

    var trackHeightPx by remember { mutableIntStateOf(0) }
    var isDragging by remember { mutableStateOf(false) }
    var dragFraction by remember { mutableFloatStateOf(0f) }

    val thumbHeightDp = 42.dp
    val thumbHeightPx = with(density) { thumbHeightDp.toPx() }

    val listFraction by remember(listState, totalItems) {
        derivedStateOf {
            val layoutInfo = listState.layoutInfo
            FastScrollerHelpers.computeListFraction(
                firstVisibleIndex = listState.firstVisibleItemIndex,
                visibleCount = layoutInfo.visibleItemsInfo.size,
                totalItems = totalItems,
                canScrollForward = listState.canScrollForward,
            )
        }
    }

    val activeFraction = if (isDragging) dragFraction else listFraction
    val thumbOffsetY = FastScrollerHelpers.computeThumbOffsetPx(activeFraction, trackHeightPx, thumbHeightPx)

    val currentTargetIndex = remember(activeFraction, totalItems) {
        (activeFraction * (totalItems - 1)).roundToInt().coerceIn(0, (totalItems - 1).coerceAtLeast(0))
    }

    fun jumpToFraction(yPx: Float) {
        val frac = FastScrollerHelpers.computeFractionFromTouchY(yPx, trackHeightPx, thumbHeightPx)
        dragFraction = frac
        val target = (frac * (totalItems - 1)).roundToInt().coerceIn(0, (totalItems - 1).coerceAtLeast(0))
        scope.launch {
            listState.scrollToItem(target)
        }
    }

    Box(
        modifier = modifier.fillMaxHeight(),
    ) {
        // Floating pill bubble next to thumb while dragging
        AnimatedVisibility(
            visible = isDragging && trackHeightPx > 0,
            enter = fadeIn(),
            exit = fadeOut(),
            modifier = Modifier
                .align(Alignment.TopEnd)
                .offset { IntOffset(x = with(density) { (-30).dp.roundToPx() }, y = thumbOffsetY) },
        ) {
            Box(
                modifier = Modifier
                    .clip(RoundedCornerShape(6.dp))
                    .background(palette.bg)
                    .border(1.dp, palette.accent, RoundedCornerShape(6.dp))
                    .padding(horizontal = 12.dp, vertical = 6.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = FastScrollerHelpers.bubbleText(currentTargetIndex, folders, tracks),
                    style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
                    fontWeight = FontWeight.SemiBold,
                    color = palette.fg,
                    maxLines = 1,
                )
            }
        }

        // Right-edge touch zone + aligned rail and draggable handle
        Box(
            modifier = Modifier
                .align(Alignment.TopEnd)
                .fillMaxHeight()
                .width(24.dp)
                .onSizeChanged { trackHeightPx = it.height }
                .pointerInput(totalItems, trackHeightPx) {
                    detectTapGestures(
                        onPress = { offset ->
                            isDragging = true
                            jumpToFraction(offset.y)
                            tryAwaitRelease()
                            isDragging = false
                        }
                    )
                }
                .pointerInput(totalItems, trackHeightPx) {
                    detectVerticalDragGestures(
                        onDragStart = { offset ->
                            isDragging = true
                            jumpToFraction(offset.y)
                        },
                        onDragEnd = { isDragging = false },
                        onDragCancel = { isDragging = false },
                        onVerticalDrag = { change, _ ->
                            change.consume()
                            jumpToFraction(change.position.y)
                        },
                    )
                },
        ) {
            // Shared centered track container so rail and handle share the exact same horizontal center
            Box(
                modifier = Modifier
                    .align(Alignment.TopEnd)
                    .padding(end = 4.dp)
                    .fillMaxHeight()
                    .width(8.dp),
            ) {
                // Vertical rail centered inside the 8.dp track container
                Box(
                    modifier = Modifier
                        .align(Alignment.Center)
                        .fillMaxHeight()
                        .width(4.dp)
                        .clip(RoundedCornerShape(2.dp))
                        .background(palette.border.copy(alpha = 0.45f)),
                )

                // Draggable handle centered directly on top of the rail
                if (trackHeightPx > 0) {
                    Box(
                        modifier = Modifier
                            .align(Alignment.TopCenter)
                            .offset { IntOffset(x = 0, y = thumbOffsetY) }
                            .size(width = if (isDragging) 8.dp else 6.dp, height = thumbHeightDp)
                            .clip(RoundedCornerShape(4.dp))
                            .background(if (isDragging) palette.accent else palette.muted.copy(alpha = 0.65f)),
                    )
                }
            }
        }
    }
}
