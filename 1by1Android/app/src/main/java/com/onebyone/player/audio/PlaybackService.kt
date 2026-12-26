package com.onebyone.player.audio

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.net.Uri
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
import com.onebyone.player.MainActivity
import com.onebyone.player.OneByOneApplication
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
    private lateinit var folderRepository: FolderRepository
    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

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

        val midiDataSourceFactory = MidiAwareDataSourceFactory(this, app.soundFontManager)
        val mediaSourceFactory = DefaultMediaSourceFactory(midiDataSourceFactory)

        val audioAttributes = AudioAttributes.Builder()
            .setUsage(C.USAGE_MEDIA)
            .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
            .build()

        val player = ExoPlayer.Builder(this, renderersFactory)
            .setMediaSourceFactory(mediaSourceFactory)
            .setAudioAttributes(audioAttributes, true)
            .setHandleAudioBecomingNoisy(true)
            .build()

        val saved = app.settingsRepository.load()
        player.volume = saved.volume.coerceIn(0f, 1f)
        player.setPlaybackParameters(PlaybackParameters(saved.speed, saved.pitch))

        val sessionActivityIntent = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )

        mediaLibrarySession = MediaLibrarySession.Builder(this, player, libraryCallback)
            .setSessionActivity(sessionActivityIntent)
            .build()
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
                val resolved = mediaItems.map { resolvePlayableItem(it) }.toMutableList()
                future.set(resolved)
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
                // If Android Auto asks to play a single track from a browsed folder, load its folder queue
                if (mediaItems.size == 1) {
                    val requestedId = mediaItems[0].mediaId
                    val requestedUri = MediaLibraryTree.parseTrackUri(requestedId)
                    if (requestedUri != null) {
                        val cached = lastBrowsedTracks
                        val idx = cached.indexOfFirst { it.uri == requestedUri }
                        if (idx >= 0) {
                            val queueItems = cached.mapIndexed { i, t ->
                                val art = if (i == idx) AudioTagReader.readArtworkBytes(this@PlaybackService, t) else null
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
        val art = AudioTagReader.readArtworkBytes(this, track)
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

    override fun onTaskRemoved(rootIntent: Intent?) {
        val player = mediaLibrarySession?.player
        if (player == null || !player.playWhenReady || player.mediaItemCount == 0) {
            stopSelf()
        }
    }

    override fun onDestroy() {
        serviceScope.cancel()
        mediaLibrarySession?.run {
            player.release()
            release()
        }
        mediaLibrarySession = null
        super.onDestroy()
    }

    companion object {
        private const val LOW_LATENCY_MIN_PCM_BUFFER_US = 80_000
        private const val LOW_LATENCY_MAX_PCM_BUFFER_US = 150_000
        private const val LOW_LATENCY_PCM_BUFFER_FACTOR = 2
    }
}
