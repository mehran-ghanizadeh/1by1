package com.onebyone.player

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.res.Configuration
import android.graphics.BitmapFactory
import android.graphics.Color as AndroidColor
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.displayCutoutPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import com.onebyone.player.ui.theme.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import com.onebyone.player.audio.PlayerController
import com.onebyone.player.data.AudioTagReader
import com.onebyone.player.model.Formatters
import com.onebyone.player.model.PlaybackUiState
import com.onebyone.player.model.PlayerSettings
import com.onebyone.player.model.RepeatMode
import com.onebyone.player.model.TrackDetails
import com.onebyone.player.ui.cassette.CassetteLabel
import com.onebyone.player.ui.cassette.CassetteModel
import com.onebyone.player.ui.cassette.CassetteMotion
import com.onebyone.player.ui.cassette.CassetteOrientation
import com.onebyone.player.ui.cassette.ExpandedCassette
import com.onebyone.player.ui.cassette.rememberCassetteResources
import com.onebyone.player.ui.cassette.rememberReelAngle
import com.onebyone.player.ui.dancer.DancerCatalog
import com.onebyone.player.ui.dancer.ExpandedDancer
import com.onebyone.player.ui.dancer.DancerTrackTitle
import com.onebyone.player.ui.components.OneByOneSlider
import com.onebyone.player.ui.components.WinIcon
import com.onebyone.player.ui.components.WinIconButton
import com.onebyone.player.ui.components.WinIcons
import com.onebyone.player.ui.components.flatClickable
import com.onebyone.player.ui.theme.LocalOneByOnePalette
import com.onebyone.player.ui.theme.OneByOneFonts
import com.onebyone.player.ui.theme.OneByOnePalette
import com.onebyone.player.ui.theme.OneByOneTheme
import com.onebyone.player.ui.theme.OneByOneThemes
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.lang.ref.WeakReference

/**
 * Full-screen animated cassette view displayed over the Android lockscreen while playing.
 * Automatically dismisses as soon as the user unlocks the phone (ACTION_USER_PRESENT) or
 * taps the close button / Back gesture.
 *
 * Exactly one instance can ever exist: the manifest declares singleInstance with its own
 * taskAffinity, and every launch goes through [launch], which reuses a live instance instead of
 * stacking a new one. Closing always uses finishAndRemoveTask() so nothing lingers in the back stack.
 */
class LockscreenCassetteActivity : ComponentActivity() {

    private lateinit var playerController: PlayerController
    private var unlockReceiverRegistered = false

    private val unlockReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.action == Intent.ACTION_USER_PRESENT) {
                dismissLockscreen()
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Defensive: if another live instance somehow exists, never keep a second one.
        val previous = liveInstance?.get()
        if (previous != null && previous !== this && !previous.isFinishing && !previous.isDestroyed) {
            finish()
            return
        }
        liveInstance = WeakReference(this)
        enableEdgeToEdge()

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
            setShowWhenLocked(true)
            setTurnScreenOn(false)
        } else {
            @Suppress("DEPRECATION")
            window.addFlags(WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED)
        }

        val app = application as OneByOneApplication
        if (!app.settingsFlow.value.lockscreenCassette) {
            dismissLockscreen()
            return
        }

        ContextCompat.registerReceiver(
            this,
            unlockReceiver,
            IntentFilter(Intent.ACTION_USER_PRESENT),
            ContextCompat.RECEIVER_EXPORTED,
        )
        unlockReceiverRegistered = true

        playerController = PlayerController(this) { mutator ->
            app.updateSettings(mutator)
        }
        playerController.initialize(app.settingsFlow.value, applyPlaybackSettings = false)

        setContent {
            val settings by app.settingsFlow.collectAsState()
            val playback by playerController.state.collectAsState()
            val systemDark = isSystemInDarkTheme()

            LaunchedEffect(settings.lockscreenCassette) {
                if (!settings.lockscreenCassette) dismissLockscreen()
            }

            val basePalette = remember(settings.themeName, systemDark) {
                OneByOneThemes.resolve(settings.themeName, systemDark)
            }
            val effectiveDark = settings.amoledCassetteBg || basePalette.isDark

            LaunchedEffect(effectiveDark) {
                val style = if (effectiveDark) {
                    SystemBarStyle.dark(AndroidColor.TRANSPARENT)
                } else {
                    SystemBarStyle.light(AndroidColor.TRANSPARENT, AndroidColor.TRANSPARENT)
                }
                enableEdgeToEdge(statusBarStyle = style, navigationBarStyle = style)
            }

            val fontFamily = remember(settings.englishFont) {
                OneByOneFonts.fontFamilyFor(this, settings.englishFont)
            }
            val persianFontFamily = remember(settings.persianFont) {
                OneByOneFonts.fontFamilyFor(this, settings.persianFont)
            }

            OneByOneTheme(
                themeName = settings.themeName,
                fontFamily = fontFamily,
                persianFontFamily = persianFontFamily,
                uiScale = settings.uiScale,
            ) {
                val activePalette = if (settings.amoledCassetteBg) {
                    amoledOverridePalette(LocalOneByOnePalette.current)
                } else {
                    LocalOneByOnePalette.current
                }
                CompositionLocalProvider(LocalOneByOnePalette provides activePalette) {
                    LockscreenCassetteContent(
                        settings = settings,
                        playback = playback,
                        onTogglePlayPause = { playerController.togglePlayPause() },
                        onStop = { playerController.stop() },
                        onNext = { playerController.next() },
                        onPrevious = { playerController.previous() },
                        onSeekTo = { playerController.seekTo(it) },
                        onCycleRepeat = { playerController.cycleRepeatMode() },
                        onToggleShuffle = { playerController.toggleShuffle() },
                        onDismiss = { dismissLockscreen() },
                    )
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        // singleInstance: a repeated launch is delivered here; keep the existing instance.
        setIntent(intent)
    }

    override fun onResume() {
        super.onResume()
        resumedInstance = this
    }

    override fun onPause() {
        if (resumedInstance === this) resumedInstance = null
        super.onPause()
    }

    override fun onDestroy() {
        if (resumedInstance === this) resumedInstance = null
        if (liveInstance?.get() === this) liveInstance = null
        if (unlockReceiverRegistered) {
            unlockReceiverRegistered = false
            runCatching { unregisterReceiver(unlockReceiver) }
        }
        if (::playerController.isInitialized) {
            playerController.release()
        }
        super.onDestroy()
    }

    /** Closes this lockscreen cassette and removes its (separate) task, so nothing stays stacked. */
    private fun dismissLockscreen() {
        if (!isFinishing) finishAndRemoveTask()
    }

    companion object {
        @Volatile
        private var liveInstance: WeakReference<LockscreenCassetteActivity>? = null

        @Volatile
        private var resumedInstance: LockscreenCassetteActivity? = null

        /** Flags that always route to the single existing lockscreen task / instance. */
        const val LAUNCH_FLAGS: Int =
            Intent.FLAG_ACTIVITY_NEW_TASK or
                Intent.FLAG_ACTIVITY_SINGLE_TOP or
                Intent.FLAG_ACTIVITY_CLEAR_TOP or
                Intent.FLAG_ACTIVITY_REORDER_TO_FRONT

        fun launchIntent(context: Context): Intent =
            Intent(context, LockscreenCassetteActivity::class.java).apply { addFlags(LAUNCH_FLAGS) }

        /** True while a lockscreen cassette instance exists and is not finishing. */
        fun isInstanceAlive(): Boolean {
            val a = liveInstance?.get() ?: return false
            return !a.isFinishing && !a.isDestroyed
        }

        /** True while the lockscreen cassette is the resumed (visible) activity. */
        fun isInstanceResumed(): Boolean {
            val a = resumedInstance ?: return false
            return !a.isFinishing && !a.isDestroyed
        }

        /**
         * Shows the lockscreen cassette. If it is already visible nothing happens; if a live instance
         * exists but is not resumed it is brought to the front through onNewIntent. Combined with
         * launchMode=singleInstance this guarantees at most one instance.
         */
        fun launch(context: Context) {
            if (isInstanceResumed()) return
            context.startActivity(launchIntent(context))
        }
        fun amoledOverridePalette(base: OneByOnePalette): OneByOnePalette = OneByOnePalette(
            bgHex = 0x000000,
            fgHex = 0xECEBF2,
            subtleHex = 0x383842,
            hoverHex = 0x16161B,
            accentHex = base.accentHex,
            isDark = true,
        )
    }
}

@Composable
private fun LockscreenCassetteContent(
    settings: PlayerSettings,
    playback: PlaybackUiState,
    onTogglePlayPause: () -> Unit,
    onStop: () -> Unit,
    onNext: () -> Unit,
    onPrevious: () -> Unit,
    onSeekTo: (Long) -> Unit,
    onCycleRepeat: () -> Unit,
    onToggleShuffle: () -> Unit,
    onDismiss: () -> Unit,
) {
    val palette = LocalOneByOnePalette.current
    val context = LocalContext.current
    val activity = context as? ComponentActivity
    val config = LocalConfiguration.current
    val isLandscape = config.orientation == Configuration.ORIENTATION_LANDSCAPE

    var orientationLocked by rememberSaveable { mutableStateOf(false) }
    DisposableEffect(activity, orientationLocked) {
        activity?.requestedOrientation = CassetteOrientation.requestedOrientation(
            expanded = true,
            locked = orientationLocked,
        )
        onDispose {
            activity?.requestedOrientation = CassetteOrientation.NORMAL
        }
    }

    var seekPreviewFraction by remember { mutableStateOf<Float?>(null) }
    val currentTrack = playback.currentTrack
    val cassetteMotion = when {
        playback.isPlaying -> CassetteMotion.Playing
        currentTrack != null && playback.positionMs > 0L -> CassetteMotion.Paused
        else -> CassetteMotion.Stopped
    }
    val cassetteRes = rememberCassetteResources(currentTrack)
    val progress = CassetteModel.progress(
        positionMs = playback.positionMs,
        durationMs = playback.durationMs,
        seekPreview = seekPreviewFraction,
        stopped = cassetteMotion == CassetteMotion.Stopped,
    )
    val reelAngle = rememberReelAngle(cassetteMotion, playback.speed) { progress }

    var trackTags by remember { mutableStateOf<TrackDetails?>(null) }
    LaunchedEffect(currentTrack?.uri) {
        trackTags = currentTrack?.let { t ->
            withContext(Dispatchers.IO) { try { AudioTagReader.readFullDetails(context, t) } catch (e: kotlinx.coroutines.CancellationException) { throw e } catch (_: Throwable) { null } }
        }
    }

    val coverBitmap = remember(playback.currentArtwork) {
        playback.currentArtwork?.let { bytes ->
            runCatching { BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap() }.getOrNull()
        }
    }

    val label = currentTrack?.let { t ->
        val tags = trackTags?.takeIf { it.uri == t.uri || it.displayName == t.displayName }
        val lines = CassetteModel.labelLines(
            t.displayName,
            tags?.title,
            tags?.artist?.takeIf { it.isNotBlank() } ?: t.artist,
        )
        lines?.let { (l1, l2) -> CassetteLabel(l1, l2, coverBitmap) }
    }

    val bgColor = if (settings.amoledCassetteBg) Color.Black else palette.bg
    val repeatOn = playback.repeatMode != RepeatMode.OFF

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(bgColor)
            .statusBarsPadding()
            .navigationBarsPadding()
            .then(if (isLandscape) Modifier.displayCutoutPadding() else Modifier)
            .padding(
                horizontal = if (isLandscape) 2.dp else 10.dp,
                vertical = if (isLandscape) 2.dp else 8.dp,
            ),
    ) {
        // Cassette canvas area (maximised in landscape)
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f)
                .padding(if (isLandscape) 2.dp else 6.dp),
        ) {
            if (DancerCatalog.isDancer(settings.dancerId)) {
                // Dancer layout: title on top, bottom-aligned dancer with a soft contact shadow under
                // its feet; the seek slider follows directly below this stage and the transport
                // buttons sit underneath the slider.
                Column(modifier = Modifier.fillMaxSize()) {
                    val dancerTags = trackTags?.takeIf { t -> currentTrack?.let { t.uri == it.uri || t.displayName == it.displayName } == true }
                    DancerTrackTitle(
                        title = dancerTags?.title?.takeIf { it.isNotBlank() } ?: currentTrack?.displayName ?: "Ready",
                        subtitle = dancerTags?.artist?.takeIf { it.isNotBlank() } ?: currentTrack?.artist.orEmpty(),
                    )
                    ExpandedDancer(
                        dancerId = DancerCatalog.dancerForHash(cassetteRes?.hash),
                        motion = cassetteMotion,
                        playbackSpeed = playback.speed,
                        showShadow = !settings.amoledCassetteBg,
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f),
                    )
                }
            } else if (cassetteRes != null) {
                ExpandedCassette(
                    res = cassetteRes,
                    progress = progress,
                    angleDeg = reelAngle,
                    label = label,
                    showShadow = !settings.amoledCassetteBg,
                    modifier = Modifier.fillMaxSize(),
                )
            }

            // Top-right controls: orientation lock + dismiss
            Row(
                modifier = Modifier.align(Alignment.TopEnd),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(
                    modifier = Modifier
                        .size(32.dp)
                        .clip(RoundedCornerShape(4.dp))
                        .background(if (orientationLocked) palette.accent.copy(alpha = 0.16f) else bgColor.copy(alpha = 0.78f))
                        .border(1.dp, if (orientationLocked) palette.accent.copy(alpha = 0.7f) else palette.subtle, RoundedCornerShape(4.dp))
                        .flatClickable { orientationLocked = CassetteOrientation.toggleLock(orientationLocked) },
                    contentAlignment = Alignment.Center,
                ) {
                    WinIcon(
                        if (orientationLocked) WinIcons.OrientationLock else WinIcons.ScreenRotation,
                        if (orientationLocked) palette.accent else palette.fg,
                        17.dp,
                        contentDescription = if (orientationLocked) "Unlock orientation" else "Lock orientation",
                    )
                }
                Box(
                    modifier = Modifier
                        .size(32.dp)
                        .clip(RoundedCornerShape(4.dp))
                        .background(bgColor.copy(alpha = 0.78f))
                        .border(1.dp, palette.subtle, RoundedCornerShape(4.dp))
                        .flatClickable(onClick = onDismiss),
                    contentAlignment = Alignment.Center,
                ) {
                    WinIcon(
                        WinIcons.Close,
                        palette.fg,
                        16.dp,
                        contentDescription = "Close lockscreen cassette",
                    )
                }
            }
        }

        // Compact seek slider + transport controls
        val displayPosMs = seekPreviewFraction?.let { com.onebyone.player.model.SafeAudio.seekPosition(it, playback.durationMs) } ?: playback.positionMs
        // Dancers always stack: seek slider directly under the feet, transport buttons underneath it.
        if (isLandscape && !DancerCatalog.isDancer(settings.dancerId)) {
            // Extra-compact single-band footer in landscape so the cassette gets maximum height & width.
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 6.dp, vertical = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                WinIconButton(WinIcons.Prev, "Previous", onPrevious, side = 30.dp, iconSize = 15.dp)
                WinIconButton(
                    if (playback.isPlaying) WinIcons.Pause else WinIcons.Play,
                    if (playback.isPlaying) "Pause" else "Play",
                    onTogglePlayPause,
                    side = 32.dp,
                    iconSize = 17.dp,
                )
                WinIconButton(WinIcons.Stop, "Stop", onStop, side = 30.dp, iconSize = 15.dp)
                WinIconButton(WinIcons.Next, "Next", onNext, side = 30.dp, iconSize = 15.dp)
                WinIconButton(
                    if (playback.repeatMode == RepeatMode.ONE) WinIcons.RepeatOne else WinIcons.RepeatAll,
                    "Repeat",
                    onCycleRepeat,
                    side = 30.dp,
                    iconSize = 15.dp,
                    tint = if (repeatOn) palette.accent else palette.fg,
                    iconAlpha = if (repeatOn) 1f else 0.55f,
                    underline = repeatOn,
                )
                WinIconButton(
                    WinIcons.Shuffle,
                    "Shuffle",
                    onToggleShuffle,
                    side = 30.dp,
                    iconSize = 15.dp,
                    tint = if (playback.shuffle) palette.accent else palette.fg,
                    iconAlpha = if (playback.shuffle) 1f else 0.55f,
                    underline = playback.shuffle,
                )
                Spacer(Modifier.width(4.dp))
                Text(
                    text = Formatters.formatDuration(displayPosMs),
                    color = palette.fg.copy(alpha = 0.75f),
                    fontSize = 11.sp,
                )
                OneByOneSlider(
                    value = progress,
                    onValueChange = { frac ->
                        seekPreviewFraction = frac
                        if (com.onebyone.player.model.SafeAudio.duration(playback.durationMs) > 0L) {
                            onSeekTo(com.onebyone.player.model.SafeAudio.seekPosition(frac, playback.durationMs))
                        }
                        seekPreviewFraction = null
                    },
                    activeColor = palette.accent,
                    inactiveColor = palette.subtle,
                    modifier = Modifier.weight(1f),
                )
                Text(
                    text = if (com.onebyone.player.model.SafeAudio.duration(playback.durationMs) > 0L) Formatters.formatDuration(playback.durationMs) else "",
                    color = palette.fg.copy(alpha = 0.75f),
                    fontSize = 11.sp,
                )
            }
        } else {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 4.dp, vertical = 4.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        text = Formatters.formatDuration(displayPosMs),
                        color = palette.fg.copy(alpha = 0.75f),
                        fontSize = 11.5.sp,
                    )
                    OneByOneSlider(
                        value = progress,
                        onValueChange = { frac ->
                            seekPreviewFraction = frac
                            if (com.onebyone.player.model.SafeAudio.duration(playback.durationMs) > 0L) {
                                onSeekTo(com.onebyone.player.model.SafeAudio.seekPosition(frac, playback.durationMs))
                            }
                            seekPreviewFraction = null
                        },
                        activeColor = palette.accent,
                        inactiveColor = palette.subtle,
                        modifier = Modifier.weight(1f),
                    )
                    Text(
                        text = if (com.onebyone.player.model.SafeAudio.duration(playback.durationMs) > 0L) Formatters.formatDuration(playback.durationMs) else "",
                        color = palette.fg.copy(alpha = 0.75f),
                        fontSize = 11.5.sp,
                    )
                }
                Spacer(Modifier.height(6.dp))
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceEvenly,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    WinIconButton(WinIcons.Prev, "Previous", onPrevious, side = 36.dp, iconSize = 17.dp)
                    WinIconButton(
                        if (playback.isPlaying) WinIcons.Pause else WinIcons.Play,
                        if (playback.isPlaying) "Pause" else "Play",
                        onTogglePlayPause,
                        side = 40.dp,
                        iconSize = 20.dp,
                    )
                    WinIconButton(WinIcons.Stop, "Stop", onStop, side = 36.dp, iconSize = 17.dp)
                    WinIconButton(WinIcons.Next, "Next", onNext, side = 36.dp, iconSize = 17.dp)
                    WinIconButton(
                        if (playback.repeatMode == RepeatMode.ONE) WinIcons.RepeatOne else WinIcons.RepeatAll,
                        "Repeat",
                        onCycleRepeat,
                        side = 36.dp,
                        iconSize = 17.dp,
                        tint = if (repeatOn) palette.accent else palette.fg,
                        iconAlpha = if (repeatOn) 1f else 0.55f,
                        underline = repeatOn,
                    )
                    WinIconButton(
                        WinIcons.Shuffle,
                        "Shuffle",
                        onToggleShuffle,
                        side = 36.dp,
                        iconSize = 17.dp,
                        tint = if (playback.shuffle) palette.accent else palette.fg,
                        iconAlpha = if (playback.shuffle) 1f else 0.55f,
                        underline = playback.shuffle,
                    )
                }
            }
        }
    }
}

