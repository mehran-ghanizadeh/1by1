package com.onebyone.player.audio

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.widget.Toast
import androidx.annotation.OptIn
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi

/** Service-level recovery, including playback started from lock screen or Android Auto. */
@OptIn(UnstableApi::class)
class PlaybackErrorHandler(private val context: Context, private val player: Player) : Player.Listener {
    private val handler = Handler(Looper.getMainLooper())
    private val failed = HashSet<Int>()
    private var pending: Runnable? = null
    private var toast: Toast? = null
    private var recovering = false

    private val stablePlayback = Runnable {
        if (player.isPlaying) failed.clear()
    }

    override fun onIsPlayingChanged(isPlaying: Boolean) {
        handler.removeCallbacks(stablePlayback)
        if (isPlaying) handler.postDelayed(stablePlayback, 3000L)
    }

    override fun onPlayerError(error: PlaybackException) {
        Log.w("1by1", "Playback error: " + error.errorCodeName, error)
        handler.removeCallbacks(stablePlayback)
        pending?.let { handler.removeCallbacks(it) }
        val index = player.currentMediaItemIndex
        failed.add(index)
        val itemId = player.currentMediaItem?.mediaId
        val task = Runnable {
            pending = null
            try {
                if (player.playerError == null || player.currentMediaItemIndex != index ||
                    player.currentMediaItem?.mediaId != itemId
                ) return@Runnable
                val name = player.currentMediaItem?.mediaMetadata?.title?.toString()?.takeIf { it.isNotBlank() }
                val prefix = if (name != null) "Unable to play " + name else "Unable to play this audio file"
                val next = if (player.playWhenReady) findNext(index) else -1
                if (next >= 0) {
                    if (failed.size == 1) show(prefix + ". Skipping to the next track.")
                    recovering = true
                    try {
                        player.seekTo(next, 0L)
                        player.prepare()
                    } finally {
                        recovering = false
                    }
                } else {
                    player.pause()
                    player.stop()
                    failed.clear()
                    show(prefix)
                }
            } catch (e: Throwable) {
                Log.w("1by1", "Unable to recover from playback error", e)
                runCatching {
                    player.pause()
                    player.stop()
                }
                failed.clear()
                show("Unable to play this audio file")
            }
        }
        pending = task
        handler.post(task)
    }

    private fun findNext(index: Int): Int {
        val timeline = player.currentTimeline
        val count = timeline.windowCount
        if (index < 0 || index >= count || count <= 1) return -1
        val repeat = if (player.repeatMode == Player.REPEAT_MODE_ALL) Player.REPEAT_MODE_ALL else Player.REPEAT_MODE_OFF
        var candidate = index
        for (step in 0 until count) {
            candidate = timeline.getNextWindowIndex(candidate, repeat, player.shuffleModeEnabled)
            if (candidate < 0 || candidate >= count) return -1
            if (candidate !in failed) return candidate
        }
        return -1
    }

    private fun show(message: String) {
        runCatching {
            toast?.cancel()
            toast = Toast.makeText(context, message, Toast.LENGTH_SHORT)
            toast?.show()
        }
    }

    fun release() {
        handler.removeCallbacksAndMessages(null)
        pending = null
        failed.clear()
    }
}
