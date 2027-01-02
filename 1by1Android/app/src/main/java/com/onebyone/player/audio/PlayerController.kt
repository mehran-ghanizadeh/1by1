package com.onebyone.player.audio

import android.content.ComponentName
import android.content.Context
import android.content.res.Configuration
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
import com.onebyone.player.data.PlaybackSessionCodec
import com.onebyone.player.data.SavedPlaybackSession
import com.onebyone.player.model.PlaybackUiState
import com.onebyone.player.model.PlayerSettings
import com.onebyone.player.model.RepeatMode
import com.onebyone.player.model.TrackItem
import com.onebyone.player.ui.cassette.CassetteModel
import com.onebyone.player.ui.cassette.CassetteNotificationArt
import com.onebyone.player.ui.cassette.NotificationArtworkSelector
import com.onebyone.player.ui.theme.OneByOneThemes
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

    /** True once the UI asked to start something (tap, "Open with", Android Auto...), so a saved session never overrides it. */
    private var playbackRequestedByUi = false
    private var lastSavedPositionMs = -1L

    private val listener = object : Player.Listener {
        override fun onIsPlayingChanged(isPlaying: Boolean) {
            _state.update { it.copy(isPlaying = isPlaying) }
            if (isPlaying) startPositionTicker() else stopPositionTicker()
            // Pause / end of playback: remember where we are.
            if (!isPlaying) persistPlaybackSession()
        }

        override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
            if (!playWhenReady) persistPlaybackSession()
        }

        override fun onPositionDiscontinuity(
            oldPosition: Player.PositionInfo,
            newPosition: Player.PositionInfo,
            reason: Int,
        ) {
            if (reason == Player.DISCONTINUITY_REASON_SEEK) persistPlaybackSession()
        }

        override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) {
            syncCurrentTrackFromPlayer()
            persistPlaybackSession()
        }

        override fun onPlaybackStateChanged(playbackState: Int) {
            syncCurrentTrackFromPlayer()
            if (playbackState == Player.STATE_ENDED) {
                _state.update { it.copy(isPlaying = false) }
            }
        }
    }

    fun initialize(initialSettings: PlayerSettings, applyPlaybackSettings: Boolean = true) {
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
                    if (applyPlaybackSettings) {
                        applyRepeatAndShuffle(mc, initialSettings.repeatMode, initialSettings.shuffle)
                        mc.volume = initialSettings.volume
                        mc.setPlaybackParameters(PlaybackParameters(initialSettings.speed, initialSettings.pitch))
                    }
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
        playbackRequestedByUi = true
        val safeIdx = startIndex.coerceIn(0, tracks.lastIndex)
        queue = tracks
        val mediaItems = tracks.map { it.toMediaItem() }
        withController { mc ->
            try {
                mc.setMediaItems(mediaItems, safeIdx, 0L)
                mc.prepare()
                mc.play()
                syncCurrentTrackFromPlayer()
            } catch (e: RuntimeException) {
                android.util.Log.w("1by1", "Unable to start playback", e)
                runCatching { mc.stop() }
                _state.update { it.copy(isPlaying = false) }
                runCatching {
                    android.widget.Toast.makeText(context, "Unable to play this audio file", android.widget.Toast.LENGTH_SHORT).show()
                }
            }
        }
    }

    fun playSingleExternal(track: TrackItem) {
        playTracks(listOf(track), 0)
    }

    fun playNextInQueue(track: TrackItem) {
        playbackRequestedByUi = true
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
            persistPlaybackSession()
        }
    }

    fun next() {
        withController { mc ->
            val wasIdle = mc.playbackState == Player.STATE_IDLE
            if (mc.hasNextMediaItem()) {
                mc.seekToNextMediaItem()
                if (wasIdle) mc.prepare()
                mc.play()
            } else if (mc.mediaItemCount > 0) {
                mc.seekTo(0, 0L)
                if (wasIdle) mc.prepare()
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
            if (mc.playerError != null && mc.playbackState == Player.STATE_IDLE && mc.mediaItemCount > 0) {
                mc.prepare()
            }
        }
    }

    fun seekTo(positionMs: Long) {
        val seekDuration = com.onebyone.player.model.SafeAudio.duration(_state.value.durationMs)
        val safePos = if (seekDuration > 0L) positionMs.coerceIn(0L, seekDuration) else positionMs.coerceAtLeast(0L)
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
        previewSpeedAndPitch(speed, pitch)
        commitSpeedAndPitch()
    }

    /**
     * Live update while a Speed / Pitch slider is being dragged: only the UI state changes, so the
     * thumb and readout follow the finger. The player is not touched here: every
     * setPlaybackParameters() makes Media3's audio sink drain its pipeline and flush the Sonic
     * processors, so doing it on every drag tick makes the sound stutter. Nothing is written to
     * SharedPreferences either. Both happen once in [commitSpeedAndPitch] when the drag ends.
     */
    fun previewSpeedAndPitch(speed: Float, pitch: Float) {
        val safeSpeed = speed.coerceIn(0.5f, 2.0f)
        val safePitch = pitch.coerceIn(0.5f, 2.0f)
        _state.update { it.copy(speed = safeSpeed, pitch = safePitch) }
    }

    /** Drag finished (or tap released): apply the current Speed / Pitch to the player once and persist it. */
    fun commitSpeedAndPitch() {
        val current = _state.value
        val params = PlaybackParameters(current.speed, current.pitch)
        withController { mc ->
            if (mc.playbackParameters != params) mc.setPlaybackParameters(params)
        }
        onSettingsChanged { copy(speed = current.speed, pitch = current.pitch) }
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
                    durationMs = com.onebyone.player.model.SafeAudio.firstDuration(it.durationMs, updated.durationMs),
                )
            }
            refreshNotificationArtwork()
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
                    app.settingsRepository.savePlaybackSession(null)
                } else {
                    syncCurrentTrackFromPlayer()
                    persistPlaybackSession()
                }
            }
        } else if (_state.value.currentTrack?.id == trackId) {
            stop()
            lastArtworkTrackId = null
            _state.update { it.copy(currentTrack = null, currentArtwork = null) }
        }
    }

    /**
     * Cold start: if the player (service) is empty, reload the queue / track saved last time and stay
     * paused at the saved position. If playback is still active in the service, it is left untouched.
     */
    fun restoreSavedSessionIfIdle() {
        val saved = app.settingsRepository.loadPlaybackSession() ?: return
        if (saved.queue.isEmpty()) return
        withController { mc ->
            if (!PlaybackSessionCodec.shouldRestore(mc.mediaItemCount, playbackRequestedByUi, saved)) {
                syncCurrentTrackFromPlayer()
                return@withController
            }
            val index = saved.index.coerceIn(0, saved.queue.lastIndex)
            val track = saved.queue[index]
            val position = PlaybackSessionCodec.restorePosition(saved.positionMs, track.durationMs)
            queue = saved.queue
            mc.playWhenReady = false
            try {
                mc.setMediaItems(saved.queue.map { it.toMediaItem() }, index, position)
            } catch (e: RuntimeException) {
                android.util.Log.w("1by1", "Unable to restore playback", e)
                return@withController
            }
            mc.prepare()
            mc.pause()
            _state.update {
                it.copy(
                    currentTrack = track,
                    currentIndex = index,
                    isPlaying = false,
                    positionMs = position,
                    durationMs = com.onebyone.player.model.SafeAudio.duration(track.durationMs),
                )
            }
            lastArtworkTrackId = track.id
            loadArtworkForCurrentTrack(track)
        }
    }

    /** Saves the current queue, track and position for the next launch. */
    fun persistPlaybackSession() {
        val mc = controller ?: return
        val count = mc.mediaItemCount
        if (count == 0) return
        val tracks = currentQueueFromPlayer(mc, count) ?: return
        val index = mc.currentMediaItemIndex.coerceIn(0, tracks.lastIndex)
        val pos = mc.currentPosition.coerceAtLeast(0L)
        lastSavedPositionMs = pos
        app.settingsRepository.savePlaybackSession(SavedPlaybackSession(tracks, index, pos))
    }

    /** Saves only the position (cheap, used periodically and when going to the background). */
    fun persistPlaybackPosition() {
        val mc = controller ?: return
        if (mc.mediaItemCount == 0) return
        val pos = mc.currentPosition.coerceAtLeast(0L)
        if (pos == lastSavedPositionMs) return
        lastSavedPositionMs = pos
        app.settingsRepository.savePlaybackPosition(pos)
    }

    private fun currentQueueFromPlayer(mc: MediaController, count: Int): List<TrackItem>? {
        if (queue.size == count) {
            var same = true
            for (i in 0 until count) {
                if (queue[i].id != mc.getMediaItemAt(i).mediaId) { same = false; break }
            }
            if (same) return queue
        }
        val rebuilt = ArrayList<TrackItem>(count)
        for (i in 0 until count) {
            val item = mc.getMediaItemAt(i)
            val known = queue.firstOrNull { it.id == item.mediaId }
            rebuilt.add(known ?: trackFromMediaItem(item, 0L) ?: return null)
        }
        queue = rebuilt
        return rebuilt
    }

    fun release() {
        persistPlaybackSession()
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

    /** Re-renders/swaps the MediaSession notification artwork for the active track (e.g. after a Display setting change). */
    fun refreshNotificationArtwork() {
        val track = _state.value.currentTrack ?: return
        val embedded = _state.value.currentArtwork
        val pos = _state.value.positionMs
        val dur = _state.value.durationMs
        artworkJob?.cancel()
        artworkJob = scope.launch {
            val notifArt = buildNotificationArtworkBytes(track, embedded, pos, dur)
            if (_state.value.currentTrack?.id == track.id) {
                pushMetadataToMediaController(track, notifArt)
            }
        }
    }

    private fun syncCurrentTrackFromPlayer() {
        val mc = controller ?: return
        val idx = mc.currentMediaItemIndex
        val track = queue.getOrNull(idx)
            ?: trackFromMediaItem(mc.currentMediaItem, mc.duration)
            ?: _state.value.currentTrack
        val dur = com.onebyone.player.model.SafeAudio.firstDuration(mc.duration, track?.durationMs)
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

    private fun trackFromMediaItem(item: MediaItem?, playerDurationMs: Long): TrackItem? {
        if (item == null) return null
        val uriStr = item.localConfiguration?.uri?.toString() ?: return null
        val id = item.mediaId.ifBlank { uriStr }
        val meta = item.mediaMetadata
        val title = meta.title?.toString()?.takeIf { it.isNotBlank() }
            ?: Uri.parse(uriStr).lastPathSegment
            ?: "Track"
        val filePath = if (uriStr.startsWith("file://")) Uri.parse(uriStr).path else null
        return TrackItem(
            id = id,
            uri = uriStr,
            displayName = title,
            extension = com.onebyone.player.model.Formatters.fileExtension(title),
            durationMs = com.onebyone.player.model.SafeAudio.duration(playerDurationMs),
            filePath = filePath,
            artist = meta.artist?.toString().orEmpty(),
            album = meta.albumTitle?.toString().orEmpty(),
        )
    }

    private fun loadArtworkForCurrentTrack(track: TrackItem) {
        artworkJob?.cancel()
        artworkJob = scope.launch {
            val embedded = withContext(Dispatchers.IO) {
                AudioTagReader.readArtworkBytes(context, track)
            }
            if (_state.value.currentTrack?.id != track.id) return@launch
            _state.update { it.copy(currentArtwork = embedded) }
            val notifArt = buildNotificationArtworkBytes(
                track = track,
                embeddedCover = embedded,
                positionMs = _state.value.positionMs,
                durationMs = _state.value.durationMs,
            )
            if (_state.value.currentTrack?.id == track.id) {
                pushMetadataToMediaController(track, notifArt)
            }
        }
    }

    private suspend fun buildNotificationArtworkBytes(
        track: TrackItem,
        embeddedCover: ByteArray?,
        positionMs: Long,
        durationMs: Long,
    ): ByteArray? = withContext(Dispatchers.Default) {
      try {
        val settings = app.settingsFlow.value
        val cassetteStyle = app.resolveCassetteStyle(track)
        val systemDark = (context.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES
        val palette = OneByOneThemes.resolve(settings.themeName, systemDark)
        val bgArgb = 0xFF000000.toInt() or palette.bgHex
        val progress = CassetteModel.progress(positionMs, durationMs, null, stopped = false)
        NotificationArtworkSelector.selectArtworkBytes(
            mode = settings.notificationArtwork,
            embeddedCover = embeddedCover,
        ) {
            val details = runCatching { AudioTagReader.readFullDetails(context, track) }.getOrNull()
            CassetteNotificationArt.renderCassetteArtworkBytes(
                context = context,
                track = track,
                embeddedCover = embeddedCover,
                cassetteStyle = cassetteStyle,
                progress = progress,
                bgColorArgb = bgArgb,
                titleOverride = details?.title,
                artistOverride = details?.artist,
            )
        }
      } catch (e: kotlinx.coroutines.CancellationException) {
        throw e
      } catch (_: Throwable) {
        embeddedCover?.takeIf { it.isNotEmpty() }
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
                runCatching { mc.replaceMediaItem(idx, updatedItem) }
            }
        }
    }

    private fun startPositionTicker() {
        if (positionJob?.isActive == true) return
        positionJob = scope.launch {
            var ticks = 0
            while (isActive) {
                val mc = controller
                if (mc != null && mc.isPlaying) {
                    val dur = com.onebyone.player.model.SafeAudio.firstDuration(mc.duration, _state.value.durationMs, _state.value.currentTrack?.durationMs)
                    _state.update {
                        it.copy(
                            positionMs = mc.currentPosition.coerceAtLeast(0L),
                            durationMs = dur,
                        )
                    }
                }
                delay(250L)
                ticks++
                // Every ~5 s remember the position, so a sudden process kill loses only a few seconds.
                if (ticks % 20 == 0) persistPlaybackPosition()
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
            // Queue requests made before the controller connects (previously only the last one survived).
            val previous = pendingAction
            pendingAction = if (previous == null) block else { c -> previous(c); block(c) }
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

