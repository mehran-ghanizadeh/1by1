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
import com.onebyone.player.model.SafeAudio
import java.io.File

/**
 * Reads ID3 / Vorbis / MP4 audio tags and embedded album artwork via [MediaMetadataRetriever],
 * with dedicated [MidiFileParser] fallback for .mid/.midi files.
 */
object AudioTagReader {

    fun readFullDetails(context: Context, track: TrackItem): TrackDetails =
        try {
            readFullDetailsInternal(context, track)
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (_: Throwable) {
            TrackDetails(
                displayName = track.displayName,
                extension = track.extension,
                durationMs = SafeAudio.duration(track.durationMs),
                sizeBytes = track.sizeBytes,
                filePath = track.filePath,
                uri = track.uri,
            )
        }

    private fun readFullDetailsInternal(context: Context, track: TrackItem): TrackDetails {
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

            val title = AudioMetadataFallback.field(retriever, MediaMetadataRetriever.METADATA_KEY_TITLE)?.trim().orEmpty()
            val artist = AudioMetadataFallback.field(retriever, MediaMetadataRetriever.METADATA_KEY_ARTIST)?.trim().orEmpty()
            val album = AudioMetadataFallback.field(retriever, MediaMetadataRetriever.METADATA_KEY_ALBUM)?.trim().orEmpty()
            val albumArtist = AudioMetadataFallback.field(retriever, MediaMetadataRetriever.METADATA_KEY_ALBUMARTIST)?.trim().orEmpty()
            val year = AudioMetadataFallback.field(retriever, MediaMetadataRetriever.METADATA_KEY_YEAR)?.trim().orEmpty()
            val trackNum = AudioMetadataFallback.field(retriever, MediaMetadataRetriever.METADATA_KEY_CD_TRACK_NUMBER)?.trim().orEmpty()
            val genre = AudioMetadataFallback.field(retriever, MediaMetadataRetriever.METADATA_KEY_GENRE)?.trim().orEmpty()
            val reportedDuration = SafeAudio.firstDuration(
                SafeAudio.parseDuration(AudioMetadataFallback.field(retriever, MediaMetadataRetriever.METADATA_KEY_DURATION)),
                track.durationMs,
            )
            val bps = AudioMetadataFallback.field(retriever, MediaMetadataRetriever.METADATA_KEY_BITRATE)?.toLongOrNull() ?: 0L
            val bitrateKbps = SafeAudio.bitrateKbps(bps, track.bitrateKbps)
            val sampleRateHz = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                AudioMetadataFallback.field(retriever, MediaMetadataRetriever.METADATA_KEY_SAMPLERATE)?.toIntOrNull()?.coerceAtLeast(0) ?: 0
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
                durationMs = if (reportedDuration > 0L) reportedDuration else AudioMetadataFallback.duration(context, track),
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
                durationMs = if (SafeAudio.duration(track.durationMs) > 0L) track.durationMs else AudioMetadataFallback.duration(context, track),
                bitrateKbps = track.bitrateKbps.coerceAtLeast(0),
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
        val extractor = try { MediaExtractor() } catch (_: Throwable) { return 0 }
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
                    count = format.getInteger(MediaFormat.KEY_CHANNEL_COUNT).coerceAtLeast(0)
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
        val retriever = try { MediaMetadataRetriever() } catch (_: Throwable) { return null }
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
                SafeAudio.readMidiFile(File(track.filePath))
            } else {
                context.contentResolver.openInputStream(Uri.parse(track.uri))?.use { SafeAudio.readBounded(it, SafeAudio.MAX_MIDI_BYTES) }
            }
            if (bytes != null) {
                val song = MidiFileParser.parse(bytes)
                val durMs = SafeAudio.fromSeconds(song.durationSeconds + MidiFileParser.TAIL_SECONDS)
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
                    durationMs = SafeAudio.duration(track.durationMs),
                    sizeBytes = track.sizeBytes,
                    filePath = track.filePath,
                    uri = track.uri,
                )
            }
        } catch (_: Throwable) {
            TrackDetails(
                displayName = track.displayName,
                extension = track.extension,
                durationMs = SafeAudio.duration(track.durationMs),
                sizeBytes = track.sizeBytes,
                filePath = track.filePath,
                uri = track.uri,
            )
        }
    }
}
