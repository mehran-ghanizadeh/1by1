package com.onebyone.player.data

import android.content.Context
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.os.Build
import com.onebyone.player.audio.midi.MidiFileParser
import com.onebyone.player.model.TrackDetails
import com.onebyone.player.model.TrackItem
import java.io.File

/**
 * Reads ID3 / Vorbis / MP4 audio tags and embedded album artwork via [MediaMetadataRetriever],
 * with dedicated [MidiFileParser] fallback for .mid/.midi files.
 */
object AudioTagReader {

    fun readFullDetails(context: Context, track: TrackItem): TrackDetails {
        if (MidiFileParser.isMidiExtension(track.extension)) {
            return readMidiDetails(context, track)
        }

        val retriever = MediaMetadataRetriever()
        return try {
            if (track.filePath != null) {
                retriever.setDataSource(track.filePath)
            } else {
                retriever.setDataSource(context, Uri.parse(track.uri))
            }

            val title = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_TITLE)?.trim().orEmpty()
            val artist = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ARTIST)?.trim().orEmpty()
            val album = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ALBUM)?.trim().orEmpty()
            val albumArtist = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ALBUMARTIST)?.trim().orEmpty()
            val year = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_YEAR)?.trim().orEmpty()
            val trackNum = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_CD_TRACK_NUMBER)?.trim().orEmpty()
            val genre = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_GENRE)?.trim().orEmpty()
            val durMs = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull()
                ?: track.durationMs
            val bps = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_BITRATE)?.toLongOrNull() ?: 0L
            val bitrateKbps = if (bps > 0L) (bps / 1000L).toInt() else track.bitrateKbps
            val sampleRateHz = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_SAMPLERATE)?.toIntOrNull() ?: 0
            } else {
                0
            }
            val artwork = try {
                retriever.embeddedPicture
            } catch (_: Throwable) {
                null
            }

            TrackDetails(
                displayName = track.displayName,
                title = title,
                artist = artist,
                album = album,
                albumArtist = albumArtist,
                year = year,
                trackNumber = trackNum,
                genre = genre,
                extension = track.extension,
                durationMs = durMs,
                bitrateKbps = bitrateKbps,
                sampleRateHz = sampleRateHz,
                channels = readChannelCount(context, track),
                sizeBytes = track.sizeBytes,
                filePath = track.filePath,
                uri = track.uri,
                artworkBytes = artwork,
            )
        } catch (_: Throwable) {
            TrackDetails(
                displayName = track.displayName,
                extension = track.extension,
                durationMs = track.durationMs,
                bitrateKbps = track.bitrateKbps,
                channels = readChannelCount(context, track),
                sizeBytes = track.sizeBytes,
                filePath = track.filePath,
                uri = track.uri,
            )
        } finally {
            try {
                retriever.release()
            } catch (_: Throwable) {
            }
        }
    }

    /** Channel count of the first audio track via MediaExtractor (0 when unknown). */
    private fun readChannelCount(context: Context, track: TrackItem): Int {
        val extractor = MediaExtractor()
        return try {
            if (track.filePath != null) {
                extractor.setDataSource(track.filePath)
            } else {
                extractor.setDataSource(context, Uri.parse(track.uri), null)
            }
            var count = 0
            for (i in 0 until extractor.trackCount) {
                val format = extractor.getTrackFormat(i)
                val mime = format.getString(MediaFormat.KEY_MIME).orEmpty()
                if (mime.startsWith("audio/") && format.containsKey(MediaFormat.KEY_CHANNEL_COUNT)) {
                    count = format.getInteger(MediaFormat.KEY_CHANNEL_COUNT)
                    break
                }
            }
            count
        } catch (_: Throwable) {
            0
        } finally {
            try {
                extractor.release()
            } catch (_: Throwable) {
            }
        }
    }

    fun readArtworkBytes(context: Context, track: TrackItem): ByteArray? {
        if (MidiFileParser.isMidiExtension(track.extension)) return null
        val retriever = MediaMetadataRetriever()
        return try {
            if (track.filePath != null) {
                retriever.setDataSource(track.filePath)
            } else {
                retriever.setDataSource(context, Uri.parse(track.uri))
            }
            retriever.embeddedPicture
        } catch (_: Throwable) {
            null
        } finally {
            try {
                retriever.release()
            } catch (_: Throwable) {
            }
        }
    }

    private fun readMidiDetails(context: Context, track: TrackItem): TrackDetails {
        return try {
            val bytes = if (track.filePath != null) {
                File(track.filePath).readBytes()
            } else {
                context.contentResolver.openInputStream(Uri.parse(track.uri))?.use { it.readBytes() }
            }
            if (bytes != null) {
                val song = MidiFileParser.parse(bytes)
                val durMs = ((song.durationSeconds + MidiFileParser.TAIL_SECONDS) * 1000.0).toLong()
                TrackDetails(
                    displayName = track.displayName,
                    title = song.title,
                    extension = track.extension,
                    durationMs = durMs,
                    sampleRateHz = 44_100,
                    sizeBytes = track.sizeBytes,
                    filePath = track.filePath,
                    uri = track.uri,
                )
            } else {
                TrackDetails(
                    displayName = track.displayName,
                    extension = track.extension,
                    durationMs = track.durationMs,
                    sizeBytes = track.sizeBytes,
                    filePath = track.filePath,
                    uri = track.uri,
                )
            }
        } catch (_: Throwable) {
            TrackDetails(
                displayName = track.displayName,
                extension = track.extension,
                durationMs = track.durationMs,
                sizeBytes = track.sizeBytes,
                filePath = track.filePath,
                uri = track.uri,
            )
        }
    }
}
