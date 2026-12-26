package com.onebyone.player.audio

import android.content.ComponentName
import android.content.Context
import android.net.Uri
import androidx.core.content.ContextCompat
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackParameters
import androidx.media3.common.Player
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import com.onebyone.player.OneByOneApplication
import com.onebyone.player.data.AudioTagReader
import com.onebyone.player.model.PlaybackUiState
import com.onebyone.player.model.PlayerSettings
import com.onebyone.player.model.RepeatMode
import com.onebyone.player.model.TrackItem
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class PlayerController(
    private val context: Context,
    private val onSettingsChanged: (PlayerSettings.() -> PlayerSettings) -> Unit,
) {
    private val app = context.applicationContext as OneByOneApplication
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    private var controller: MediaController? = null
    private var controllerFuture: com.google.common.util.concurrent.ListenableFuture<MediaController>? = null
    private var positionJob: Job? = null
    private var artworkJob: Job? = null
    private var lastArtworkTrackId: String? = null

    private var queue: List<TrackItem> = emptyList()
    private var lastNonZeroVolume: Float = 1.0f

    private val _state = MutableStateFlow(PlaybackUiState())
    val state: StateFlow<PlaybackUiState> = _state.asStateFlow()

    private var pendingAction: ((MediaController) -> Unit)? = null

    private val listener = object : Player.Listener {
        override fun onIsPlayingChanged(isPlaying: Boolean) {
            _state.update { it.copy(isPlaying = isPlaying) }
            if (isPlaying) startPositionTicker() else stopPositionTicker()
        }

        override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) {
            syncCurrentTrackFromPlayer()
        }

        override fun onPlaybackStateChanged(playbackState: Int) {
            syncCurrentTrackFromPlayer()
            if (playbackState == Player.STATE_ENDED) {
                _state.update { it.copy(isPlaying = false) }
            }
        }
    }

    fun initialize(initialSettings: PlayerSettings) {
        lastNonZeroVolume = if (initialSettings.volume > 0.01f) initialSettings.volume else 1.0f
        _state.update {
            it.copy(
                volume = initialSettings.volume,
                isMuted = initialSettings.volume <= 0.001f,
                repeatMode = initialSettings.repeatMode,
                shuffle = initialSettings.shuffle,
                speed = initialSettings.speed,
                pitch = initialSettings.pitch,
                eqEnabled = initialSettings.eqEnabled,
                eqGains = initialSettings.eqGains,
            )
        }
        app.eqParams.enabled = initialSettings.eqEnabled
        app.eqParams.setGains(initialSettings.eqGains.toFloatArray())

        val token = SessionToken(context, ComponentName(context, PlaybackService::class.java))
        val future = MediaController.Builder(context, token).buildAsync()
        controllerFuture = future
        future.addListener(
            {
                try {
                    val mc = future.get()
                    controller = mc
                    mc.addListener(listener)
                    applyRepeatAndShuffle(mc, initialSettings.repeatMode, initialSettings.shuffle)
                    mc.volume = initialSettings.volume
                    mc.setPlaybackParameters(PlaybackParameters(initialSettings.speed, initialSettings.pitch))
                    pendingAction?.invoke(mc)
                    pendingAction = null
                    syncCurrentTrackFromPlayer()
                } catch (_: Throwable) {
                }
            },
            ContextCompat.getMainExecutor(context),
        )
    }

    fun playTracks(tracks: List<TrackItem>, startIndex: Int) {
        if (tracks.isEmpty()) return
        val safeIdx = startIndex.coerceIn(0, tracks.lastIndex)
        queue = tracks
        val mediaItems = tracks.map { it.toMediaItem() }
        withController { mc ->
            mc.setMediaItems(mediaItems, safeIdx, 0L)
            mc.prepare()
            mc.play()
            syncCurrentTrackFromPlayer()
        }
    }

    fun playSingleExternal(track: TrackItem) {
        playTracks(listOf(track), 0)
    }

    fun playNextInQueue(track: TrackItem) {
        withController { mc ->
            if (mc.mediaItemCount == 0) {
                playTracks(listOf(track), 0)
                return@withController
            }
            val insertIndex = (mc.currentMediaItemIndex + 1).coerceAtMost(mc.mediaItemCount)
            val mutable = queue.toMutableList()
            if (insertIndex <= mutable.size) {
                mutable.add(insertIndex, track)
            } else {
                mutable.add(track)
            }
            queue = mutable
            mc.addMediaItem(insertIndex, track.toMediaItem())
        }
    }

    fun togglePlayPause() {
        withController { mc ->
            if (mc.isPlaying) {
                mc.pause()
            } else {
                if (mc.playbackState == Player.STATE_IDLE && mc.mediaItemCount > 0) {
                    mc.prepare()
                }
                mc.play()
            }
        }
    }

    fun stop() {
        withController { mc ->
            mc.stop()
            mc.seekTo(0L)
            _state.update { it.copy(isPlaying = false, positionMs = 0L) }
        }
    }

    fun next() {
        withController { mc ->
            if (mc.hasNextMediaItem()) {
                mc.seekToNextMediaItem()
                mc.play()
            } else if (mc.mediaItemCount > 0) {
                mc.seekTo(0, 0L)
                mc.play()
            }
        }
    }

    fun previous() {
        withController { mc ->
            if (mc.currentPosition > 3000L) {
                mc.seekTo(0L)
            } else if (mc.hasPreviousMediaItem()) {
                mc.seekToPreviousMediaItem()
                mc.play()
            } else if (mc.mediaItemCount > 0) {
                mc.seekTo(mc.mediaItemCount - 1, 0L)
                mc.play()
            }
        }
    }

    fun seekTo(positionMs: Long) {
        val safePos = positionMs.coerceAtLeast(0L)
        _state.update { it.copy(positionMs = safePos) }
        withController { mc -> mc.seekTo(safePos) }
    }

    fun setVolume(vol: Float) {
        val clamped = vol.coerceIn(0f, 1f)
        if (clamped > 0.01f) lastNonZeroVolume = clamped
        _state.update { it.copy(volume = clamped, isMuted = clamped <= 0.001f) }
        withController { mc -> mc.volume = clamped }
        onSettingsChanged { copy(volume = clamped) }
    }

    fun toggleMute() {
        val current = _state.value
        if (current.isMuted || current.volume <= 0.001f) {
            setVolume(lastNonZeroVolume.coerceAtLeast(0.5f))
        } else {
            lastNonZeroVolume = current.volume
            setVolume(0f)
        }
    }

    fun cycleRepeatMode() {
        val next = _state.value.repeatMode.next()
        _state.update { it.copy(repeatMode = next) }
        withController { mc -> applyRepeatAndShuffle(mc, next, _state.value.shuffle) }
        onSettingsChanged { copy(repeatMode = next) }
    }

    fun toggleShuffle() {
        val next = !_state.value.shuffle
        _state.update { it.copy(shuffle = next) }
        withController { mc -> applyRepeatAndShuffle(mc, _state.value.repeatMode, next) }
        onSettingsChanged { copy(shuffle = next) }
    }

    fun setEqEnabled(enabled: Boolean) {
        app.eqParams.enabled = enabled
        _state.update { it.copy(eqEnabled = enabled) }
        onSettingsChanged { copy(eqEnabled = enabled) }
    }

    fun setEqBand(bandIndex: Int, gainDb: Float) {
        val clamped = EqConstants.clampGain(gainDb)
        app.eqParams.setBandGain(bandIndex, clamped)
        val updated = _state.value.eqGains.toMutableList()
        if (bandIndex in updated.indices) {
            updated[bandIndex] = clamped
        }
        _state.update { it.copy(eqGains = updated) }
        onSettingsChanged { copy(eqGains = updated) }
    }

    fun applyEqPreset(presetName: String) {
        val gains = EqConstants.presetGains(presetName) ?: return
        app.eqParams.setGains(gains)
        val list = gains.toList()
        _state.update { it.copy(eqGains = list) }
        onSettingsChanged { copy(eqGains = list) }
    }

    fun resetEq() {
        applyEqPreset("Flat")
    }

    fun setSpeedAndPitch(speed: Float, pitch: Float) {
        val safeSpeed = speed.coerceIn(0.5f, 2.0f)
        val safePitch = pitch.coerceIn(0.5f, 2.0f)
        _state.update { it.copy(speed = safeSpeed, pitch = safePitch) }
        withController { mc ->
            mc.setPlaybackParameters(PlaybackParameters(safeSpeed, safePitch))
        }
        onSettingsChanged { copy(speed = safeSpeed, pitch = safePitch) }
    }

    fun updateTrackMetadataInQueue(updated: TrackItem) {
        val idx = queue.indexOfFirst { it.id == updated.id }
        if (idx >= 0) {
            val mutable = queue.toMutableList()
            mutable[idx] = updated
            queue = mutable
        }
        if (_state.value.currentTrack?.id == updated.id) {
            _state.update {
                it.copy(
                    currentTrack = updated,
                    durationMs = if (it.durationMs > 0L) it.durationMs else updated.durationMs,
                )
            }
            pushMetadataToMediaController(updated, _state.value.currentArtwork)
        }
    }

    fun updateTrackAfterRename(oldId: String, updated: TrackItem) {
        val idx = queue.indexOfFirst { it.id == oldId }
        if (idx >= 0) {
            val mutable = queue.toMutableList()
            mutable[idx] = updated
            queue = mutable
            withController { mc ->
                if (idx < mc.mediaItemCount) {
                    val isCurrent = idx == mc.currentMediaItemIndex
                    if (isCurrent) {
                        val pos = mc.currentPosition
                        val wasPlaying = mc.isPlaying
                        mc.replaceMediaItem(idx, updated.toMediaItem(_state.value.currentArtwork))
                        mc.seekTo(idx, pos)
                        if (wasPlaying) mc.play()
                    } else {
                        mc.replaceMediaItem(idx, updated.toMediaItem())
                    }
                }
            }
        }
        if (_state.value.currentTrack?.id == oldId) {
            lastArtworkTrackId = updated.id
            _state.update { it.copy(currentTrack = updated) }
        }
    }

    fun removeTrackFromQueue(trackId: String) {
        val idx = queue.indexOfFirst { it.id == trackId }
        if (idx >= 0) {
            val mutable = queue.toMutableList()
            mutable.removeAt(idx)
            queue = mutable
            withController { mc ->
                if (idx < mc.mediaItemCount) {
                    mc.removeMediaItem(idx)
                }
                if (mc.mediaItemCount == 0) {
                    mc.stop()
                    lastArtworkTrackId = null
                    _state.update {
                        it.copy(
                            currentTrack = null,
                            currentArtwork = null,
                            currentIndex = -1,
                            isPlaying = false,
                            positionMs = 0L,
                            durationMs = 0L,
                        )
                    }
                } else {
                    syncCurrentTrackFromPlayer()
                }
            }
        } else if (_state.value.currentTrack?.id == trackId) {
            stop()
            lastArtworkTrackId = null
            _state.update { it.copy(currentTrack = null, currentArtwork = null) }
        }
    }

    fun release() {
        stopPositionTicker()
        artworkJob?.cancel()
        controller?.removeListener(listener)
        controllerFuture?.let { MediaController.releaseFuture(it) }
        controller = null
        controllerFuture = null
        scope.cancel()
    }

    private fun applyRepeatAndShuffle(mc: MediaController, repeat: RepeatMode, shuffle: Boolean) {
        mc.repeatMode = when (repeat) {
            RepeatMode.OFF -> Player.REPEAT_MODE_OFF
            RepeatMode.ALL -> Player.REPEAT_MODE_ALL
            RepeatMode.ONE -> Player.REPEAT_MODE_ONE
        }
        mc.shuffleModeEnabled = shuffle
    }

    private fun syncCurrentTrackFromPlayer() {
        val mc = controller ?: return
        val idx = mc.currentMediaItemIndex
        val track = queue.getOrNull(idx) ?: _state.value.currentTrack
        val dur = mc.duration.takeIf { it > 0L } ?: track?.durationMs ?: 0L
        val pos = mc.currentPosition.coerceAtLeast(0L)
        _state.update {
            it.copy(
                currentTrack = track,
                currentIndex = idx,
                isPlaying = mc.isPlaying,
                durationMs = dur,
                positionMs = pos,
            )
        }
        if (track != null && track.id != lastArtworkTrackId) {
            lastArtworkTrackId = track.id
            loadArtworkForCurrentTrack(track)
        }
        if (mc.isPlaying) startPositionTicker()
    }

    private fun loadArtworkForCurrentTrack(track: TrackItem) {
        artworkJob?.cancel()
        artworkJob = scope.launch {
            val art = withContext(Dispatchers.IO) {
                AudioTagReader.readArtworkBytes(context, track)
            }
            if (_state.value.currentTrack?.id == track.id) {
                _state.update { it.copy(currentArtwork = art) }
                pushMetadataToMediaController(track, art)
            }
        }
    }

    private fun pushMetadataToMediaController(track: TrackItem, artworkBytes: ByteArray?) {
        val mc = controller ?: return
        val idx = mc.currentMediaItemIndex
        if (idx in 0 until mc.mediaItemCount) {
            val currentItem = mc.getMediaItemAt(idx)
            if (currentItem.mediaId == track.id || currentItem.localConfiguration?.uri?.toString() == track.uri) {
                val updatedItem = currentItem.buildUpon()
                    .setMediaMetadata(buildMediaMetadata(track, artworkBytes))
                    .build()
                mc.replaceMediaItem(idx, updatedItem)
            }
        }
    }

    private fun startPositionTicker() {
        if (positionJob?.isActive == true) return
        positionJob = scope.launch {
            while (isActive) {
                val mc = controller
                if (mc != null && mc.isPlaying) {
                    val dur = mc.duration.takeIf { it > 0L } ?: _state.value.durationMs
                    _state.update {
                        it.copy(
                            positionMs = mc.currentPosition.coerceAtLeast(0L),
                            durationMs = dur,
                        )
                    }
                }
                delay(250L)
            }
        }
    }

    private fun stopPositionTicker() {
        positionJob?.cancel()
        positionJob = null
    }

    private fun withController(block: (MediaController) -> Unit) {
        val mc = controller
        if (mc != null) {
            block(mc)
        } else {
            pendingAction = block
        }
    }

    private fun buildMediaMetadata(track: TrackItem, artworkBytes: ByteArray?): MediaMetadata {
        val builder = MediaMetadata.Builder()
            .setTitle(track.displayName)
        if (track.artist.isNotBlank()) builder.setArtist(track.artist)
        if (track.album.isNotBlank()) builder.setAlbumTitle(track.album)
        if (artworkBytes != null && artworkBytes.isNotEmpty()) {
            builder.setArtworkData(artworkBytes, MediaMetadata.PICTURE_TYPE_FRONT_COVER)
        }
        return builder.build()
    }

    private fun TrackItem.toMediaItem(artworkBytes: ByteArray? = null): MediaItem {
        return MediaItem.Builder()
            .setMediaId(id)
            .setUri(Uri.parse(uri))
            .setMediaMetadata(buildMediaMetadata(this, artworkBytes))
            .build()
    }
}
