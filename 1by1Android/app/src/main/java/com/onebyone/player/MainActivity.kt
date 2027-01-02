package com.onebyone.player

import android.Manifest
import android.app.KeyguardManager
import android.content.Context
import android.content.Intent
import android.view.WindowManager
import android.content.pm.PackageManager
import android.graphics.Color as AndroidColor
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.Settings
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import androidx.lifecycle.lifecycleScope
import com.onebyone.player.audio.PlayerController
import com.onebyone.player.data.AudioTagReader
import com.onebyone.player.data.FolderRepository
import com.onebyone.player.data.IncomingAudioIntentResolver
import com.onebyone.player.data.IncomingAudioItem
import com.onebyone.player.data.FolderScanResult
import com.onebyone.player.data.StorageRootHelper
import com.onebyone.player.model.BreadcrumbSegment
import com.onebyone.player.model.ListItemHeight
import com.onebyone.player.model.PlayerSettings
import com.onebyone.player.model.TrackDetails
import com.onebyone.player.model.TrackItem
import com.onebyone.player.ui.MainScreen
import com.onebyone.player.ui.dancer.DancerCatalog
import com.onebyone.player.ui.theme.OneByOneFonts
import com.onebyone.player.ui.theme.OneByOneTheme
import com.onebyone.player.ui.theme.OneByOneThemes
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

class MainActivity : ComponentActivity() {

    private lateinit var folderRepository: FolderRepository
    private lateinit var playerController: PlayerController

    private var settingsState by mutableStateOf(PlayerSettings())
    private var cassetteExpandedState by mutableStateOf(false)
    private var cassetteOrientationLockedState = false
    private var scanResultState by mutableStateOf(
        FolderScanResult(
            currentPathOrUri = "",
            isSaf = false,
            breadcrumbs = emptyList(),
            parentPathOrUri = null,
            folders = emptyList(),
            tracks = emptyList(),
        )
    )
    private var activeTrackDetailsState by mutableStateOf<TrackDetails?>(null)
    private var hasStoragePermissionState by mutableStateOf(false)
    private var safStack: List<BreadcrumbSegment> = emptyList()
    private var metadataJob: Job? = null
    private var folderLoadJob: Job? = null
    private lateinit var incomingResolver: IncomingAudioIntentResolver
    /** Incoming "Open with"/"Share" intent whose folder could not be resolved yet (e.g. waiting for storage permission). */
    private var deferredIncomingIntent: Intent? = null
    private var revealTrackIdState by mutableStateOf<String?>(null)
    private var revealRequestState by mutableStateOf(0)
    private var hasAutoRequestedStoragePermission = false

    private val permissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions()
    ) {
        hasStoragePermissionState = checkAudioStoragePermission()
        val deferred = deferredIncomingIntent
        if (deferred != null && hasStoragePermissionState) {
            deferredIncomingIntent = null
            handleIncomingIntent(deferred, markConsumed = false)
        } else if (hasStoragePermissionState && !scanResultState.isSaf) {
            val target = settingsState.lastFolderPath.ifBlank { folderRepository.defaultStartDirectory() }
            loadFileSystemFolder(target)
        }
    }



    private val soundFontPickerLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocument()
    ) { uri: Uri? ->
        if (uri != null) {
            try {
                contentResolver.takePersistableUriPermission(
                    uri,
                    Intent.FLAG_GRANT_READ_URI_PERMISSION,
                )
            } catch (_: Throwable) {
            }
            val app = application as OneByOneApplication
            lifecycleScope.launch {
                val validName = withContext(Dispatchers.IO) {
                    app.soundFontManager.validateSoundFontUri(uri)
                }
                if (validName != null) {
                    app.soundFontManager.setSoundFontUri(uri.toString())
                    updateSettings {
                        copy(soundFontUri = uri.toString(), soundFontName = validName)
                    }
                    Toast.makeText(this@MainActivity, "SoundFont loaded: $validName", Toast.LENGTH_SHORT).show()
                } else {
                    Toast.makeText(this@MainActivity, "Selected file is not a valid .sf2 SoundFont", Toast.LENGTH_LONG).show()
                }
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()

        val app = application as OneByOneApplication
        folderRepository = FolderRepository(this)
        incomingResolver = IncomingAudioIntentResolver(this)
        settingsState = app.settingsRepository.load()
        // Restore the view mode of the previous launch before the first frame, so the status/navigation
        // bar styling (e.g. AMOLED cassette background) is right when launching straight into the cassette.
        val savedViewMode = app.settingsRepository.loadViewMode()
        cassetteExpandedState = savedViewMode.cassetteExpanded
        cassetteOrientationLockedState = savedViewMode.orientationLocked
        hasStoragePermissionState = checkAudioStoragePermission()

        playerController = PlayerController(this) { mutator ->
            updateSettings(mutator)
        }
        playerController.initialize(settingsState)
        // Cold launch: bring back the last track / queue / position, paused (unless the service is still
        // playing, or an incoming "Open with" intent starts something else).
        playerController.restoreSavedSessionIfIdle()

        val startPath = settingsState.lastFolderPath.ifBlank { StorageRootHelper.ROOT_ID }
        loadFileSystemFolder(startPath)

        if (!hasStoragePermissionState && !hasAutoRequestedStoragePermission) {
            hasAutoRequestedStoragePermission = true
            requestStorageAndNotificationPermissions()
        } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            permissionLauncher.launch(arrayOf(Manifest.permission.POST_NOTIFICATIONS))
        }

        // Don't replay an already-handled launch intent after recreation (e.g. rotation).
        val alreadyConsumed = intent?.getBooleanExtra(EXTRA_INCOMING_CONSUMED, false) == true
        if (!(savedInstanceState != null && alreadyConsumed)) {
            handleIncomingIntent(intent)
        }

        setContent {
            // Single source of truth for settings: the application flow, so every settings change
            // (fonts, theme, ...) reaches the theme and the UI even if it was made outside this activity.
            val settingsState by app.settingsFlow.collectAsState()
            val playbackState = playerController.state.collectAsState()
            val playback by playbackState
            val systemDark = isSystemInDarkTheme()
            val activePalette = remember(settingsState.themeName, systemDark) {
                OneByOneThemes.resolve(settingsState.themeName, systemDark)
            }

            LaunchedEffect(settingsState.lockscreenCassette, playback.isPlaying) {
                setShowWhenLockedCompat(settingsState.lockscreenCassette && playback.isPlaying)
            }

            val effectiveDarkBars = activePalette.isDark || (cassetteExpandedState && settingsState.amoledCassetteBg)
            LaunchedEffect(effectiveDarkBars) {
                val style = if (effectiveDarkBars) {
                    SystemBarStyle.dark(AndroidColor.TRANSPARENT)
                } else {
                    SystemBarStyle.light(AndroidColor.TRANSPARENT, AndroidColor.TRANSPARENT)
                }
                enableEdgeToEdge(statusBarStyle = style, navigationBarStyle = style)
            }

            val fontFamily = remember(settingsState.englishFont) {
                OneByOneFonts.fontFamilyFor(this, settingsState.englishFont)
            }
            val persianFontFamily = remember(settingsState.persianFont) {
                OneByOneFonts.fontFamilyFor(this, settingsState.persianFont)
            }

            OneByOneTheme(
                themeName = settingsState.themeName,
                fontFamily = fontFamily,
                persianFontFamily = persianFontFamily,
                uiScale = settingsState.uiScale,
            ) {
                MainScreen(
                    settings = settingsState,
                    playbackState = playbackState,
                    breadcrumbs = scanResultState.breadcrumbs,
                    canNavigateUp = scanResultState.parentPathOrUri != null,
                    folders = scanResultState.folders,
                    tracks = scanResultState.tracks,
                    isSafMode = scanResultState.isSaf,
                    hasStoragePermission = hasStoragePermissionState,
                    activeTrackDetails = activeTrackDetailsState,
                    revealTrackId = revealTrackIdState,
                    revealRequest = revealRequestState,
                    onNavigateUp = {
                        val parent = scanResultState.parentPathOrUri ?: return@MainScreen
                        if (scanResultState.isSaf) {
                            val newStack = if (safStack.size > 1) safStack.dropLast(1) else safStack
                            loadSafFolder(parent, newStack)
                        } else {
                            loadFileSystemFolder(parent)
                        }
                    },
                    onBreadcrumbClick = { seg ->
                        if (seg.isSaf) {
                            val idx = safStack.indexOfFirst { it.pathOrUri == seg.pathOrUri }
                            val newStack = if (idx >= 0) safStack.take(idx + 1) else listOf(seg)
                            loadSafFolder(seg.pathOrUri, newStack)
                        } else {
                            loadFileSystemFolder(seg.pathOrUri)
                        }
                    },
                    onFolderClick = { folder ->
                        if (folder.isSaf) {
                            val nextStack = safStack + BreadcrumbSegment(folder.name, folder.pathOrUri, isSaf = true)
                            loadSafFolder(folder.pathOrUri, nextStack)
                        } else {
                            loadFileSystemFolder(folder.pathOrUri)
                        }
                    },
                    onTrackClick = { index ->
                        playerController.playTracks(scanResultState.tracks, index)
                    },
                    onTrackPlayNext = { track ->
                        playerController.playNextInQueue(track)
                    },
                    onTrackShare = { track -> shareTrack(track) },
                    onTrackRename = { track, newName -> renameTrack(track, newName) },
                    onTrackDelete = { track -> deleteTrack(track) },
                    onRequestTrackDetails = { track -> openTrackDetails(track) },
                    onDismissTrackDetails = { activeTrackDetailsState = null },
                    onTogglePlayPause = { playerController.togglePlayPause() },
                    onStop = { playerController.stop() },
                    onNext = { playerController.next() },
                    onPrevious = { playerController.previous() },
                    onSeekTo = { playerController.seekTo(it) },
                    onVolumeChange = { playerController.setVolume(it) },
                    onToggleMute = { playerController.toggleMute() },
                    onCycleRepeat = { playerController.cycleRepeatMode() },
                    onToggleShuffle = { playerController.toggleShuffle() },
                    onToggleEq = { playerController.setEqEnabled(it) },
                    onEqBandChange = { idx, db -> playerController.setEqBand(idx, db) },
                    onEqPresetSelect = { playerController.applyEqPreset(it) },
                    onEqReset = { playerController.resetEq() },
                    // While dragging only the UI state follows the finger; player + storage are updated on release.
                    onSpeedChange = { s -> playerController.previewSpeedAndPitch(s, playbackState.value.pitch) },
                    onPitchChange = { p -> playerController.previewSpeedAndPitch(playbackState.value.speed, p) },
                    onSpeedPitchChangeFinished = { playerController.commitSpeedAndPitch() },
                    onResetSpeedPitch = { playerController.setSpeedAndPitch(1.0f, 1.0f) },
                    onSelectTheme = { name ->
                        updateSettings { copy(themeName = name) }
                        playerController.refreshNotificationArtwork()
                    },
                    onSelectEnglishFont = { font -> updateSettings { copy(englishFont = font) } },
                    onSelectPersianFont = { font -> updateSettings { copy(persianFont = font) } },
                    onUiScaleChange = { scale -> updateSettings { copy(uiScale = scale.coerceIn(0.8f, 1.4f)) } },
                    onListItemHeightChange = { pct -> updateSettings { copy(listItemHeightPct = ListItemHeight.sanitize(pct)) } },
                    onOpenStorageRoot = {
                        updateSettings { copy(lastSafTreeUri = "") }
                        loadFileSystemFolder(StorageRootHelper.ROOT_ID)
                    },
                    onRequestStoragePermission = { requestStorageAndNotificationPermissions() },
                    onPickSoundFont = { soundFontPickerLauncher.launch(arrayOf("*/*")) },
                    onSelectDancer = { id ->
                        updateSettings { copy(dancerId = DancerCatalog.sanitize(id)) }
                    },
                    onSelectNotificationArtwork = { mode ->
                        updateSettings { copy(notificationArtwork = mode) }
                        playerController.refreshNotificationArtwork()
                    },
                    onToggleLockscreenCassette = { enabled ->
                        updateSettings { copy(lockscreenCassette = enabled) }
                    },
                    onToggleAmoledCassetteBg = { enabled ->
                        updateSettings { copy(amoledCassetteBg = enabled) }
                    },
                    onToggleHeadsetAutoPlay = { enabled ->
                        updateSettings { copy(headsetAutoPlay = enabled) }
                    },
                    onCloseActivity = {
                        // Quick double-Back: close the UI only; PlaybackService keeps playing in the background.
                        if (::playerController.isInitialized) playerController.persistPlaybackPosition()
                        finish()
                    },
                    onExitApp = { exitAppCompletely() },
                    onExpandedCassetteChanged = { expanded ->
                        cassetteExpandedState = expanded
                    },
                    initialCassetteExpanded = savedViewMode.cassetteExpanded,
                    initialOrientationLocked = savedViewMode.orientationLocked,
                    onViewModeChanged = { expanded, locked ->
                        cassetteExpandedState = expanded
                        cassetteOrientationLockedState = locked
                        app.settingsRepository.saveViewMode(expanded, locked)
                    },
                    onResetSoundFont = {
                        app.soundFontManager.setSoundFontUri("")
                        updateSettings { copy(soundFontUri = "", soundFontName = "") }
                        Toast.makeText(this, "Using built-in GM Synth", Toast.LENGTH_SHORT).show()
                    },
                )
            }
        }
    }

    override fun onResume() {
        super.onResume()
        val km = getSystemService(Context.KEYGUARD_SERVICE) as? KeyguardManager
        if (km?.isKeyguardLocked == true &&
            settingsState.lockscreenCassette &&
            ::playerController.isInitialized &&
            playerController.state.value.isPlaying
        ) {
            runCatching {
                LockscreenCassetteActivity.launch(this)
            }
        }
        val grantedNow = checkAudioStoragePermission()
        val wasGranted = hasStoragePermissionState
        hasStoragePermissionState = grantedNow
        if (grantedNow && !wasGranted) {
            val deferred = deferredIncomingIntent
            if (deferred != null) {
                deferredIncomingIntent = null
                handleIncomingIntent(deferred, markConsumed = false)
            } else {
                val target = scanResultState.currentPathOrUri.ifBlank {
                    settingsState.lastFolderPath.ifBlank { StorageRootHelper.ROOT_ID }
                }
                loadFileSystemFolder(target)
            }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
            ) {
                permissionLauncher.launch(arrayOf(Manifest.permission.POST_NOTIFICATIONS))
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleIncomingIntent(intent)
    }

    /** Settings -> Integration -> Exit: save state, stop playback and the media service, close the whole app. */
    private fun exitAppCompletely() {
        if (::playerController.isInitialized) {
            playerController.persistPlaybackSession()
            playerController.stop()
        }
        // Ask the playback service to stop the player, drop the media notification and stop itself.
        runCatching {
            startService(Intent(this, com.onebyone.player.audio.PlaybackService::class.java).setAction(com.onebyone.player.audio.PlaybackService.ACTION_EXIT))
        }
        runCatching { stopService(Intent(this, com.onebyone.player.audio.PlaybackService::class.java)) }
        runCatching { finishAffinity() }
        runCatching { finishAndRemoveTask() }
    }

    override fun onStop() {
        // Remember the exact position when the app goes to the background.
        if (::playerController.isInitialized) playerController.persistPlaybackPosition()
        super.onStop()
    }

    override fun onDestroy() {
        metadataJob?.cancel()
        playerController.release()
        super.onDestroy()
    }

    private fun shareTrack(track: TrackItem) {
        try {
            val shareUri: Uri = if (track.filePath != null) {
                FileProvider.getUriForFile(
                    this,
                    "${applicationContext.packageName}.fileprovider",
                    File(track.filePath),
                )
            } else {
                Uri.parse(track.uri)
            }
            val sendIntent = Intent(Intent.ACTION_SEND).apply {
                type = "audio/*"
                putExtra(Intent.EXTRA_STREAM, shareUri)
                putExtra(Intent.EXTRA_SUBJECT, track.displayName)
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
            startActivity(Intent.createChooser(sendIntent, "Share audio"))
        } catch (t: Throwable) {
            Toast.makeText(this, "Unable to share: ${t.message ?: "error"}", Toast.LENGTH_SHORT).show()
        }
    }

    private fun renameTrack(track: TrackItem, newName: String) {
        lifecycleScope.launch {
            val result = folderRepository.renameTrack(track, newName)
            result.onSuccess { renamed ->
                val updatedTracks = scanResultState.tracks
                    .map { if (it.id == track.id) renamed else it }
                    .sortedBy { it.displayName.lowercase() }
                scanResultState = scanResultState.copy(tracks = updatedTracks)
                playerController.updateTrackAfterRename(track.id, renamed)
                Toast.makeText(this@MainActivity, "Renamed to ${renamed.displayName}", Toast.LENGTH_SHORT).show()
            }.onFailure { err ->
                Toast.makeText(this@MainActivity, err.message ?: "Rename failed", Toast.LENGTH_LONG).show()
            }
        }
    }

    private fun deleteTrack(track: TrackItem) {
        lifecycleScope.launch {
            val result = folderRepository.deleteTrack(track)
            result.onSuccess {
                val updatedTracks = scanResultState.tracks.filterNot { it.id == track.id }
                scanResultState = scanResultState.copy(tracks = updatedTracks)
                playerController.removeTrackFromQueue(track.id)
                Toast.makeText(this@MainActivity, "Deleted ${track.displayName}", Toast.LENGTH_SHORT).show()
            }.onFailure { err ->
                Toast.makeText(this@MainActivity, err.message ?: "Delete failed", Toast.LENGTH_LONG).show()
            }
        }
    }

    private fun openTrackDetails(track: TrackItem) {
        lifecycleScope.launch {
            val details = withContext(Dispatchers.IO) {
                try {
                    AudioTagReader.readFullDetails(this@MainActivity, track)
                } catch (e: kotlinx.coroutines.CancellationException) {
                    throw e
                } catch (_: Throwable) {
                    com.onebyone.player.model.TrackDetails(
                        displayName = track.displayName,
                        extension = track.extension,
                        durationMs = com.onebyone.player.model.SafeAudio.duration(track.durationMs),
                        sizeBytes = track.sizeBytes,
                        filePath = track.filePath,
                        uri = track.uri,
                    )
                }
            }
            activeTrackDetailsState = details
        }
    }

    /**
     * Handles "Open with" (ACTION_VIEW) and "Share to 1by1" (ACTION_SEND / ACTION_SEND_MULTIPLE).
     * Opens the file's parent folder in the browser when it can be resolved, and starts playback
     * immediately. Playback goes through PlayerController, which queues the request until the
     * MediaController is connected, so cold launches never drop the intent.
     */
    private fun handleIncomingIntent(intent: Intent?, markConsumed: Boolean = true) {
        if (intent == null || !incomingResolver.isIncomingAudioIntent(intent)) return
        if (markConsumed) intent.putExtra(EXTRA_INCOMING_CONSUMED, true)
        lifecycleScope.launch {
            val allowLookup = checkAudioStoragePermission()
            val resolution = withContext(Dispatchers.IO) {
                incomingResolver.resolve(intent, allowMediaStoreLookup = allowLookup)
            }
            if (resolution == null || resolution.items.isEmpty()) {
                Toast.makeText(this@MainActivity, "No audio file found in the request", Toast.LENGTH_SHORT).show()
                return@launch
            }
            val parent = resolution.parentFolder
            if (parent != null) {
                deferredIncomingIntent = null
                openFolderAndPlayIncoming(parent, resolution.items, resolution.startIndex)
            } else {
                // Parent folder unknown or not accessible (opaque content:// URI, e.g. a messenger cache):
                // still play the received item(s) directly.
                playIncomingItemsDirectly(resolution.items)
                if (!allowLookup && resolution.items.any { it.localFile == null }) {
                    // Retry folder resolution once the user grants storage permission.
                    deferredIncomingIntent = Intent(intent).apply { action = intent.action }
                }
            }
        }
    }

    private suspend fun openFolderAndPlayIncoming(parent: File, items: List<IncomingAudioItem>, startIndex: Int) {
        metadataJob?.cancel()
        folderLoadJob?.cancel()
        val res = folderRepository.scanFileSystemFolder(parent.absolutePath)
        safStack = emptyList()
        scanResultState = res
        updateSettings { copy(lastFolderPath = res.currentPathOrUri, lastSafTreeUri = "") }
        enrichTracksInBackground(res)

        val tracks = res.tracks
        val paths = tracks.map { it.filePath }
        val names = tracks.map { it.displayName }
        val first = items[startIndex.coerceIn(0, items.lastIndex)]
        val idx = IncomingAudioIntentResolver.indexOfTrackInFolder(
            paths, names, first.localFile?.absolutePath, first.displayName,
        )
        if (idx >= 0) {
            // Same behaviour as tapping the track: the whole folder becomes the queue.
            playerController.playTracks(tracks, idx)
            revealTrack(tracks[idx].id)
        } else {
            val t = first.toTrackItem()
            playerController.playSingleExternal(t)
            enrichIncoming(t)
        }
    }

    private fun playIncomingItemsDirectly(items: List<IncomingAudioItem>) {
        val tracks = items.map { it.toTrackItem() }
        if (tracks.isEmpty()) return
        playerController.playTracks(tracks, 0)
        tracks.forEach { enrichIncoming(it) }
    }

    private fun enrichIncoming(track: TrackItem) {
        lifecycleScope.launch {
            try {
                val enriched = folderRepository.enrichTrackMetadata(track)
                playerController.updateTrackMetadataInQueue(enriched)
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Throwable) {
                android.util.Log.w("1by1", "Unable to read track metadata", e)
            }
        }
    }

    private fun revealTrack(trackId: String) {
        revealTrackIdState = trackId
        revealRequestState += 1
    }

    private fun loadFileSystemFolder(path: String) {
        metadataJob?.cancel()
        folderLoadJob?.cancel()
        folderLoadJob = lifecycleScope.launch {
            val res = folderRepository.scanFileSystemFolder(path)
            scanResultState = res
            updateSettings { copy(lastFolderPath = res.currentPathOrUri, lastSafTreeUri = "") }
            enrichTracksInBackground(res)
        }
    }

    private fun loadSafFolder(treeUri: String, stack: List<BreadcrumbSegment>) {
        metadataJob?.cancel()
        folderLoadJob?.cancel()
        folderLoadJob = lifecycleScope.launch {
            val res = folderRepository.scanSafFolder(treeUri, stack)
            safStack = res.breadcrumbs
            scanResultState = res
            enrichTracksInBackground(res)
        }
    }

    private fun enrichTracksInBackground(scan: FolderScanResult) {
        val currentFolder = scan.currentPathOrUri
        metadataJob = lifecycleScope.launch {
            val mutable = scan.tracks.toMutableList()
            for (i in mutable.indices) {
              try {
                val item = mutable[i]
                if (com.onebyone.player.model.SafeAudio.duration(item.durationMs) > 0L && item.bitrateKbps > 0 && item.artist.isNotEmpty()) continue
                val enriched = folderRepository.enrichTrackMetadata(item)
                if (enriched != item && scanResultState.currentPathOrUri == currentFolder) {
                    mutable[i] = enriched
                    scanResultState = scanResultState.copy(tracks = mutable.toList())
                    playerController.updateTrackMetadataInQueue(enriched)
                }
              } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
              } catch (e: Throwable) {
                android.util.Log.w("1by1", "Unable to read track metadata", e)
              }
            }
        }
    }

    private fun setShowWhenLockedCompat(show: Boolean) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
            setShowWhenLocked(show)
        } else {
            @Suppress("DEPRECATION")
            if (show) {
                window.addFlags(WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED)
            } else {
                window.clearFlags(WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED)
            }
        }
    }

    private fun updateSettings(mutator: PlayerSettings.() -> PlayerSettings) {
        val updated = (application as OneByOneApplication).updateSettings(mutator)
        settingsState = updated
    }

    companion object {
        private const val EXTRA_INCOMING_CONSUMED = "com.onebyone.player.extra.INCOMING_CONSUMED"
    }

    private fun checkAudioStoragePermission(): Boolean {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Environment.isExternalStorageManager()
        } else {
            ContextCompat.checkSelfPermission(
                this,
                Manifest.permission.READ_EXTERNAL_STORAGE,
            ) == PackageManager.PERMISSION_GRANTED
        }
    }

    private fun requestStorageAndNotificationPermissions() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            if (!Environment.isExternalStorageManager()) {
                val appIntent = Intent(
                    Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                    Uri.parse("package:$packageName"),
                )
                try {
                    startActivity(appIntent)
                } catch (_: Throwable) {
                    try {
                        startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION))
                    } catch (_: Throwable) {
                        Toast.makeText(
                            this,
                            "Please grant All Files Access in Settings",
                            Toast.LENGTH_LONG,
                        ).show()
                    }
                }
                return
            }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
            ) {
                permissionLauncher.launch(arrayOf(Manifest.permission.POST_NOTIFICATIONS))
            }
        } else {
            permissionLauncher.launch(arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE))
        }
    }
}



