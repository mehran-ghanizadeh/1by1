package com.onebyone.player.ui

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.graphics.BitmapFactory
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.displayCutoutPadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.LocalTextStyle
import com.onebyone.player.model.ListItemHeight
import com.onebyone.player.ui.theme.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import android.content.res.Configuration
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.platform.LocalConfiguration
import com.onebyone.player.LockscreenCassetteActivity
import com.onebyone.player.model.NotificationArtworkMode
import androidx.compose.runtime.setValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.foundation.focusable
import androidx.compose.ui.platform.LocalContext
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.State
import androidx.compose.runtime.derivedStateOf
import com.onebyone.player.data.AudioTagReader
import com.onebyone.player.ui.cassette.CassetteImage
import com.onebyone.player.ui.cassette.CassetteOrientation
import com.onebyone.player.ui.cassette.CassetteLabel
import com.onebyone.player.ui.cassette.CassetteModel
import com.onebyone.player.ui.cassette.CassetteMotion
import com.onebyone.player.ui.cassette.ExpandedCassette
import com.onebyone.player.ui.cassette.rememberCassetteResources
import com.onebyone.player.ui.cassette.rememberReelAngleState
import com.onebyone.player.ui.cassette.ReelAngles
import com.onebyone.player.ui.dancer.DancerCatalog
import com.onebyone.player.ui.dancer.ExpandedDancer
import com.onebyone.player.ui.dancer.DancerTrackTitle
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import com.onebyone.player.R
import com.onebyone.player.model.BreadcrumbSegment
import com.onebyone.player.model.FolderItem
import com.onebyone.player.model.Formatters
import com.onebyone.player.model.PlaybackUiState
import com.onebyone.player.model.PlayerSettings
import com.onebyone.player.model.RepeatMode
import com.onebyone.player.model.TrackDetails
import com.onebyone.player.model.TrackItem
import com.onebyone.player.ui.components.EqualizerSheet
import com.onebyone.player.ui.components.FastScrollerHelpers
import com.onebyone.player.ui.components.OneByOneSlider
import com.onebyone.player.ui.components.SettingsSheet
import com.onebyone.player.ui.components.TrackDetailsSheet
import com.onebyone.player.ui.components.TrackListFastScroller
import com.onebyone.player.ui.components.WinIcons
import com.onebyone.player.ui.components.WinIcon
import com.onebyone.player.ui.components.WinIconButton
import com.onebyone.player.ui.components.WinOverlay
import com.onebyone.player.ui.components.WinSmallIconButton
import com.onebyone.player.ui.components.WinTextButton
import com.onebyone.player.ui.components.flatClickable
import com.onebyone.player.ui.components.floatingShadow
import com.onebyone.player.ui.theme.LocalOneByOnePalette

/**
 * Main screen laid out like 1by1Rust view.rs render():
 * 32 px title strip (logo + "1by1 Player"), breadcrumb box + settings button,
 * framed browser list with compact rows, now-playing line, seek slider + time,
 * transport (prev play next stop repeat shuffle | eq, volume, volume slider), status bar.
 */
/**
 * Pure responsive layout helper for deciding whether Shuffle & Repeat fit on the
 * bottom transport row or should relocate beside the mini cassette.
 */
object TransportLayout {
    const val FULL_TRANSPORT_MIN_WIDTH_DP = 410f

    fun shouldMoveShuffleRepeat(availableWidthDp: Float): Boolean =
        availableWidthDp < FULL_TRANSPORT_MIN_WIDTH_DP
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun MainScreen(
    settings: PlayerSettings,
    /**
     * Playback state holder. Passed as [State] (not the value) so the 250 ms position ticks do not
     * recompose this whole screen; high-frequency fields are read only in narrow child scopes.
     */
    playbackState: State<PlaybackUiState>,
    breadcrumbs: List<BreadcrumbSegment>,
    canNavigateUp: Boolean,
    folders: List<FolderItem>,
    tracks: List<TrackItem>,
    isSafMode: Boolean,
    hasStoragePermission: Boolean,
    activeTrackDetails: TrackDetails?,
    revealTrackId: String? = null,
    revealRequest: Int = 0,
    onNavigateUp: () -> Unit,
    onBreadcrumbClick: (BreadcrumbSegment) -> Unit,
    onFolderClick: (FolderItem) -> Unit,
    onTrackClick: (Int) -> Unit,
    onTrackPlayNext: (TrackItem) -> Unit,
    onTrackShare: (TrackItem) -> Unit,
    onTrackRename: (TrackItem, String) -> Unit,
    onTrackDelete: (TrackItem) -> Unit,
    onRequestTrackDetails: (TrackItem) -> Unit,
    onDismissTrackDetails: () -> Unit,
    onTogglePlayPause: () -> Unit,
    onStop: () -> Unit,
    onNext: () -> Unit,
    onPrevious: () -> Unit,
    onSeekTo: (Long) -> Unit,
    onVolumeChange: (Float) -> Unit,
    onToggleMute: () -> Unit,
    onCycleRepeat: () -> Unit,
    onToggleShuffle: () -> Unit,
    onToggleEq: (Boolean) -> Unit,
    onEqBandChange: (Int, Float) -> Unit,
    onEqPresetSelect: (String) -> Unit,
    onEqReset: () -> Unit,
    onSpeedChange: (Float) -> Unit,
    onPitchChange: (Float) -> Unit,
    onSpeedPitchChangeFinished: () -> Unit = {},
    onResetSpeedPitch: () -> Unit,
    onSelectTheme: (String) -> Unit,
    onSelectEnglishFont: (String) -> Unit,
    onSelectPersianFont: (String) -> Unit,
    onUiScaleChange: (Float) -> Unit,
    onListItemHeightChange: (Int) -> Unit = {},
    onOpenStorageRoot: () -> Unit,
    onRequestStoragePermission: () -> Unit,
    onPickSoundFont: () -> Unit,
    onResetSoundFont: () -> Unit,
    onSelectDancer: (String) -> Unit = {},
    onSelectNotificationArtwork: (NotificationArtworkMode) -> Unit = {},
    onToggleLockscreenCassette: (Boolean) -> Unit = {},
    onToggleAmoledCassetteBg: (Boolean) -> Unit = {},
    onToggleHeadsetAutoPlay: (Boolean) -> Unit = {},
    /** Settings -> Integration -> Exit: fully shut down the app (including background playback). */
    onExitApp: () -> Unit = {},
    /** Quick double-Back: close this activity but keep background playback running. */
    onCloseActivity: () -> Unit = {},
    onExpandedCassetteChanged: (Boolean) -> Unit = {},
    /** View mode restored from the previous launch (expanded cassette vs normal list). */
    initialCassetteExpanded: Boolean = false,
    /** Orientation lock restored from the previous launch (only applied when starting expanded). */
    initialOrientationLocked: Boolean = false,
    /** Called whenever the view mode or its orientation lock changes, so it can be persisted immediately. */
    onViewModeChanged: (expanded: Boolean, orientationLocked: Boolean) -> Unit = { _, _ -> },
) {
    val palette = LocalOneByOnePalette.current
    val density = LocalDensity.current
    val listState = rememberLazyListState()
    var showEqSheet by remember { mutableStateOf(false) }
    var showSettingsSheet by remember { mutableStateOf(false) }
    var contextTrack by remember { mutableStateOf<TrackItem?>(null) }
    var renameTargetTrack by remember { mutableStateOf<TrackItem?>(null) }
    var renameInput by remember { mutableStateOf("") }
    var deleteTargetTrack by remember { mutableStateOf<TrackItem?>(null) }
    var dockHeightPx by remember { mutableIntStateOf(0) }
    // Full-width animated cassette above the seek slider (toggled by tapping the cassette, Back or Esc).
    // rememberSaveable: survives any configuration change that does recreate the activity.
    var cassetteExpanded by rememberSaveable { mutableStateOf(initialCassetteExpanded) }
    LaunchedEffect(cassetteExpanded) {
        onExpandedCassetteChanged(cassetteExpanded)
    }
    // Orientation lock of the expanded cassette view (always cleared when leaving it).
    var cassetteOrientationLocked by rememberSaveable { mutableStateOf(initialCassetteExpanded && initialOrientationLocked) }
    // Persist the view mode immediately on every change (and once on start, which is a no-op write).
    LaunchedEffect(cassetteExpanded, cassetteOrientationLocked) {
        onViewModeChanged(cassetteExpanded, cassetteExpanded && cassetteOrientationLocked)
    }
    var escapeRequests by remember { mutableLongStateOf(0L) }
    val cassetteFocus = remember { FocusRequester() }

    val parentOffset = if (canNavigateUp) 1 else 0

    LaunchedEffect(revealRequest, tracks, folders) {
        val target = revealTrackId ?: return@LaunchedEffect
        if (revealRequest == 0) return@LaunchedEffect
        val idx = tracks.indexOfFirst { it.id == target }
        if (idx >= 0) {
            listState.scrollToItem(parentOffset + folders.size + idx)
        }
    }

    val currentArtwork by remember(playbackState) { derivedStateOf { playbackState.value.currentArtwork } }
    val totalFolderDurationMs = remember(tracks) { com.onebyone.player.model.SafeAudio.totalDuration(tracks) }
    val showFastScroller = (folders.size + tracks.size) >= FastScrollerHelpers.MIN_ITEMS_TO_SHOW
    val nowPlayingArtBitmap = remember(currentArtwork) {
        currentArtwork?.let { bytes ->
            try {
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
            } catch (_: Throwable) {
                null
            }
        }
    }

    val overlayOpen = activeTrackDetails != null || showEqSheet || showSettingsSheet || contextTrack != null || renameTargetTrack != null || deleteTargetTrack != null
    // Always intercept Back: single Back never closes the activity (it is ignored at the storage root);
    // a quick double-Back (within 450 ms) closes the activity from anywhere, keeping playback alive.
    var lastBackPressMs by remember { mutableLongStateOf(0L) }
    BackHandler(enabled = true) {
        val now = android.os.SystemClock.uptimeMillis()
        val action = BackPressPolicy.decide(
            previousBackMs = lastBackPressMs,
            nowMs = now,
            overlayOpen = overlayOpen,
            cassetteExpanded = cassetteExpanded,
            canNavigateUp = canNavigateUp,
        )
        when (action) {
            BackPressPolicy.Action.ExitActivity -> {
                lastBackPressMs = 0L
                onCloseActivity()
            }
            BackPressPolicy.Action.CloseOverlay -> {
                lastBackPressMs = now
                when {
                    activeTrackDetails != null -> onDismissTrackDetails()
                    deleteTargetTrack != null -> deleteTargetTrack = null
                    renameTargetTrack != null -> renameTargetTrack = null
                    contextTrack != null -> contextTrack = null
                    showEqSheet -> showEqSheet = false
                    showSettingsSheet -> showSettingsSheet = false
                }
            }
            BackPressPolicy.Action.CollapseCassette -> {
                lastBackPressMs = now
                cassetteExpanded = false
            }
            BackPressPolicy.Action.NavigateUp -> {
                lastBackPressMs = now
                onNavigateUp()
            }
            BackPressPolicy.Action.Ignore -> {
                lastBackPressMs = now
            }
        }
    }

    // Esc toggles the full-width cassette both ways (ignored while Track Details / Settings / menus are open).
    LaunchedEffect(escapeRequests) {
        if (escapeRequests == 0L) return@LaunchedEffect
        if (!overlayOpen) cassetteExpanded = !cassetteExpanded
    }
    LaunchedEffect(Unit) {
        try { cassetteFocus.requestFocus() } catch (_: Throwable) {}
    }
    LaunchedEffect(overlayOpen) {
        if (!overlayOpen) {
            try { cassetteFocus.requestFocus() } catch (_: Throwable) {}
        }
    }

    // ---------------- animated cassette state ----------------
    // Low-frequency playback fields: derived so this screen only recomposes when that field changes,
    // never on the 250 ms position ticks (which only move positionMs).
    val isPlaying by remember(playbackState) { derivedStateOf { playbackState.value.isPlaying } }
    val repeatMode by remember(playbackState) { derivedStateOf { playbackState.value.repeatMode } }
    val shuffleOn by remember(playbackState) { derivedStateOf { playbackState.value.shuffle } }
    val volumeLevel by remember(playbackState) { derivedStateOf { playbackState.value.volume } }
    val mutedState by remember(playbackState) { derivedStateOf { playbackState.value.isMuted } }
    val durationMsState by remember(playbackState) { derivedStateOf { playbackState.value.durationMs } }
    val eqEnabledState by remember(playbackState) { derivedStateOf { playbackState.value.eqEnabled } }
    val eqGainsState by remember(playbackState) { derivedStateOf { playbackState.value.eqGains } }
    val pitchState by remember(playbackState) { derivedStateOf { playbackState.value.pitch } }
    val cassetteTrack by remember(playbackState) { derivedStateOf { playbackState.value.currentTrack } }
    val playbackSpeed by remember(playbackState) { derivedStateOf { playbackState.value.speed } }
    val cassetteMotion by remember(playbackState) {
        derivedStateOf {
            val pb = playbackState.value
            when {
                pb.isPlaying -> CassetteMotion.Playing
                pb.currentTrack == null || pb.positionMs == 0L -> CassetteMotion.Stopped
                else -> CassetteMotion.Paused
            }
        }
    }
    val cassetteRes = rememberCassetteResources(cassetteTrack)
    // Reel angle as State: read only inside the cassette Canvas draw lambdas (draw phase).
    var isSeeking by remember { mutableStateOf(false) }
    var seekPreview by remember { mutableFloatStateOf(0f) }
    val seekingNow by rememberUpdatedState(isSeeking)
    val seekPreviewNow by rememberUpdatedState(seekPreview)
    val cassetteProgressProvider: () -> Float = {
        val pb = playbackState.value
        CassetteModel.progress(
            positionMs = pb.positionMs,
            durationMs = pb.durationMs,
            seekPreview = if (seekingNow) seekPreviewNow else null,
            stopped = pb.currentTrack == null || (!pb.isPlaying && pb.positionMs == 0L),
        )
    }
    val reelAngleState = rememberReelAngleState(cassetteMotion, playbackSpeed, cassetteProgressProvider)
    val reelAngleProvider: () -> ReelAngles = { reelAngleState.value }
    val dancerSelected = DancerCatalog.isDancer(settings.dancerId)
    val cassetteContext = LocalContext.current
    val orientationActivity = remember(cassetteContext) { cassetteContext.findHostActivity() }
    // Expanded cassette: follow the device orientation (or keep the locked one); normal view: manifest default.
    LaunchedEffect(cassetteExpanded, cassetteOrientationLocked, orientationActivity) {
        if (!cassetteExpanded && cassetteOrientationLocked) {
            cassetteOrientationLocked = CassetteOrientation.lockAfterExpandedChange(false, cassetteOrientationLocked)
        }
        orientationActivity?.let { act ->
            val wanted = CassetteOrientation.requestedOrientation(cassetteExpanded, cassetteOrientationLocked)
            if (act.requestedOrientation != wanted) act.requestedOrientation = wanted
        }
    }
    DisposableEffect(orientationActivity) {
        onDispose { orientationActivity?.requestedOrientation = CassetteOrientation.NORMAL }
    }
    var cassetteTags by remember { mutableStateOf<TrackDetails?>(null) }
    LaunchedEffect(cassetteTrack?.id) {
        val t = cassetteTrack
        if (t == null) {
            cassetteTags = null
        } else {
            val d = withContext(Dispatchers.IO) {
                try { AudioTagReader.readFullDetails(cassetteContext, t) } catch (_: Throwable) { null }
            }
            cassetteTags = d
        }
    }

    val isLandscape = LocalConfiguration.current.orientation == Configuration.ORIENTATION_LANDSCAPE
    val amoledFullscreen = cassetteExpanded && settings.amoledCassetteBg && !showSettingsSheet
    val effectivePalette = if (amoledFullscreen) {
        LockscreenCassetteActivity.amoledOverridePalette(palette)
    } else {
        palette
    }
    val rootBg = if (amoledFullscreen) Color.Black else effectivePalette.bg

    CompositionLocalProvider(LocalOneByOnePalette provides effectivePalette) {
    val palette = LocalOneByOnePalette.current
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(rootBg)
            .onPreviewKeyEvent { event ->
                if (event.key == Key.Escape) {
                    if (event.type == KeyEventType.KeyDown && !overlayOpen) escapeRequests++
                    !overlayOpen
                } else {
                    false
                }
            }
            .focusRequester(cassetteFocus)
            .focusable(),
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .background(rootBg)
                .statusBarsPadding()
                .navigationBarsPadding()
                .displayCutoutPadding(),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f)
                    .padding(
                        horizontal = if (cassetteExpanded && isLandscape) 2.dp else 10.dp,
                        vertical = if (cassetteExpanded && isLandscape) 2.dp else 6.dp,
                    ),
            ) {
                // ---------------- breadcrumb box + settings button ----------------
                if (!cassetteExpanded) Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(bottom = 5.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Row(
                        modifier = Modifier
                            .weight(1f)
                            .clip(RoundedCornerShape(4.dp))
                            .border(1.dp, palette.subtle, RoundedCornerShape(4.dp))
                            .padding(horizontal = 5.dp, vertical = 2.dp)
                            .horizontalScroll(rememberScrollState()),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        if (breadcrumbs.isEmpty()) {
                            Text(
                                text = "Storage",
                                color = palette.fg,
                                fontSize = 12.5.sp,
                                modifier = Modifier.padding(horizontal = 4.dp, vertical = 3.dp),
                            )
                        } else {
                            breadcrumbs.forEachIndexed { idx, seg ->
                                if (idx > 0) {
                                    Text("›", color = palette.fg.copy(alpha = 0.55f), fontSize = 12.5.sp, modifier = Modifier.padding(horizontal = 4.dp))
                                }
                                Text(
                                    text = seg.label,
                                    color = palette.fg,
                                    fontSize = 12.5.sp,
                                    maxLines = 1,
                                    modifier = Modifier
                                        .clip(RoundedCornerShape(3.dp))
                                        .flatClickable { onBreadcrumbClick(seg) }
                                        .padding(horizontal = 4.dp, vertical = 3.dp),
                                )
                            }
                        }
                    }
                    Box(
                        modifier = Modifier
                            .size(28.dp)
                            .clip(RoundedCornerShape(4.dp))
                            .flatClickable {
                                showSettingsSheet = true
                                showEqSheet = false
                            },
                        contentAlignment = Alignment.Center,
                    ) {
                        WinIcon(WinIcons.Settings, palette.fg, 17.dp, contentDescription = "Settings")
                    }
                }

                // Permission banner when all-files storage access isn't granted yet
                if (!cassetteExpanded && !hasStoragePermission && !isSafMode) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(bottom = 5.dp)
                            .clip(RoundedCornerShape(4.dp))
                            .border(1.dp, palette.subtle, RoundedCornerShape(4.dp))
                            .padding(horizontal = 8.dp, vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Text(
                            text = "Grant storage access to browse all files",
                            color = palette.fg,
                            fontSize = 12.sp,
                            modifier = Modifier.weight(1f),
                        )
                        Spacer(Modifier.width(8.dp))
                        WinTextButton("Grant Access", primary = true, onClick = onRequestStoragePermission)
                    }
                }

                // ---------------- framed browser list ----------------
                if (!cassetteExpanded) Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .weight(1f)
                        .clip(RoundedCornerShape(4.dp))
                        .border(1.dp, palette.subtle, RoundedCornerShape(4.dp))
                        .padding(2.dp),
                ) {
                    if (folders.isEmpty() && tracks.isEmpty() && !canNavigateUp) {
                        Column(
                            modifier = Modifier.align(Alignment.Center).padding(24.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            Text(
                                text = if (!hasStoragePermission) "Storage access is required" else "No storage volumes or audio files found",
                                color = palette.fg.copy(alpha = 0.6f),
                                fontSize = 12.5.sp,
                            )
                            if (!hasStoragePermission) {
                                Spacer(Modifier.height(10.dp))
                                WinTextButton("Grant Storage Access", primary = true, onClick = onRequestStoragePermission)
                            }
                        }
                    } else {
                        val endPad = if (showFastScroller) 14.dp else 6.dp
                        val rowHeight = ListItemHeight.rowHeightDp(settings.listItemHeightPct).dp
                        LazyColumn(state = listState, modifier = Modifier.fillMaxSize()) {
                            if (canNavigateUp) {
                                item(key = "parent-up", contentType = "parent-up") {
                                    BrowserRow(
                                        icon = WinIcons.Up,
                                        iconTint = palette.fg.copy(alpha = 0.7f),
                                        name = "[..]",
                                        nameColor = palette.fg,
                                        nameBold = false,
                                        selected = false,
                                        duration = "",
                                        endPadding = endPad,
                                        onClick = onNavigateUp,
                                        onLongClick = null,
                                        rowHeight = rowHeight,
                                    )
                                }
                            }
                            items(folders, key = { "folder:" + it.id }, contentType = { "folder" }) { folder ->
                                BrowserRow(
                                    icon = if (folder.isStorageVolume) WinIcons.Drive else WinIcons.Folder,
                                    iconTint = palette.accent,
                                    name = folder.name,
                                    nameColor = palette.fg,
                                    nameBold = false,
                                    selected = false,
                                    duration = "",
                                    endPadding = endPad,
                                    onClick = { onFolderClick(folder) },
                                    onLongClick = null,
                                    rowHeight = rowHeight,
                                )
                            }
                            itemsIndexed(tracks, key = { _, t -> "track:" + t.id }, contentType = { _, _ -> "track" }) { index, track ->
                                val isActive = cassetteTrack?.id == track.id
                                val durationLabel = remember(track.durationMs) {
                                    if (com.onebyone.player.model.SafeAudio.duration(track.durationMs) > 0L) Formatters.formatDuration(track.durationMs) else ""
                                }
                                val rowClick = remember(index, onTrackClick) { { onTrackClick(index) } }
                                val rowLongClick = remember(track) { { contextTrack = track } }
                                BrowserRow(
                                    icon = WinIcons.Audio,
                                    iconTint = if (isActive) palette.accent else palette.fg.copy(alpha = 0.55f),
                                    name = track.displayName,
                                    nameColor = if (isActive) palette.accent else palette.fg,
                                    nameBold = isActive,
                                    selected = isActive,
                                    duration = durationLabel,
                                    endPadding = endPad,
                                    onClick = rowClick,
                                    onLongClick = rowLongClick,
                                    rowHeight = rowHeight,
                                )
                            }
                        }
                        if (showFastScroller) {
                            TrackListFastScroller(
                                listState = listState,
                                folders = folders,
                                tracks = tracks,
                                modifier = Modifier.align(Alignment.CenterEnd).padding(vertical = 2.dp),
                            )
                        }
                    }
                }

                // ---------------- expanded full-width cassette ----------------
                if (cassetteExpanded) {
                    val res = cassetteRes
                    val label = cassetteTrack?.let { t ->
                        val tags = cassetteTags?.takeIf { it.uri == t.uri || it.displayName == t.displayName }
                        val lines = CassetteModel.labelLines(
                            t.displayName,
                            tags?.title,
                            tags?.artist?.takeIf { it.isNotBlank() } ?: t.artist,
                        )
                        lines?.let { (l1, l2) -> CassetteLabel(l1, l2, if (tags != null) nowPlayingArtBitmap else null) }
                    }
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f)
                            .padding(if (isLandscape) 2.dp else 6.dp)
                            // Leaving the expanded cassette / dancer animation needs a double tap; a single tap does nothing.
                            .pointerInput(Unit) {
                                detectTapGestures(onDoubleTap = { cassetteExpanded = false })
                            },
                    ) {
                        if (DancerCatalog.isDancer(settings.dancerId)) {
                            // Dancer layout: title on top, dancer (bottom aligned, feet just above the
                            // bottom edge) filling the rest; the seek slider follows directly below this
                            // stage and the transport buttons sit underneath the slider.
                            Column(modifier = Modifier.fillMaxSize()) {
                                val dancerTags = cassetteTags?.takeIf { t -> cassetteTrack?.let { t.uri == it.uri || t.displayName == it.displayName } == true }
                                DancerTrackTitle(
                                    title = dancerTags?.title?.takeIf { it.isNotBlank() } ?: cassetteTrack?.displayName ?: "Ready",
                                    subtitle = dancerTags?.artist?.takeIf { it.isNotBlank() } ?: cassetteTrack?.artist.orEmpty(),
                                )
                                ExpandedDancer(
                                    dancerId = DancerCatalog.dancerForHash(cassetteRes?.hash),
                                    motion = cassetteMotion,
                                    playbackSpeed = playbackSpeed,
                                    showShadow = !settings.amoledCassetteBg,
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .weight(1f),
                                )
                            }
                        } else if (res != null) {
                            ExpandedCassette(
                                res = res,
                                progress = cassetteProgressProvider,
                                angleDeg = reelAngleProvider,
                                label = label,
                                showShadow = !settings.amoledCassetteBg,
                                modifier = Modifier.fillMaxSize(),
                            )
                        }
                        // Orientation lock toggle (top-right). Consumes its own tap, so it never closes the expanded view.
                        val locked = cassetteOrientationLocked
                        Box(
                            modifier = Modifier
                                .align(Alignment.TopEnd)
                                .size(32.dp)
                                .clip(RoundedCornerShape(4.dp))
                                .background(if (locked) palette.accent.copy(alpha = 0.16f) else palette.bg.copy(alpha = 0.78f))
                                .border(1.dp, if (locked) palette.accent.copy(alpha = 0.7f) else palette.subtle, RoundedCornerShape(4.dp))
                                .flatClickable { cassetteOrientationLocked = CassetteOrientation.toggleLock(cassetteOrientationLocked) },
                            contentAlignment = Alignment.Center,
                        ) {
                            WinIcon(
                                if (locked) WinIcons.OrientationLock else WinIcons.ScreenRotation,
                                if (locked) palette.accent else palette.fg,
                                17.dp,
                                contentDescription = if (locked) "Unlock orientation" else "Lock orientation",
                            )
                        }
                    }
                }

                // ---------------- now playing + seek + responsive transport ----------------
                BoxWithConstraints(modifier = Modifier.fillMaxWidth()) {
                    val compactTransport = TransportLayout.shouldMoveShuffleRepeat(maxWidth.value)
                    val repeatOn = repeatMode != RepeatMode.OFF
                    val miniCassetteWidth = 40.dp * CassetteModel.ASPECT

                    Column(modifier = Modifier.fillMaxWidth()) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(start = 3.dp, top = if (cassetteExpanded && isLandscape) 2.dp else 8.dp),
                        ) {
                            val activeTrack = cassetteTrack
                            val artistAlbum = activeTrack?.let { t ->
                                val a = t.artist.trim()
                                val al = t.album.trim()
                                when {
                                    a.isNotEmpty() && al.isNotEmpty() -> a + " — " + al
                                    a.isNotEmpty() -> a
                                    al.isNotEmpty() -> al
                                    else -> ""
                                }
                            }.orEmpty()

                            if (!cassetteExpanded) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                ) {
                                    Row(
                                        modifier = Modifier
                                            .weight(1f)
                                            .then(if (activeTrack != null) Modifier.flatClickable { onRequestTrackDetails(activeTrack) } else Modifier),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                                    ) {
                                        if (nowPlayingArtBitmap != null && activeTrack != null) {
                                            Image(
                                                bitmap = nowPlayingArtBitmap,
                                                contentDescription = "Album art",
                                                contentScale = ContentScale.Crop,
                                                modifier = Modifier
                                                    .size(32.dp)
                                                    .clip(RoundedCornerShape(4.dp))
                                                    .border(1.dp, palette.subtle, RoundedCornerShape(4.dp)),
                                            )
                                        }
                                        Column(Modifier.weight(1f)) {
                                            Text(
                                                text = activeTrack?.displayName ?: "Ready",
                                                color = palette.fg,
                                                fontSize = 13.sp,
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                            if (artistAlbum.isNotEmpty()) {
                                                Text(
                                                    text = artistAlbum,
                                                    color = palette.fg.copy(alpha = 0.65f),
                                                    fontSize = 11.5.sp,
                                                    maxLines = 1,
                                                    overflow = TextOverflow.Ellipsis,
                                                )
                                            }
                                        }
                                    }
                                    // Narrow screens: from the far right edge moving left:
                                    // mini cassette -> Repeat -> Shuffle.
                                    if (compactTransport) {
                                        WinIconButton(
                                            WinIcons.Shuffle,
                                            "Shuffle",
                                            onToggleShuffle,
                                            side = 32.dp,
                                            iconSize = 16.dp,
                                            tint = if (shuffleOn) palette.accent else palette.fg,
                                            underline = shuffleOn,
                                        )
                                        WinIconButton(
                                            if (repeatMode == RepeatMode.ONE) WinIcons.RepeatOne else WinIcons.RepeatAll,
                                            "Repeat",
                                            onCycleRepeat,
                                            side = 32.dp,
                                            iconSize = 16.dp,
                                            tint = if (repeatOn) palette.accent else palette.fg,
                                            underline = repeatOn,
                                        )
                                    }
                                    val res = cassetteRes
                                    if (res != null) {
                                        CassetteImage(
                                            res = res,
                                            progress = cassetteProgressProvider,
                                            angleDeg = reelAngleProvider,
                                            modifier = Modifier
                                                .size(width = miniCassetteWidth, height = 40.dp)
                                                .flatClickable {
                                                    cassetteExpanded = true
                                                    contextTrack = null
                                                    showEqSheet = false
                                                    showSettingsSheet = false
                                                },
                                        )
                                    }
                                }
                            } else if (compactTransport) {
                                // Expanded cassette view on narrow screens: keep Shuffle & Repeat visible
                                // in the exact same horizontal slot above the seek slider.
                                // Dancer animations: skipped here; Shuffle & Repeat move below the transport buttons.
                                if (!dancerSelected) Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                ) {
                                    Spacer(Modifier.weight(1f))
                                    WinIconButton(
                                        if (repeatMode == RepeatMode.ONE) WinIcons.RepeatOne else WinIcons.RepeatAll,
                                        "Repeat",
                                        onCycleRepeat,
                                        side = 32.dp,
                                        iconSize = 16.dp,
                                        tint = if (repeatOn) palette.accent else palette.fg,
                                        underline = repeatOn,
                                    )
                                    WinIconButton(
                                        WinIcons.Shuffle,
                                        "Shuffle",
                                        onToggleShuffle,
                                        side = 32.dp,
                                        iconSize = 16.dp,
                                        tint = if (shuffleOn) palette.accent else palette.fg,
                                        underline = shuffleOn,
                                    )

                                }
                            }

                            // Seek slider reads positionMs in its own narrow scope, so the 250 ms
                            // position ticks recompose only this row (not the track list / settings).
                            PlaybackSeekRow(
                                playbackState = playbackState,
                                isSeeking = isSeeking,
                                seekPreview = seekPreview,
                                onSeekPreview = { frac ->
                                    isSeeking = true
                                    seekPreview = frac
                                },
                                onSeekFinished = {
                                    if (isSeeking) {
                                        isSeeking = false
                                        val seekDuration = com.onebyone.player.model.SafeAudio.duration(playbackState.value.durationMs)
                                        if (seekDuration > 0L) onSeekTo(com.onebyone.player.model.SafeAudio.seekPosition(seekPreview, seekDuration))
                                    }
                                },
                            )
                        }

                        // ---------------- transport + volume ----------------
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(top = 4.dp, bottom = 2.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                                WinIconButton(WinIcons.Prev, "Previous", onPrevious, side = 34.dp, iconSize = 16.dp)
                                WinIconButton(
                                    if (isPlaying) WinIcons.Pause else WinIcons.Play,
                                    if (isPlaying) "Pause" else "Play",
                                    onTogglePlayPause,
                                    side = 34.dp,
                                    iconSize = 16.dp,
                                )
                                WinIconButton(WinIcons.Next, "Next", onNext, side = 34.dp, iconSize = 16.dp)
                                WinIconButton(WinIcons.Stop, "Stop", onStop, side = 34.dp, iconSize = 16.dp)
                                if (!compactTransport) {
                                    WinIconButton(
                                        if (repeatMode == RepeatMode.ONE) WinIcons.RepeatOne else WinIcons.RepeatAll,
                                        "Repeat",
                                        onCycleRepeat,
                                        side = 34.dp,
                                        iconSize = 16.dp,
                                        tint = if (repeatOn) palette.accent else palette.fg,
                                        underline = repeatOn,
                                    )
                                    WinIconButton(
                                        WinIcons.Shuffle,
                                        "Shuffle",
                                        onToggleShuffle,
                                        side = 34.dp,
                                        iconSize = 16.dp,
                                        tint = if (shuffleOn) palette.accent else palette.fg,
                                        underline = shuffleOn,
                                    )
                                }
                            }
                            Row(
                                modifier = Modifier.weight(1f, fill = false).padding(start = 4.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(2.dp, Alignment.End),
                            ) {
                                WinIconButton(
                                    WinIcons.Eq,
                                    "Equalizer",
                                    { showEqSheet = !showEqSheet },
                                    side = 34.dp,
                                    iconSize = 17.dp,
                                )
                                val muted = mutedState || volumeLevel <= 0.001f
                                WinIconButton(
                                    if (muted) WinIcons.VolumeMute else WinIcons.Volume,
                                    "Mute",
                                    onToggleMute,
                                    side = 34.dp,
                                    iconSize = 18.dp,
                                )
                                OneByOneSlider(
                                    value = if (mutedState) 0f else volumeLevel,
                                    onValueChange = onVolumeChange,
                                    activeColor = palette.accent,
                                    inactiveColor = palette.subtle,
                                    thumbColor = palette.accent,
                                    modifier = Modifier.widthIn(min = 68.dp, max = 104.dp).weight(1f, fill = false),
                                )
                            }
                        }

                        // Dancer animations on narrow screens: Shuffle & Repeat move BELOW the transport
                        // buttons, so the order stays dancer feet -> seek slider -> transport buttons.
                        if (cassetteExpanded && dancerSelected && compactTransport) {
                            Row(
                                modifier = Modifier.fillMaxWidth().padding(top = 2.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.End),
                            ) {
                                WinIconButton(
                                    if (repeatMode == RepeatMode.ONE) WinIcons.RepeatOne else WinIcons.RepeatAll,
                                    "Repeat",
                                    onCycleRepeat,
                                    side = 32.dp,
                                    iconSize = 16.dp,
                                    tint = if (repeatOn) palette.accent else palette.fg,
                                    underline = repeatOn,
                                )
                                WinIconButton(
                                    WinIcons.Shuffle,
                                    "Shuffle",
                                    onToggleShuffle,
                                    side = 32.dp,
                                    iconSize = 16.dp,
                                    tint = if (shuffleOn) palette.accent else palette.fg,
                                    underline = shuffleOn,
                                )
                            }
                        }
                    }
                }

                // ---------------- status bar ----------------
                // Status bar is hidden in the expanded cassette view (matching Windows); the cassette takes the freed space.
                if (!cassetteExpanded) {
                Box(Modifier.fillMaxWidth().padding(horizontal = 3.dp).padding(top = 6.dp).height(1.dp).background(palette.subtle))
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 3.dp)
                        .padding(top = 4.dp)
                        .onSizeChanged { },
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    val leftStatus = if (tracks.isEmpty()) {
                        ""
                    } else {
                        val countLabel = if (tracks.size == 1) "1 track" else tracks.size.toString() + " tracks"
                        if (totalFolderDurationMs > 0L) countLabel + " · " + com.onebyone.player.model.SafeAudio.formatTotalDuration(totalFolderDurationMs) else countLabel
                    }
                    val active = cassetteTrack
                    val rightStatus = if (active != null) {
                        Formatters.formatTrackTechInfo(
                            extension = active.extension,
                            bitrateKbps = active.bitrateKbps,
                            durationMs = com.onebyone.player.model.SafeAudio.firstDuration(durationMsState, active.durationMs),
                        )
                    } else {
                        ""
                    }
                    Text(leftStatus, color = palette.fg.copy(alpha = 0.6f), fontSize = 12.sp, maxLines = 1)
                    Text(
                        rightStatus,
                        color = palette.fg.copy(alpha = 0.6f),
                        fontSize = 12.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(start = 8.dp),
                    )
                }
                }
            }
        }

        // measure dock height: distance from bottom of screen is approximated by dock content; use fixed anchor instead
        Box(Modifier.onSizeChanged { dockHeightPx = it.height })

        // ---------------- overlays ----------------
        if (showEqSheet && !showSettingsSheet) {
            EqualizerSheet(
                eqEnabled = eqEnabledState,
                eqGains = eqGainsState,
                speed = playbackSpeed,
                pitch = pitchState,
                onToggleEq = onToggleEq,
                onBandChange = onEqBandChange,
                onSelectPreset = onEqPresetSelect,
                onResetEq = onEqReset,
                onSpeedChange = onSpeedChange,
                onPitchChange = onPitchChange,
                onSpeedPitchChangeFinished = onSpeedPitchChangeFinished,
                onResetSpeedPitch = onResetSpeedPitch,
                onDismiss = { showEqSheet = false },
                bottomInset = 118.dp,
            )
        }

        if (showSettingsSheet) {
            SettingsSheet(
                settings = settings,
                hasStoragePermission = hasStoragePermission,
                onSelectTheme = onSelectTheme,
                onSelectEnglishFont = onSelectEnglishFont,
                onSelectPersianFont = onSelectPersianFont,
                onUiScaleChange = onUiScaleChange,
                onListItemHeightChange = onListItemHeightChange,
                onOpenStorageRoot = onOpenStorageRoot,
                onRequestStoragePermission = onRequestStoragePermission,
                onPickSoundFont = onPickSoundFont,
                onResetSoundFont = onResetSoundFont,
                onSelectDancer = onSelectDancer,
                trackHash = cassetteRes?.hash,
                onSelectNotificationArtwork = onSelectNotificationArtwork,
                onToggleLockscreenCassette = onToggleLockscreenCassette,
                onToggleAmoledCassetteBg = onToggleAmoledCassetteBg,
                onToggleHeadsetAutoPlay = onToggleHeadsetAutoPlay,
                onExitApp = onExitApp,
                onDismiss = { showSettingsSheet = false },
            )
        }

        contextTrack?.let { track ->
            WinOverlay(onOutsideClick = { contextTrack = null }, scrim = Color(0x33000000), contentAlignment = Alignment.Center) {
                Column(
                    modifier = Modifier
                        .padding(24.dp)
                        .widthIn(min = 200.dp, max = 300.dp)
                        .floatingShadow(4.dp)
                        .clip(RoundedCornerShape(4.dp))
                        .background(palette.bg)
                        .border(1.dp, palette.subtle, RoundedCornerShape(4.dp))
                        .flatClickable { }
                        .padding(4.dp),
                ) {
                    Text(
                        text = track.displayName,
                        color = palette.fg.copy(alpha = 0.6f),
                        fontSize = 11.5.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(horizontal = 10.dp, vertical = 6.dp),
                    )
                    ContextMenuItem("Play") {
                        val idx = tracks.indexOfFirst { it.id == track.id }
                        if (idx >= 0) onTrackClick(idx)
                        contextTrack = null
                    }
                    ContextMenuItem("Play next") {
                        onTrackPlayNext(track)
                        contextTrack = null
                    }
                    ContextMenuItem("Track Details…") {
                        onRequestTrackDetails(track)
                        contextTrack = null
                    }
                    ContextMenuItem("Share") {
                        onTrackShare(track)
                        contextTrack = null
                    }
                    ContextMenuItem("Rename…") {
                        renameTargetTrack = track
                        renameInput = track.displayName
                        contextTrack = null
                    }
                    ContextMenuItem("Delete…") {
                        deleteTargetTrack = track
                        contextTrack = null
                    }
                }
            }
        }

        renameTargetTrack?.let { track ->
            val validationError = Formatters.validateFileName(renameInput)
            PromptDialog(
                title = "Rename",
                onDismiss = { renameTargetTrack = null },
                okLabel = "Rename",
                okEnabled = validationError == null && renameInput.trim() != track.displayName,
                onOk = {
                    onTrackRename(track, renameInput.trim())
                    renameTargetTrack = null
                },
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(30.dp)
                        .clip(RoundedCornerShape(4.dp))
                        .border(1.dp, if (validationError != null) palette.accent else palette.subtle, RoundedCornerShape(4.dp))
                        .padding(horizontal = 8.dp),
                    contentAlignment = Alignment.CenterStart,
                ) {
                    BasicTextField(
                        value = renameInput,
                        onValueChange = { renameInput = it },
                        singleLine = true,
                        textStyle = LocalTextStyle.current.copy(color = palette.fg, fontSize = 13.sp),
                        cursorBrush = SolidColor(palette.accent),
                        visualTransformation = com.onebyone.player.ui.theme.rememberScriptFontVisualTransformation(),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                Text(
                    "The extension is kept unless you type a different one.",
                    color = palette.fg.copy(alpha = 0.6f),
                    fontSize = 11.5.sp,
                )
                if (validationError != null) {
                    Text("⚠ " + validationError, color = palette.accent, fontSize = 12.sp)
                }
            }
        }

        deleteTargetTrack?.let { track ->
            PromptDialog(
                title = "Delete",
                onDismiss = { deleteTargetTrack = null },
                okLabel = "Delete",
                okEnabled = true,
                onOk = {
                    onTrackDelete(track)
                    deleteTargetTrack = null
                },
            ) {
                Text(
                    "Permanently delete \"" + track.displayName + "\"? This cannot be undone.",
                    color = palette.fg,
                    fontSize = 13.sp,
                )
            }
        }

        activeTrackDetails?.let { details ->
            TrackDetailsSheet(details = details, onDismiss = onDismissTrackDetails)
        }
    }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun BrowserRow(
    icon: Int,
    iconTint: Color,
    name: String,
    nameColor: Color,
    nameBold: Boolean,
    selected: Boolean,
    duration: String,
    endPadding: androidx.compose.ui.unit.Dp,
    onClick: () -> Unit,
    onLongClick: (() -> Unit)?,
    rowHeight: androidx.compose.ui.unit.Dp = 29.dp,
) {
    val palette = LocalOneByOnePalette.current
    val source = remember { MutableInteractionSource() }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .height(rowHeight)
            .clip(RoundedCornerShape(3.dp))
            .background(if (selected) palette.accent.copy(alpha = 0.4f) else Color.Transparent)
            .combinedClickable(
                interactionSource = source,
                indication = null,
                onClick = onClick,
                onLongClick = onLongClick,
            )
            .padding(start = 6.dp, end = endPadding),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.width(18.dp), contentAlignment = Alignment.CenterStart) {
            WinIcon(icon, iconTint, 14.dp)
        }
        Text(
            text = name,
            color = nameColor,
            fontSize = 12.5.sp,
            fontWeight = if (nameBold) FontWeight.SemiBold else FontWeight.Normal,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        if (duration.isNotEmpty()) {
            Text(
                text = duration,
                color = palette.fg.copy(alpha = 0.55f),
                fontSize = 12.sp,
                maxLines = 1,
                textAlign = androidx.compose.ui.text.style.TextAlign.End,
                modifier = Modifier
                    .widthIn(min = 44.dp)
                    .padding(start = 6.dp),
            )
        }
    }
}

@Composable
private fun ContextMenuItem(label: String, onClick: () -> Unit) {
    val palette = LocalOneByOnePalette.current
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(34.dp)
            .clip(RoundedCornerShape(3.dp))
            .flatClickable(onClick = onClick)
            .padding(horizontal = 10.dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        Text(label, color = palette.fg, fontSize = 13.sp, maxLines = 1)
    }
}

@Composable
private fun PromptDialog(
    title: String,
    onDismiss: () -> Unit,
    okLabel: String,
    okEnabled: Boolean,
    onOk: () -> Unit,
    content: @Composable () -> Unit,
) {
    val palette = LocalOneByOnePalette.current
    WinOverlay(onOutsideClick = onDismiss, scrim = Color(0x66000000), contentAlignment = Alignment.Center) {
        Column(
            modifier = Modifier
                .padding(16.dp)
                .widthIn(max = 420.dp)
                .fillMaxWidth()
                .floatingShadow(6.dp)
                .clip(RoundedCornerShape(6.dp))
                .background(palette.bg)
                .border(1.dp, palette.subtle, RoundedCornerShape(6.dp))
                .flatClickable { }
                .padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    title,
                    color = palette.fg,
                    fontSize = 15.sp,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.weight(1f),
                )
                WinSmallIconButton(WinIcons.Close, "Close", onClick = onDismiss)
            }
            content()
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End)) {
                WinTextButton("Cancel", primary = false, onClick = onDismiss)
                WinTextButton(okLabel, primary = true, onClick = onOk, enabled = okEnabled)
            }
        }
    }
}

private tailrec fun Context.findHostActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findHostActivity()
    else -> null
}





/** Track seek slider + elapsed / total time. Reads the live position only inside this row. */
@Composable
private fun PlaybackSeekRow(
    playbackState: State<PlaybackUiState>,
    isSeeking: Boolean,
    seekPreview: Float,
    onSeekPreview: (Float) -> Unit,
    onSeekFinished: () -> Unit,
) {
    val palette = LocalOneByOnePalette.current
    val pb = playbackState.value
    val durationF = com.onebyone.player.model.SafeAudio.duration(pb.durationMs).coerceAtLeast(1L).toFloat()
    val sliderPos = if (isSeeking) com.onebyone.player.model.SafeAudio.clampProgress(seekPreview) else com.onebyone.player.model.SafeAudio.progress(pb.positionMs, pb.durationMs)
    val shownMs = if (isSeeking) com.onebyone.player.model.SafeAudio.seekPosition(seekPreview, durationF.let { pb.durationMs }) else pb.positionMs.coerceAtLeast(0L)
    Row(
        modifier = Modifier.fillMaxWidth().padding(top = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        OneByOneSlider(
            value = sliderPos,
            onValueChange = onSeekPreview,
            onValueChangeFinished = onSeekFinished,
            activeColor = palette.accent,
            inactiveColor = palette.subtle,
            thumbColor = palette.accent,
            modifier = Modifier.weight(1f),
        )
        Text(
            text = Formatters.formatDuration(shownMs) + " / " + (if (com.onebyone.player.model.SafeAudio.duration(pb.durationMs) > 0L) Formatters.formatDuration(pb.durationMs) else ""),
            color = palette.fg.copy(alpha = 0.8f),
            fontSize = 12.5.sp,
            maxLines = 1,
            modifier = Modifier.padding(start = 8.dp),
        )
    }
}
