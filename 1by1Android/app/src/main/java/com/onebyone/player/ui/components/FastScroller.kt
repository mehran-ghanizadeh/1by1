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
import androidx.compose.material3.Text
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
 * Pure helper functions for Fast Scroller bubble labels (supports English & Persian/Arabic letters).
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
            val visibleCount = layoutInfo.visibleItemsInfo.size.coerceAtLeast(1)
            val maxFirst = (totalItems - visibleCount).coerceAtLeast(1)
            (listState.firstVisibleItemIndex.toFloat() / maxFirst.toFloat()).coerceIn(0f, 1f)
        }
    }

    val activeFraction = if (isDragging) dragFraction else listFraction
    val usableHeight = (trackHeightPx - thumbHeightPx).coerceAtLeast(1f)
    val thumbOffsetY = (activeFraction * usableHeight).roundToInt()

    val currentTargetIndex = remember(activeFraction, totalItems) {
        (activeFraction * (totalItems - 1)).roundToInt().coerceIn(0, (totalItems - 1).coerceAtLeast(0))
    }

    fun jumpToFraction(yPx: Float) {
        val frac = ((yPx - thumbHeightPx / 2f) / usableHeight).coerceIn(0f, 1f)
        dragFraction = frac
        val target = (frac * (totalItems - 1)).roundToInt().coerceIn(0, (totalItems - 1).coerceAtLeast(0))
        scope.launch {
            listState.scrollToItem(target)
        }
    }

    Box(
        modifier = modifier
            .fillMaxHeight()
            .onSizeChanged { trackHeightPx = it.height },
    ) {
        // Floating pill bubble next to thumb while dragging
        AnimatedVisibility(
            visible = isDragging && trackHeightPx > 0,
            enter = fadeIn(),
            exit = fadeOut(),
            modifier = Modifier
                .align(Alignment.TopEnd)
                .offset { IntOffset(x = with(density) { (-34).dp.roundToPx() }, y = thumbOffsetY) },
        ) {
            Box(
                modifier = Modifier
                    .clip(RoundedCornerShape(4.dp))
                    .background(palette.bg)
                    .border(1.dp, palette.accent, RoundedCornerShape(14.dp))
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

        // Right-edge touch zone + visible thumb
        Box(
            modifier = Modifier
                .align(Alignment.TopEnd)
                .fillMaxHeight()
                .width(24.dp)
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
            // Subtle vertical rail
            Box(
                modifier = Modifier
                    .align(Alignment.CenterEnd)
                    .padding(end = 5.dp)
                    .fillMaxHeight()
                    .width(10.dp)
                    .clip(RoundedCornerShape(1.dp))
                    .background(palette.border.copy(alpha = 0.45f)),
            )

            // Draggable thumb
            if (trackHeightPx > 0) {
                Box(
                    modifier = Modifier
                        .align(Alignment.TopEnd)
                        .offset { IntOffset(x = 0, y = thumbOffsetY) }
                        .padding(end = 3.dp)
                        .size(width = if (isDragging) 7.dp else 5.dp, height = thumbHeightDp)
                        .clip(RoundedCornerShape(4.dp))
                        .background(if (isDragging) palette.accent else palette.muted.copy(alpha = 0.55f)),
                )
            }
        }
    }
}
