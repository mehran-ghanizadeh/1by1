package com.onebyone.player

import androidx.annotation.OptIn
import androidx.media3.common.util.UnstableApi
import androidx.media3.extractor.DefaultExtractorInput
import androidx.media3.extractor.Extractor
import androidx.media3.extractor.ExtractorOutput
import androidx.media3.extractor.PositionHolder
import androidx.media3.extractor.SeekMap
import androidx.media3.extractor.TrackOutput
import androidx.media3.extractor.mp3.Mp3Extractor
import com.onebyone.player.audio.SafeExtractor
import com.onebyone.player.audio.TolerantPlayback
import com.onebyone.player.audio.midi.MidiFileParser
import com.onebyone.player.data.PlaybackSessionCodec
import com.onebyone.player.data.SavedPlaybackSession
import com.onebyone.player.model.*
import com.onebyone.player.ui.cassette.CassetteModel
import org.junit.Assert.*
import org.junit.Test
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.lang.reflect.Proxy

@OptIn(UnstableApi::class)
class CorruptAudioHardeningTest {
    private fun track(duration: Long) = TrackItem(
        id = "t", uri = "file:///t.mp3", displayName = "t.mp3", extension = "mp3", durationMs = duration,
    )

    private fun put32(b: ByteArray, offset: Int, value: Int) {
        for (i in 0..3) b[offset + i] = (value ushr (24 - 8 * i)).toByte()
    }

    /** Generates MPEG-1 Layer III, 128 kbit/s, 44100 Hz, stereo frames (417 bytes each). */
    private fun syntheticMp3(header: String? = "Xing", headerFrames: Int = 0, audioFrames: Int = 100): ByteArray {
        fun frame() = ByteArray(417).also {
            it[0] = 0xFF.toByte()
            it[1] = 0xFB.toByte()
            it[2] = 0x90.toByte()
            it[3] = 0x00
        }
        val out = ByteArrayOutputStream()
        if (header != null) {
            val h = frame()
            System.arraycopy(header.toByteArray(Charsets.US_ASCII), 0, h, 36, 4)
            put32(h, 40, 1)
            put32(h, 44, headerFrames)
            out.write(h)
        }
        repeat(audioFrames) { out.write(frame()) }
        return out.toByteArray()
    }

    private fun estimate(bytes: ByteArray) =
        Mp3DurationEstimator.estimate(ByteArrayInputStream(bytes), bytes.size.toLong())

    private val expectedMs = 100L * 1152L * 1000L / 44100L

    @Test fun invalidDurationsBecomeUnknown() {
        for (d in listOf(null, 0L, -1L, -1000L, Long.MIN_VALUE, Long.MAX_VALUE, SafeAudio.MAX_DURATION_MS + 1)) {
            assertEquals(0L, SafeAudio.duration(d))
        }
    }

    @Test fun normalDurationsAreUnchanged() {
        for (d in listOf(1L, 999L, 180_000L, 13_835_000L, Int.MAX_VALUE.toLong(), SafeAudio.MAX_DURATION_MS)) {
            assertEquals(d, SafeAudio.duration(d))
        }
        assertEquals(180_000L, SafeAudio.firstDuration(0L, Long.MAX_VALUE, 180_000L, 50L))
        assertEquals(0L, SafeAudio.firstDuration(-1L, 0L))
    }

    @Test fun parsingAndConversionsRejectOverflowAndNonFiniteValues() {
        assertEquals(1234L, SafeAudio.parseDuration("1234"))
        for (s in listOf(null, "", "abc", "0", "-5", "9223372036854775808", "9223372036854775807"))
            assertEquals(0L, SafeAudio.parseDuration(s))
        assertEquals(5000L, SafeAudio.fromMicroseconds(5_000_000L))
        assertEquals(0L, SafeAudio.fromMicroseconds(Long.MAX_VALUE))
        assertEquals(0L, SafeAudio.fromMicroseconds(Long.MIN_VALUE))
        assertEquals(1500L, SafeAudio.fromSeconds(1.5))
        for (s in listOf(Double.NaN, Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY, -1.0, 0.0, Double.MAX_VALUE))
            assertEquals(0L, SafeAudio.fromSeconds(s))
    }

    @Test fun progressHandlesInvalidDurationsAndClamps() {
        for (d in listOf(0L, -1L, Long.MIN_VALUE, Long.MAX_VALUE)) {
            assertEquals(0f, SafeAudio.progress(1000L, d), 0f)
            assertEquals(0f, CassetteModel.progress(1000L, d, null, false), 0f)
        }
        assertEquals(0.25f, SafeAudio.progress(10_000L, 40_000L), 0.00001f)
        assertEquals(0f, SafeAudio.progress(-1L, 40_000L), 0f)
        assertEquals(1f, SafeAudio.progress(Long.MAX_VALUE, 40_000L), 0f)
    }

    @Test fun nanAndInfiniteProgressAreSanitised() {
        assertEquals(0f, SafeAudio.clampProgress(Float.NaN), 0f)
        assertEquals(1f, SafeAudio.clampProgress(Float.POSITIVE_INFINITY), 0f)
        assertEquals(0f, SafeAudio.clampProgress(Float.NEGATIVE_INFINITY), 0f)
        assertEquals(0.4f, SafeAudio.clampProgress(0.4f), 0f)
        assertEquals(0f, CassetteModel.progress(1L, 10L, Float.NaN, false), 0f)
        assertEquals(0L, SafeAudio.seekPosition(Float.NaN, 1000L))
        assertEquals(0L, SafeAudio.seekPosition(0.5f, 0L))
        assertEquals(0L, SafeAudio.seekPosition(0.5f, Long.MAX_VALUE))
        assertEquals(500L, SafeAudio.seekPosition(0.5f, 1000L))
        assertEquals(1000L, SafeAudio.seekPosition(2f, 1000L))
    }

    @Test fun bitratesAndFolderTotalsDoNotOverflow() {
        assertEquals(128, SafeAudio.bitrateKbps(128_000L))
        assertEquals(Int.MAX_VALUE, SafeAudio.bitrateKbps(Long.MAX_VALUE))
        assertEquals(96, SafeAudio.bitrateKbps(-1L, 96))
        assertEquals(3000L, SafeAudio.totalDuration(listOf(track(1000L), track(Long.MAX_VALUE), track(-1L), track(2000L))))
    }

    @Test fun unknownDurationFormattingShowsNoLength() {
        assertEquals("00:00", Formatters.formatDuration(0L))
        assertEquals("00:00", Formatters.formatDuration(-1L))
        assertEquals("", Formatters.formatDuration(Long.MAX_VALUE))
        assertEquals("03:19", Formatters.formatDuration(199_000L))
        assertEquals("MP3", Formatters.formatTrackTechInfo("mp3", 0, Long.MAX_VALUE))
    }

    @Test fun restoredSessionsDiscardInvalidDurations() {
        val saved = SavedPlaybackSession(listOf(track(Long.MAX_VALUE), track(-3L), track(60_000L)), 1, 500L)
        val decoded = PlaybackSessionCodec.decode(PlaybackSessionCodec.encode(saved))!!
        assertEquals(listOf(0L, 0L, 60_000L), decoded.queue.map { it.durationMs })
        assertEquals(90L, PlaybackSessionCodec.restorePosition(90L, Long.MAX_VALUE))
    }

    @Test fun zeroFrameXingAndInfoHeadersFallBackToFrameBasedDuration() {
        for (header in listOf("Xing", "Info")) {
            val bytes = syntheticMp3(header, 0)
            assertEquals(header, expectedMs, estimate(bytes))
        }
        assertEquals(expectedMs, estimate(syntheticMp3(null)))
    }

    @Test fun validXingDurationRemainsUnchanged() {
        assertEquals(expectedMs, estimate(syntheticMp3("Xing", 100)))
        assertEquals(200L * 1152L * 1000L / 44100L, estimate(syntheticMp3("Xing", 200)))
    }

    @Test fun id3TagsAndLongFilesAreHandled() {
        val audio = syntheticMp3("Info", 0, 400)
        val tag = byteArrayOf('I'.code.toByte(), 'D'.code.toByte(), '3'.code.toByte(), 3, 0, 0, 0, 0, 0, 20) + ByteArray(20)
        assertEquals(400L * 1152L * 1000L / 44100L, estimate(tag + audio))
    }

    @Test fun truncatedGarbageAndCorruptMidiDoNotThrow() {
        assertEquals(0L, estimate(ByteArray(0)))
        assertEquals(0L, estimate(ByteArray(4096)))
        val mp3 = syntheticMp3()
        for (n in listOf(1, 2, 3, 4, 40, 100, 416)) estimate(mp3.copyOf(n))
        val random = kotlin.random.Random(94)
        repeat(50) { estimate(random.nextBytes(1024)) }
        val midi = "MThd".toByteArray() + ByteArray(10)
        put32(midi, 4, Int.MAX_VALUE)
        assertEquals(0L, MidiFileParser.probeDurationMs(midi))
    }

    private data class Extraction(val initialDurationUs: Long, val samples: Int)

    private fun extract(bytes: ByteArray, safe: Boolean): Extraction {
        val original = Mp3Extractor(TolerantPlayback.MP3_EXTRACTOR_FLAGS)
        val extractor: Extractor = if (safe) SafeExtractor(original) else original
        var initial: Long? = null
        var samples = 0
        val sink = Proxy.newProxyInstance(javaClass.classLoader, arrayOf(TrackOutput::class.java)) { proxy, method, args ->
            when (method.name) {
                "sampleData" -> {
                    if (args != null && args.size >= 2 && args[0] is androidx.media3.common.DataReader) {
                        val reader = args[0] as androidx.media3.common.DataReader
                        val length = args[1] as Int
                        reader.read(ByteArray(length), 0, length)
                    } else null
                }
                "sampleMetadata" -> { samples++; null }
                "toString" -> "sink"
                "hashCode" -> System.identityHashCode(proxy)
                "equals" -> proxy === args?.get(0)
                else -> null
            }
        } as TrackOutput
        extractor.init(object : ExtractorOutput {
            override fun track(id: Int, type: Int): TrackOutput = sink
            override fun endTracks() {}
            override fun seekMap(seekMap: SeekMap) {
                if (initial == null) initial = seekMap.durationUs
            }
        })
        val stream = ByteArrayInputStream(bytes)
        val input = DefaultExtractorInput({ buffer, offset, length ->
            val n = stream.read(buffer, offset, length)
            if (n < 0) androidx.media3.common.C.RESULT_END_OF_INPUT else n
        }, 0L, bytes.size.toLong())
        assertTrue(extractor.sniff(input))
        input.resetPeekPosition()
        val holder = PositionHolder()
        var guard = 0
        while (extractor.read(input, holder) != Extractor.RESULT_END_OF_INPUT) {
            guard++
            assertTrue("Extractor did not finish", guard < 10000)
        }
        extractor.release()
        return Extraction(initial ?: error("No seek map"), samples)
    }

    @Test fun media3PlaybackExtractorEstimatesZeroFrameHeaders() {
        for (header in listOf("Xing", "Info", null)) {
            val result = extract(syntheticMp3(header, 0), safe = true)
            assertEquals(expectedMs * 1000L, result.initialDurationUs)
            assertEquals(100, result.samples)
        }
    }

    @Test fun media3PlaybackExtractorPreservesNormalFiles() {
        for (header in listOf("Xing", "Info")) {
            val bytes = syntheticMp3(header, 100)
            val before = extract(bytes, safe = false)
            val after = extract(bytes, safe = true)
            assertEquals(before, after)
            assertTrue(after.initialDurationUs > 0L)
        }
    }

    @Test fun malformedId3LengthDoesNotPreventMp3Playback() {
        val text = byteArrayOf(0) + "broken".toByteArray(Charsets.US_ASCII)
        val frame = "TLEN".toByteArray(Charsets.US_ASCII) + ByteArray(6) + text
        put32(frame, 4, text.size)
        val id3 = byteArrayOf('I'.code.toByte(), 'D'.code.toByte(), '3'.code.toByte(), 3, 0, 0, 0, 0, 0, frame.size.toByte()) + frame
        val result = extract(id3 + syntheticMp3("Xing", 0), safe = true)
        assertEquals(100, result.samples)
        assertEquals(expectedMs * 1000L, result.initialDurationUs)
    }
}
