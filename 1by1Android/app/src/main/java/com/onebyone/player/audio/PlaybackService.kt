package com.onebyone.player.audio

import android.app.KeyguardManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.res.Configuration
import android.net.Uri
import androidx.core.content.ContextCompat
import androidx.media3.common.Player
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackParameters
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.audio.AudioSink
import androidx.media3.exoplayer.audio.DefaultAudioSink
import androidx.media3.exoplayer.audio.DefaultAudioTrackBufferSizeProvider
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.session.LibraryResult
import androidx.media3.session.MediaLibraryService
import androidx.media3.session.MediaSession
import com.google.common.collect.ImmutableList
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import com.google.common.util.concurrent.SettableFuture
import com.onebyone.player.LockscreenCassetteActivity
import com.onebyone.player.MainActivity
import com.onebyone.player.OneByOneApplication
import com.onebyone.player.ui.cassette.CassetteNotificationArt
import com.onebyone.player.ui.cassette.NotificationArtworkSelector
import com.onebyone.player.ui.theme.OneByOneThemes
import com.onebyone.player.audio.midi.MidiAwareDataSourceFactory
import com.onebyone.player.data.AudioTagReader
import com.onebyone.player.data.FolderRepository
import com.onebyone.player.model.TrackItem
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import java.io.File

class PlaybackService : MediaLibraryService() {
    private var mediaLibrarySession: MediaLibrarySession? = null
    private var exoPlayer: ExoPlayer? = null
    private var audioRouteMonitor: AudioRouteMonitor? = null
    private var screenReceiverRegistered = false
    private lateinit var folderRepository: FolderRepository
    private var playbackErrorHandler: PlaybackErrorHandler? = null
    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val mainScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    private val screenReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            val action = intent?.action ?: return
            if (action != Intent.ACTION_SCREEN_OFF && action != Intent.ACTION_SCREEN_ON) return
            val app = application as? OneByOneApplication ?: return
            val player = exoPlayer ?: return
            if (!app.settingsFlow.value.lockscreenCassette || !player.isPlaying) return
            val km = getSystemService(Context.KEYGUARD_SERVICE) as? KeyguardManager
            if (action == Intent.ACTION_SCREEN_ON && km?.isKeyguardLocked != true) return
            runCatching {
                LockscreenCassetteActivity.launch(this@PlaybackService)
            }
        }
    }

    // In-memory cache of last browsed folder tracks so Android Auto track selection plays with full queue
    @Volatile
    private var lastBrowsedTracks: List<TrackItem> = emptyList()

    @OptIn(UnstableApi::class)
    override fun onCreate() {
        super.onCreate()
        val app = application as OneByOneApplication
        folderRepository = FolderRepository(this)
        val eqProcessor = TenBandEqAudioProcessor(app.eqParams)

        val bufferSizeProvider = DefaultAudioTrackBufferSizeProvider.Builder()
            .setMinPcmBufferDurationUs(LOW_LATENCY_MIN_PCM_BUFFER_US)
            .setMaxPcmBufferDurationUs(LOW_LATENCY_MAX_PCM_BUFFER_US)
            .setPcmBufferMultiplicationFactor(LOW_LATENCY_PCM_BUFFER_FACTOR)
            .build()

        val renderersFactory = object : DefaultRenderersFactory(this) {
            override fun buildAudioSink(
                context: Context,
                enableFloatOutput: Boolean,
                enableAudioTrackPlaybackParams: Boolean,
            ): AudioSink {
                return DefaultAudioSink.Builder(context)
                    .setAudioProcessorChain(SpeedPitchThenEqProcessorChain(eqProcessor))
                    .setAudioTrackBufferSizeProvider(bufferSizeProvider)
                    .setEnableFloatOutput(enableFloatOutput)
                    .setEnableAudioTrackPlaybackParams(false)
                    .build()
            }
        }

        // Platform decoders first; FFmpeg extension renderer is the fallback for formats they reject.
        renderersFactory.setExtensionRendererMode(TolerantPlayback.EXTENSION_RENDERER_MODE)

        val midiDataSourceFactory = MidiAwareDataSourceFactory(this, app.soundFontManager)
        val mediaSourceFactory = DefaultMediaSourceFactory(midiDataSourceFactory, TolerantPlayback.createSafeExtractorsFactory())

        val audioAttributes = AudioAttributes.Builder()
            .setUsage(C.USAGE_MEDIA)
            .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
            .build()

        val saved = app.settingsFlow.value
        val player = ExoPlayer.Builder(this, renderersFactory)
            .setMediaSourceFactory(mediaSourceFactory)
            .setAudioAttributes(audioAttributes, true)
            .setHandleAudioBecomingNoisy(saved.headsetAutoPlay)
            .setWakeMode(C.WAKE_MODE_LOCAL)
            .build()
        exoPlayer = player

        player.volume = saved.volume.coerceIn(0f, 1f)
        player.setPlaybackParameters(PlaybackParameters(saved.speed, saved.pitch))

        val monitor = AudioRouteMonitor(
            context = this,
            initialEnabled = saved.headsetAutoPlay,
            onPlayRequested = {
                val p = exoPlayer ?: return@AudioRouteMonitor
                if (p.mediaItemCount > 0 && !p.isPlaying) {
                    if (p.playbackState == Player.STATE_IDLE) p.prepare()
                    p.play()
                }
            },
            onPauseRequested = {
                val p = exoPlayer ?: return@AudioRouteMonitor
                if (p.isPlaying) p.pause()
            },
        )
        monitor.register()
        audioRouteMonitor = monitor

        ContextCompat.registerReceiver(
            this,
            screenReceiver,
            IntentFilter().apply {
                addAction(Intent.ACTION_SCREEN_OFF)
                addAction(Intent.ACTION_SCREEN_ON)
            },
            ContextCompat.RECEIVER_EXPORTED,
        )
        screenReceiverRegistered = true

        mainScope.launch {
            app.settingsFlow.collect { latest ->
                audioRouteMonitor?.setEnabled(latest.headsetAutoPlay)
                exoPlayer?.setHandleAudioBecomingNoisy(latest.headsetAutoPlay)
            }
        }

        val sessionActivityIntent = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )

        mediaLibrarySession = MediaLibrarySession.Builder(this, ShuffleBagPlayer(player), libraryCallback)
            .setSessionActivity(sessionActivityIntent)
            .build()

        playbackErrorHandler = PlaybackErrorHandler(this, player).also { player.addListener(it) }

        // Keep the saved "last track / position" current even while no activity is bound
        // (screen off, app in background), so the next cold launch resumes where the user left off.
        player.addListener(sessionPersistenceListener)
        mainScope.launch {
            while (true) {
                kotlinx.coroutines.delay(SESSION_POSITION_SAVE_INTERVAL_MS)
                if (player.isPlaying) persistSessionPosition()
            }
        }
    }

    private var sessionHadItems = false

    private val sessionPersistenceListener = object : Player.Listener {
        override fun onIsPlayingChanged(isPlaying: Boolean) {
            if (!isPlaying) persistSession()
        }

        override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
            if (!playWhenReady) persistSession()
        }

        override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) {
            persistSession()
        }

        override fun onTimelineChanged(timeline: androidx.media3.common.Timeline, reason: Int) {
            persistSession()
        }

        override fun onPositionDiscontinuity(
            oldPosition: Player.PositionInfo,
            newPosition: Player.PositionInfo,
            reason: Int,
        ) {
            if (reason == Player.DISCONTINUITY_REASON_SEEK) persistSession()
        }
    }

    private fun sessionQueue(player: Player): List<TrackItem>? {
        val count = player.mediaItemCount
        if (count == 0) return null
        val saved = (application as OneByOneApplication).settingsRepository.loadPlaybackSession()
        val list = ArrayList<TrackItem>(count)
        for (i in 0 until count) {
            val item = player.getMediaItemAt(i)
            val uriStr = item.localConfiguration?.uri?.toString()
            val known = saved?.queue?.firstOrNull { it.id == item.mediaId && (uriStr == null || it.uri == uriStr) }
            if (known != null) {
                list.add(known)
                continue
            }
            if (uriStr == null) return null
            val meta = item.mediaMetadata
            val title = meta.title?.toString()?.takeIf { it.isNotBlank() }
                ?: Uri.parse(uriStr).lastPathSegment
                ?: "Track"
            list.add(
                TrackItem(
                    id = item.mediaId.ifBlank { uriStr },
                    uri = uriStr,
                    displayName = title,
                    extension = com.onebyone.player.model.Formatters.fileExtension(title),
                    durationMs = 0L,
                    filePath = if (uriStr.startsWith("file://")) Uri.parse(uriStr).path else null,
                    artist = meta.artist?.toString().orEmpty(),
                    album = meta.albumTitle?.toString().orEmpty(),
                )
            )
        }
        return list
    }

    private fun persistSession() {
        try {
            persistSessionInternal()
        } catch (e: Throwable) {
            android.util.Log.w("1by1", "Unable to save playback session", e)
        }
    }

    private fun persistSessionInternal() {
        val player = exoPlayer ?: return
        val app = application as? OneByOneApplication ?: return
        if (player.mediaItemCount == 0) {
            if (sessionHadItems) {
                sessionHadItems = false
                app.settingsRepository.savePlaybackSession(null)
            }
            return
        }
        val tracks = sessionQueue(player) ?: return
        sessionHadItems = true
        val index = player.currentMediaItemIndex.coerceIn(0, tracks.lastIndex)
        app.settingsRepository.savePlaybackSession(
            com.onebyone.player.data.SavedPlaybackSession(tracks, index, player.currentPosition.coerceAtLeast(0L))
        )
    }

    private fun persistSessionPosition() {
        val player = exoPlayer ?: return
        val app = application as? OneByOneApplication ?: return
        if (player.mediaItemCount == 0) return
        if (!sessionHadItems) {
            persistSession()
            return
        }
        app.settingsRepository.savePlaybackPosition(player.currentPosition.coerceAtLeast(0L))
    }

    private val libraryCallback = object : MediaLibrarySession.Callback {

        override fun onGetLibraryRoot(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            params: LibraryParams?,
        ): ListenableFuture<LibraryResult<MediaItem>> {
            return Futures.immediateFuture(
                LibraryResult.ofItem(MediaLibraryTree.buildRootItem(), params)
            )
        }

        override fun onGetChildren(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            parentId: String,
            page: Int,
            pageSize: Int,
            params: LibraryParams?,
        ): ListenableFuture<LibraryResult<ImmutableList<MediaItem>>> {
            val future = SettableFuture.create<LibraryResult<ImmutableList<MediaItem>>>()
            serviceScope.launch {
                try {
                    val items = loadChildrenForParent(parentId)
                    val paged = applyPaging(items, page, pageSize)
                    future.set(LibraryResult.ofItemList(ImmutableList.copyOf(paged), params))
                } catch (_: Throwable) {
                    future.set(LibraryResult.ofItemList(ImmutableList.of(), params))
                }
            }
            return future
        }

        override fun onGetItem(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            mediaId: String,
        ): ListenableFuture<LibraryResult<MediaItem>> {
            val future = SettableFuture.create<LibraryResult<MediaItem>>()
            serviceScope.launch {
                try {
                    val item = resolveSingleItem(mediaId)
                    if (item != null) {
                        future.set(LibraryResult.ofItem(item, null))
                    } else {
                        future.set(LibraryResult.ofError(LibraryResult.RESULT_ERROR_BAD_VALUE))
                    }
                } catch (_: Throwable) {
                    future.set(LibraryResult.ofError(LibraryResult.RESULT_ERROR_UNKNOWN))
                }
            }
            return future
        }

        override fun onAddMediaItems(
            mediaSession: MediaSession,
            controller: MediaSession.ControllerInfo,
            mediaItems: MutableList<MediaItem>,
        ): ListenableFuture<MutableList<MediaItem>> {
            val future = SettableFuture.create<MutableList<MediaItem>>()
            serviceScope.launch {
              try {
                val resolved = mediaItems.map { resolvePlayableItem(it) }.toMutableList()
                future.set(resolved)
              } catch (e: Throwable) {
                future.setException(e)
              }
            }
            return future
        }

        @OptIn(UnstableApi::class)
        override fun onSetMediaItems(
            mediaSession: MediaSession,
            controller: MediaSession.ControllerInfo,
            mediaItems: MutableList<MediaItem>,
            startIndex: Int,
            startPositionMs: Long,
        ): ListenableFuture<MediaSession.MediaItemsWithStartPosition> {
            val future = SettableFuture.create<MediaSession.MediaItemsWithStartPosition>()
            serviceScope.launch {
              try {
                // If Android Auto asks to play a single track from a browsed folder, load its folder queue
                if (mediaItems.size == 1) {
                    val requestedId = mediaItems[0].mediaId
                    val requestedUri = MediaLibraryTree.parseTrackUri(requestedId)
                    if (requestedUri != null) {
                        val cached = lastBrowsedTracks
                        val idx = cached.indexOfFirst { it.uri == requestedUri }
                        if (idx >= 0) {
                            val queueItems = cached.mapIndexed { i, t ->
                                val art = if (i == idx) {
                                    val embedded = AudioTagReader.readArtworkBytes(this@PlaybackService, t)
                                    buildServiceNotificationArtwork(t, embedded)
                                } else null
                                MediaLibraryTree.buildPlayableTrackItem(t, art)
                            }
                            future.set(MediaSession.MediaItemsWithStartPosition(queueItems, idx, startPositionMs))
                            return@launch
                        }
                    }
                }
                val resolved = mediaItems.map { resolvePlayableItem(it) }
                val safeIndex = startIndex.coerceIn(0, (resolved.size - 1).coerceAtLeast(0))
                future.set(MediaSession.MediaItemsWithStartPosition(resolved, safeIndex, startPositionMs))
              } catch (e: Throwable) {
                future.setException(e)
              }
            }
            return future
        }
    }

    private suspend fun loadChildrenForParent(parentId: String): List<MediaItem> {
        val app = application as OneByOneApplication
        val saved = app.settingsRepository.load()

        if (parentId == MediaLibraryTree.ROOT_ID) {
            val hasCurrent = saved.lastSafTreeUri.isNotBlank() || saved.lastFolderPath.isNotBlank()
            val label = when {
                saved.lastSafTreeUri.isNotBlank() -> "Current Folder"
                saved.lastFolderPath.isNotBlank() -> File(saved.lastFolderPath).name.ifBlank { "Current Folder" }
                else -> "Current Folder"
            }
            return MediaLibraryTree.buildRootChildren(hasCurrent, label)
        }

        val scan = when (parentId) {
            MediaLibraryTree.CURRENT_FOLDER_ID -> {
                if (saved.lastSafTreeUri.isNotBlank()) {
                    folderRepository.scanSafFolder(saved.lastSafTreeUri)
                } else {
                    val path = saved.lastFolderPath.ifBlank { folderRepository.defaultStartDirectory() }
                    folderRepository.scanFileSystemFolder(path)
                }
            }
            MediaLibraryTree.MUSIC_ROOT_ID -> {
                folderRepository.scanFileSystemFolder(folderRepository.defaultStartDirectory())
            }
            else -> {
                val parsed = MediaLibraryTree.parseFolderPath(parentId) ?: return emptyList()
                if (parsed.second) {
                    folderRepository.scanSafFolder(parsed.first)
                } else {
                    folderRepository.scanFileSystemFolder(parsed.first)
                }
            }
        }

        lastBrowsedTracks = scan.tracks
        val items = ArrayList<MediaItem>(scan.folders.size + scan.tracks.size)
        for (folder in scan.folders) {
            items.add(MediaLibraryTree.buildFolderItem(folder))
        }
        for (track in scan.tracks) {
            items.add(MediaLibraryTree.buildPlayableTrackItem(track))
        }
        return items
    }

    private fun resolveSingleItem(mediaId: String): MediaItem? {
        if (mediaId == MediaLibraryTree.ROOT_ID) return MediaLibraryTree.buildRootItem()
        val trackUri = MediaLibraryTree.parseTrackUri(mediaId)
        if (trackUri != null) {
            val cached = lastBrowsedTracks.firstOrNull { it.uri == trackUri }
            val track = cached ?: folderRepository.trackFromExternalUri(Uri.parse(trackUri))
            val art = AudioTagReader.readArtworkBytes(this, track)
            return MediaLibraryTree.buildPlayableTrackItem(track, art)
        }
        val folder = MediaLibraryTree.parseFolderPath(mediaId)
        if (folder != null) {
            val name = if (folder.second) "Folder" else File(folder.first).name.ifBlank { "Folder" }
            return MediaLibraryTree.buildBrowsableItem(mediaId, name)
        }
        return null
    }

    private fun resolvePlayableItem(item: MediaItem): MediaItem {
        if (item.localConfiguration != null) return item
        val trackUri = MediaLibraryTree.parseTrackUri(item.mediaId)
            ?: item.requestMetadata.mediaUri?.toString()
            ?: return item
        val cached = lastBrowsedTracks.firstOrNull { it.uri == trackUri }
        val track = cached ?: folderRepository.trackFromExternalUri(Uri.parse(trackUri))
        val embedded = AudioTagReader.readArtworkBytes(this, track)
        val art = buildServiceNotificationArtwork(track, embedded)
        return MediaLibraryTree.buildPlayableTrackItem(track, art)
    }

    private fun applyPaging(items: List<MediaItem>, page: Int, pageSize: Int): List<MediaItem> {
        if (pageSize <= 0 || page < 0) return items
        val from = page * pageSize
        if (from >= items.size) return emptyList()
        val to = (from + pageSize).coerceAtMost(items.size)
        return items.subList(from, to)
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaLibrarySession? {
        return mediaLibrarySession
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_EXIT) {
            // Settings -> Integration -> Exit: stop playback, dismiss the media notification, stop the service.
            persistSession()
            mediaLibrarySession?.player?.let { player ->
                runCatching {
                    player.pause()
                    player.stop()
                    player.clearMediaItems()
                }
            }
            runCatching { stopForeground(STOP_FOREGROUND_REMOVE) }
            stopSelf()
            return START_NOT_STICKY
        }
        return super.onStartCommand(intent, flags, startId)
    }

    override fun onTaskRemoved(rootIntent: Intent?) {
        persistSession()
        val player = mediaLibrarySession?.player
        if (player == null || !player.playWhenReady || player.mediaItemCount == 0) {
            stopSelf()
        }
    }

    private fun buildServiceNotificationArtwork(track: TrackItem, embeddedCover: ByteArray?): ByteArray? =
        try {
            renderServiceNotificationArtwork(track, embeddedCover)
        } catch (_: Throwable) {
            embeddedCover?.takeIf { it.isNotEmpty() }
        }

    private fun renderServiceNotificationArtwork(track: TrackItem, embeddedCover: ByteArray?): ByteArray? {
        val app = application as OneByOneApplication
        val settings = app.settingsFlow.value
        val cassetteStyle = app.resolveCassetteStyle(track)
        val systemDark = (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES
        val palette = OneByOneThemes.resolve(settings.themeName, systemDark)
        val bgArgb = 0xFF000000.toInt() or palette.bgHex
        return NotificationArtworkSelector.selectArtworkBytes(
            mode = settings.notificationArtwork,
            embeddedCover = embeddedCover,
        ) {
            val details = runCatching { AudioTagReader.readFullDetails(this, track) }.getOrNull()
            CassetteNotificationArt.renderCassetteArtworkBytes(
                context = this,
                track = track,
                embeddedCover = embeddedCover,
                cassetteStyle = cassetteStyle,
                progress = 0f,
                bgColorArgb = bgArgb,
                titleOverride = details?.title,
                artistOverride = details?.artist,
            )
        }
    }

    override fun onDestroy() {
        playbackErrorHandler?.let {
            exoPlayer?.removeListener(it)
            it.release()
        }
        playbackErrorHandler = null
        persistSession()
        audioRouteMonitor?.unregister()
        audioRouteMonitor = null
        if (screenReceiverRegistered) {
            screenReceiverRegistered = false
            runCatching { unregisterReceiver(screenReceiver) }
        }
        mainScope.cancel()
        serviceScope.cancel()
        mediaLibrarySession?.run {
            player.release()
            release()
        }
        mediaLibrarySession = null
        exoPlayer = null
        super.onDestroy()
    }

    companion object {
        /** Settings -> Integration -> Exit: fully stop playback and the service. */
        const val ACTION_EXIT = "com.onebyone.player.action.EXIT"
        private const val SESSION_POSITION_SAVE_INTERVAL_MS = 5_000L
        private const val LOW_LATENCY_MIN_PCM_BUFFER_US = 80_000
        private const val LOW_LATENCY_MAX_PCM_BUFFER_US = 150_000
        private const val LOW_LATENCY_PCM_BUFFER_FACTOR = 2
    }
}

