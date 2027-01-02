package com.onebyone.player.data

import com.onebyone.player.model.TrackItem

/** Last playback session (queue + current index + position), restored paused on the next cold launch. */
data class SavedPlaybackSession(
    val queue: List<TrackItem>,
    val index: Int,
    val positionMs: Long,
) {
    val currentTrack: TrackItem? get() = queue.getOrNull(index)
}

/**
 * Pure Kotlin (no org.json / Android APIs, so it is unit-testable on the JVM) codec for [SavedPlaybackSession].
 * Layout: header line, index line, position line, count line, then 11 length-prefixed ("len:value") fields per track.
 */
object PlaybackSessionCodec {
    private const val HEADER = "1BY1SESSION1"

    fun encode(session: SavedPlaybackSession): String {
        val sb = StringBuilder()
        sb.append(HEADER).append('\n')
        sb.append(session.index).append('\n')
        sb.append(session.positionMs.coerceAtLeast(0L)).append('\n')
        sb.append(session.queue.size).append('\n')
        for (t in session.queue) {
            writeField(sb, t.id)
            writeField(sb, t.uri)
            writeField(sb, t.displayName)
            writeField(sb, t.extension)
            writeField(sb, t.durationMs.toString())
            writeField(sb, t.bitrateKbps.toString())
            writeField(sb, t.sizeBytes.toString())
            writeField(sb, t.filePath ?: "")
            writeField(sb, if (t.filePath == null) "0" else "1")
            writeField(sb, t.artist)
            writeField(sb, t.album)
        }
        return sb.toString()
    }

    private fun writeField(sb: StringBuilder, value: String) {
        sb.append(value.length).append(':').append(value)
    }

    /** Returns null when there is nothing valid to restore. */
    fun decode(raw: String?): SavedPlaybackSession? {
        if (raw.isNullOrEmpty()) return null
        return try {
            val lines = raw.split('\n', limit = 5)
            if (lines.size < 5 || lines[0] != HEADER) return null
            val index = lines[1].toInt()
            val position = lines[2].toLong().coerceAtLeast(0L)
            val count = lines[3].toInt()
            if (count <= 0) return null
            val body = lines[4]
            var p = 0
            fun readField(): String {
                val colon = body.indexOf(':', p)
                if (colon < 0) throw IllegalArgumentException("bad field")
                val len = body.substring(p, colon).toInt()
                val start = colon + 1
                val endLong = start.toLong() + len.toLong()
                if (len < 0 || endLong > body.length)
                    throw IllegalArgumentException("bad length")
                val end = endLong.toInt()
                if (false) throw IllegalArgumentException("bad length")
                p = end
                return body.substring(start, end)
            }
            if (count > body.length) return null
            val queue = ArrayList<TrackItem>(minOf(count, 1024))
            repeat(count) {
                val id = readField()
                val uri = readField()
                val name = readField()
                val ext = readField()
                val dur = readField().toLongOrNull() ?: 0L
                val bitrate = readField().toIntOrNull() ?: 0
                val size = readField().toLongOrNull() ?: 0L
                val path = readField()
                val hasPath = readField() == "1"
                val artist = readField()
                val album = readField()
                queue.add(
                    TrackItem(
                        id = id,
                        uri = uri,
                        displayName = name,
                        extension = ext,
                        durationMs = com.onebyone.player.model.SafeAudio.duration(dur),
                        bitrateKbps = bitrate,
                        sizeBytes = size,
                        filePath = if (hasPath) path else null,
                        artist = artist,
                        album = album,
                    )
                )
            }
            if (index !in queue.indices) return null
            SavedPlaybackSession(queue, index, position)
        } catch (_: Throwable) {
            null
        }
    }

    /**
     * Whether a freshly connected player should load the saved session:
     * only when the player is empty (nothing playing / paused in the service) and the UI has not
     * already requested playback (e.g. an "Open with" intent or a tap before the controller connected).
     */
    fun shouldRestore(playerItemCount: Int, playbackRequestedByUi: Boolean, saved: SavedPlaybackSession?): Boolean =
        saved != null && saved.queue.isNotEmpty() && playerItemCount == 0 && !playbackRequestedByUi

    /** Saved position clamped into the track (a position at/after the end restarts from 0). */
    fun restorePosition(positionMs: Long, durationMs: Long): Long {
        val pos = positionMs.coerceAtLeast(0L)
        val d = com.onebyone.player.model.SafeAudio.duration(durationMs)
        return if (d > 0L && pos >= d) 0L else pos
    }
}

/** Persisted view mode of the main screen. */
data class SavedViewMode(
    val cassetteExpanded: Boolean,
    val orientationLocked: Boolean,
)

object ViewModeRestore {
    /** The orientation lock only exists inside the expanded cassette view. */
    fun sanitize(expanded: Boolean, locked: Boolean): SavedViewMode =
        SavedViewMode(cassetteExpanded = expanded, orientationLocked = expanded && locked)
}
