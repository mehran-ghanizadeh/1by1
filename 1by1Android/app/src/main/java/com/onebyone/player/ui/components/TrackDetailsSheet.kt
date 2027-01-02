package com.onebyone.player.ui.components

import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import com.onebyone.player.ui.theme.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.onebyone.player.model.Formatters
import com.onebyone.player.model.TrackDetails
import com.onebyone.player.ui.theme.LocalOneByOnePalette
import java.util.Locale

/**
 * Track Details as a full-screen in-place page, laid out like the Options page (SettingsSheet):
 * flat palette.bg filling the screen inside the system bar insets, no scrim, no floating card.
 *
 * Header: left-chevron Back button, then a two-line title ("Track Details" bold, track file name
 * in normal weight), with a 1 dp subtle divider underneath. No close icon and no Close button.
 *
 * Body: the cover (or music-note placeholder) stays fixed at the top-left with the track list's
 * 1 dp subtle border and 4 dp radius; only the TAGS / FILE column scrolls.
 *
 * System/gesture Back and hardware Esc both return to the main view.
 */
@Composable
fun TrackDetailsSheet(
    details: TrackDetails,
    onDismiss: () -> Unit,
) {
    val palette = LocalOneByOnePalette.current
    val artworkBitmap = remember(details.artworkBytes) {
        details.artworkBytes?.let { bytes ->
            try {
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
            } catch (_: Throwable) {
                null
            }
        }
    }

    val tagRows = buildList {
        if (details.title.isNotBlank()) add("Title" to details.title)
        if (details.artist.isNotBlank()) add("Artist" to details.artist)
        if (details.album.isNotBlank()) add("Album" to details.album)
        if (details.albumArtist.isNotBlank() && details.albumArtist != details.artist) add("Album artist" to details.albumArtist)
        if (details.year.isNotBlank()) add("Year" to details.year)
        if (details.trackNumber.isNotBlank()) add("Track #" to details.trackNumber)
        if (details.genre.isNotBlank()) add("Genre" to details.genre)
        if (isEmpty()) add("Tags" to "No embedded tags")
    }
    val dash = "—"
    val fileRows = buildList {
        add("File name" to details.displayName)
        add("Format" to details.extension.ifBlank { dash }.uppercase(Locale.ROOT))
        add("Duration" to if (com.onebyone.player.model.SafeAudio.duration(details.durationMs) > 0L) Formatters.formatDuration(details.durationMs) else dash)
        add(Formatters.bitrateChannelsLabel(details.channels) to Formatters.formatBitrateChannels(details.bitrateKbps, details.channels).ifBlank { dash })
        add(
            "Sample rate" to if (details.sampleRateHz > 0) {
                if (details.sampleRateHz % 1000 == 0) (details.sampleRateHz / 1000).toString() + " kHz"
                else String.format(Locale.US, "%.1f kHz", details.sampleRateHz / 1000.0)
            } else dash,
        )
        add("File size" to if (details.sizeBytes > 0L) Formatters.formatFileSize(details.sizeBytes) else dash)
        Formatters.parentFolderForDisplay(details.filePath, details.uri, details.displayName)?.let { add("Path" to it) }
    }

    // Back is handled centrally by MainScreen (single Back closes this page, quick double-Back closes the activity).

    val focusRequester = remember { FocusRequester() }
    LaunchedEffect(Unit) {
        try {
            focusRequester.requestFocus()
        } catch (_: IllegalStateException) {
            // Not attached yet; Esc still works once the page receives focus.
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(palette.bg)
            .flatClickable { }
            .onPreviewKeyEvent { event ->
                if (event.key == Key.Escape) {
                    if (event.type == KeyEventType.KeyDown) onDismiss()
                    true
                } else {
                    false
                }
            }
            .focusRequester(focusRequester)
            .focusable()
            .statusBarsPadding()
            .navigationBarsPadding()
            .padding(10.dp),
    ) {
        // Header: back chevron + two-line title (same back button as the Options page).
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                modifier = Modifier
                    .size(28.dp)
                    .clip(RoundedCornerShape(4.dp))
                    .flatClickable(onClick = onDismiss),
                contentAlignment = Alignment.Center,
            ) {
                WinIcon(WinIcons.Back, palette.fg, 16.dp, contentDescription = "Back")
            }
            Column(
                modifier = Modifier
                    .weight(1f)
                    .padding(start = 6.dp),
            ) {
                Text(
                    text = "Track Details",
                    color = palette.fg,
                    fontSize = 16.sp,
                    fontWeight = FontWeight.Bold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = details.displayName,
                    color = palette.fg,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.Normal,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }

        Spacer(Modifier.height(8.dp))
        Box(Modifier.fillMaxWidth().height(1.dp).background(palette.subtle))
        Spacer(Modifier.height(10.dp))

        // Body: fixed cover on the left, scrollable metadata on the right.
        BoxWithConstraints(modifier = Modifier.fillMaxWidth().weight(1f)) {
            // Constraints are measured in the scaled density, so this honours the 80–140 % UI scale.
            val preferredArtSize = when {
                maxHeight < 360.dp -> 72.dp
                maxWidth < 360.dp -> 88.dp
                else -> 104.dp
            }
            // Cover art is never wider than 25 % of the available details width.
            val artSize = minOf(preferredArtSize, maxWidth * 0.25f)
            val coverShape = RoundedCornerShape(4.dp)
            Row(
                modifier = Modifier.fillMaxSize(),
                horizontalArrangement = Arrangement.spacedBy(14.dp),
                verticalAlignment = Alignment.Top,
            ) {
                if (artworkBitmap != null) {
                    Image(
                        bitmap = artworkBitmap,
                        contentDescription = "Album art",
                        contentScale = ContentScale.Fit,
                        modifier = Modifier
                            .size(artSize)
                            .clip(coverShape)
                            .border(1.dp, palette.subtle, coverShape),
                    )
                } else {
                    Box(
                        modifier = Modifier
                            .size(artSize)
                            .clip(coverShape)
                            .border(1.dp, palette.subtle, coverShape),
                        contentAlignment = Alignment.Center,
                    ) {
                        WinIcon(WinIcons.Audio, palette.fg.copy(alpha = 0.45f), artSize * 0.38f)
                    }
                }
                val scrollState = rememberScrollState()
                val thumbColor = palette.subtle
                Column(
                    Modifier
                        .weight(1f)
                        .drawWithContent {
                            drawContent()
                            val max = scrollState.maxValue
                            if (max > 0 && max != Int.MAX_VALUE) {
                                val viewport = size.height
                                val content = viewport + max
                                val minThumb = 24.dp.toPx()
                                val thumbH = (viewport * viewport / content).coerceIn(minOf(minThumb, viewport), viewport)
                                val top = scrollState.value.toFloat() / max * (viewport - thumbH)
                                val w = 3.dp.toPx()
                                drawRoundRect(
                                    color = thumbColor.copy(alpha = 0.8f),
                                    topLeft = Offset(size.width - w, top),
                                    size = Size(w, thumbH),
                                    cornerRadius = CornerRadius(w / 2f, w / 2f),
                                )
                            }
                        }
                        .verticalScroll(scrollState)
                        .padding(end = 6.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    DetailSection("Tags", tagRows)
                    // No FILE heading: a thin hairline separates the file rows from the tags.
                    Box(
                        Modifier
                            .fillMaxWidth()
                            .padding(top = 4.dp, bottom = 2.dp)
                            .height(1.dp)
                            .background(palette.subtle.copy(alpha = 0.6f)),
                    )
                    DetailRows(fileRows)
                }
            }
        }
    }
}

@Composable
private fun DetailSection(title: String, rows: List<Pair<String, String>>) {
    val palette = LocalOneByOnePalette.current
    Text(
        text = title.uppercase(Locale.ROOT),
        color = palette.fg.copy(alpha = 0.6f),
        fontSize = 11.sp,
        modifier = Modifier.padding(top = 2.dp),
    )
    DetailRows(rows)
}

@Composable
private fun DetailRows(rows: List<Pair<String, String>>) {
    val palette = LocalOneByOnePalette.current
    rows.forEach { (label, value) ->
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.Top,
        ) {
            Text(label, color = palette.fg.copy(alpha = 0.65f), fontSize = 13.sp, modifier = Modifier.width(if (label.length > 8) 76.dp else 64.dp))
            Text(value, color = palette.fg, fontSize = 13.sp, modifier = Modifier.weight(1f))
        }
    }
}
