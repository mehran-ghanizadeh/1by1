package com.onebyone.player.data

import android.content.Context
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMetadataRetriever
import android.net.Uri
import com.onebyone.player.model.Mp3DurationEstimator
import com.onebyone.player.model.SafeAudio
import com.onebyone.player.model.TrackItem
import kotlinx.coroutines.CancellationException
import java.io.File

internal object AudioMetadataFallback {
    /** Reads one field without discarding the other tags if that field is corrupt. */
    fun field(retriever: MediaMetadataRetriever, key: Int): String? =
        try {
            retriever.extractMetadata(key)
        } catch (e: CancellationException) {
            throw e
        } catch (_: Throwable) {
            null
        }

    /** Only used when the primary duration is unknown. Returns 0 if no source knows a valid duration. */
    fun duration(context: Context, track: TrackItem, extractorDurationMs: Long = 0L): Long {
        val direct = SafeAudio.duration(extractorDurationMs)
        if (direct > 0L) return direct
        val ext = track.extension.lowercase()
        val likelyMp3 = ext.isEmpty() || ext == "mp3" || ext == "mp2" || ext == "mp1" || ext == "mpa"
        if (likelyMp3) {
            val mp3 = try {
                readMp3(context, track)
            } catch (e: CancellationException) {
                throw e
            } catch (_: Throwable) {
                0L
            }
            if (mp3 > 0L) return mp3
        }
        var extractor: MediaExtractor? = null
        return try {
            val e = MediaExtractor()
            extractor = e
            if (track.filePath != null) e.setDataSource(track.filePath)
            else e.setDataSource(context, Uri.parse(track.uri), null)
            var result = 0L
            for (i in 0 until e.trackCount) {
                val format = e.getTrackFormat(i)
                if (format.getString(MediaFormat.KEY_MIME).orEmpty().startsWith("audio/") &&
                    format.containsKey(MediaFormat.KEY_DURATION)
                ) {
                    result = SafeAudio.fromMicroseconds(format.getLong(MediaFormat.KEY_DURATION))
                    if (result > 0L) break
                }
            }
            result
        } catch (e: CancellationException) {
            throw e
        } catch (_: Throwable) {
            0L
        } finally {
            try {
                extractor?.release()
            } catch (_: Throwable) {
            }
        }
    }

    private fun readMp3(context: Context, track: TrackItem): Long {
        val uri = Uri.parse(track.uri)
        val path = track.filePath ?: if (uri.scheme == "file") uri.path else null
        if (path != null) {
            val f = File(path)
            return f.inputStream().use { Mp3DurationEstimator.estimate(it, f.length()) }
        }
        return context.contentResolver.openAssetFileDescriptor(uri, "r")?.use { afd ->
            val length = if (afd.length >= 0L) afd.length else {
                val size = afd.parcelFileDescriptor.statSize
                if (size >= 0L) size - afd.startOffset else -1L
            }
            if (length > 0L) afd.createInputStream().use { Mp3DurationEstimator.estimate(it, length) } else 0L
        } ?: 0L
    }
}
