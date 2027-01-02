package com.onebyone.player.audio

import android.net.Uri
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.ParserException
import androidx.media3.common.util.UnstableApi
import androidx.media3.extractor.*
import androidx.media3.extractor.mp3.Mp3Extractor
import androidx.media3.extractor.text.SubtitleParser
import com.onebyone.player.model.Mp3DurationEstimator
import com.onebyone.player.model.SafeAudio
import kotlinx.coroutines.CancellationException
import java.io.IOException

/** Adds a duration estimate for MP3s with missing or invalid duration metadata. */
@OptIn(UnstableApi::class)
class SafeExtractorsFactory(private val delegate: ExtractorsFactory) : ExtractorsFactory {
    override fun createExtractors(): Array<Extractor> = wrap(delegate.createExtractors())

    override fun createExtractors(uri: Uri, responseHeaders: Map<String, List<String>>): Array<Extractor> =
        wrap(delegate.createExtractors(uri, responseHeaders))

    @Deprecated("Deprecated in Media3")
    @Suppress("DEPRECATION")
    override fun experimentalSetTextTrackTranscodingEnabled(textTrackTranscodingEnabled: Boolean): ExtractorsFactory {
        delegate.experimentalSetTextTrackTranscodingEnabled(textTrackTranscodingEnabled)
        return this
    }

    override fun setSubtitleParserFactory(subtitleParserFactory: SubtitleParser.Factory): ExtractorsFactory {
        delegate.setSubtitleParserFactory(subtitleParserFactory)
        return this
    }

    private fun wrap(extractors: Array<Extractor>): Array<Extractor> =
        Array(extractors.size) { SafeExtractor(extractors[it]) }
}

@OptIn(UnstableApi::class)
internal class SafeExtractor(initial: Extractor) : Extractor {
    private var delegate: Extractor = initial
    private val isMp3 = initial.underlyingImplementation is Mp3Extractor
    private lateinit var wrappedOutput: ExtractorOutput
    private var currentInput: ExtractorInput? = null
    private var published = false
    private var retried = false
    private var estimatedUs = C.TIME_UNSET

    private fun valid(d: Long) = d > 0L && d <= SafeAudio.MAX_DURATION_MS * 1000L

    override fun sniff(input: ExtractorInput): Boolean =
        try {
            delegate.sniff(input)
        } catch (e: CancellationException) {
            throw e
        } catch (_: RuntimeException) {
            false
        } catch (_: StackOverflowError) {
            false
        }

    override fun getSniffFailureDetails(): List<SniffFailure> = delegate.sniffFailureDetails

    override fun init(output: ExtractorOutput) {
        wrappedOutput = object : ExtractorOutput {
            override fun track(id: Int, type: Int): TrackOutput = output.track(id, type)
            override fun endTracks() = output.endTracks()
            override fun seekMap(seekMap: SeekMap) {
                published = true
                if (valid(seekMap.durationUs)) {
                    output.seekMap(seekMap)
                    return
                }
                val input = currentInput
                if (isMp3 && estimatedUs == C.TIME_UNSET && input != null) {
                    val ms = try {
                        estimate(input)
                    } catch (e: CancellationException) {
                        throw e
                    } catch (_: IOException) {
                        0L
                    } catch (_: RuntimeException) {
                        0L
                    }
                    if (ms > 0L) estimatedUs = ms * 1000L
                }
                output.seekMap(object : SeekMap {
                    override fun isSeekable(): Boolean = seekMap.isSeekable
                    override fun getDurationUs(): Long =
                        if (valid(seekMap.durationUs)) seekMap.durationUs else estimatedUs
                    override fun getSeekPoints(timeUs: Long): SeekMap.SeekPoints = seekMap.getSeekPoints(timeUs)
                })
            }
        }
        delegate.init(wrappedOutput)
    }

    override fun read(input: ExtractorInput, seekPosition: PositionHolder): Int {
        currentInput = input
        try {
            return try {
                delegate.read(input, seekPosition)
            } catch (e: CancellationException) {
                throw e
            } catch (e: RuntimeException) {
                // Media3 may throw on a malformed ID3 TLEN value before publishing its seek map.
                if (isMp3 && !published && !retried && input.position > 0L) {
                    retried = true
                    input.resetPeekPosition()
                    delegate = Mp3Extractor(TolerantPlayback.MP3_EXTRACTOR_FLAGS)
                    delegate.init(wrappedOutput)
                    delegate.read(input, seekPosition)
                } else {
                    throw e
                }
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: RuntimeException) {
            throw ParserException.createForMalformedContainer("Corrupt or unreadable audio data", e)
        } catch (e: StackOverflowError) {
            throw ParserException.createForMalformedContainer("Corrupt or unreadable audio data", e)
        } finally {
            currentInput = null
        }
    }

    override fun seek(position: Long, timeUs: Long) {
        try {
            delegate.seek(position, timeUs)
        } catch (e: CancellationException) {
            throw e
        } catch (e: RuntimeException) {
            throw IllegalStateException("Unable to seek in corrupt audio data", e)
        }
    }

    override fun release() {
        try {
            delegate.release()
        } catch (_: RuntimeException) {
        }
    }

    override fun getUnderlyingImplementation(): Extractor = delegate.underlyingImplementation

    private fun estimate(input: ExtractorInput): Long {
        val length = input.length
        val position = input.position
        if (length < 0L || position < 0L || length <= position) return 0L
        val remaining = length - position
        val buf = ByteArray(minOf(remaining, Mp3DurationEstimator.PREFIX_BYTES.toLong()).toInt())
        var n = 0
        try {
            while (n < buf.size) {
                val r = input.peek(buf, n, buf.size - n)
                if (r <= 0) break
                n += r
            }
        } finally {
            input.resetPeekPosition()
        }
        return Mp3DurationEstimator.estimatePrefix(buf, n, remaining, trustedHeader = false)
    }
}
