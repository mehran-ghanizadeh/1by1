package com.onebyone.player.audio

import androidx.media3.common.C
import androidx.media3.common.audio.AudioProcessor.AudioFormat
import androidx.media3.common.audio.BaseAudioProcessor
import androidx.media3.common.util.UnstableApi
import java.nio.ByteBuffer
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.log10
import kotlin.math.pow
import kotlin.math.sin

object EqConstants {
    const val BAND_COUNT = 10
    val BAND_FREQUENCIES = floatArrayOf(
        31f, 62f, 125f, 250f, 500f, 1000f, 2000f, 4000f, 8000f, 16000f
    )
    val BAND_LABELS = listOf(
        "31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"
    )
    const val GAIN_MIN_DB = -12f
    const val GAIN_MAX_DB = 12f
    const val Q = 0.8f
    const val CUSTOM_PRESET = "Custom"

    data class EqPreset(val name: String, val gains: FloatArray)

    val PRESETS: List<EqPreset> = listOf(
        EqPreset("Flat", floatArrayOf(0f, 0f, 0f, 0f, 0f, 0f, 0f, 0f, 0f, 0f)),
        EqPreset("Bass Boost", floatArrayOf(6f, 5f, 4f, 2f, 0f, 0f, 0f, 0f, 0f, 0f)),
        EqPreset("Treble Boost", floatArrayOf(0f, 0f, 0f, 0f, 0f, 0f, 1f, 3f, 5f, 6f)),
        EqPreset("Vocal", floatArrayOf(-2f, -2f, -1f, 1f, 3f, 4f, 3f, 1f, 0f, -1f)),
        EqPreset("Rock", floatArrayOf(4f, 3f, 2f, 0f, -1f, -1f, 0f, 2f, 3f, 4f)),
        EqPreset("Pop", floatArrayOf(-1f, 1f, 3f, 4f, 3f, 0f, -1f, -1f, 1f, 2f)),
        EqPreset("Classical", floatArrayOf(3f, 2f, 1f, 0f, 0f, 0f, -1f, -1f, 1f, 2f)),
        EqPreset("Dance", floatArrayOf(5f, 4f, 2f, 0f, 0f, -2f, -2f, 0f, 3f, 4f)),
    )

    fun clampGain(db: Float): Float =
        if (db.isFinite()) db.coerceIn(GAIN_MIN_DB, GAIN_MAX_DB) else 0f

    fun presetGains(name: String): FloatArray? =
        PRESETS.firstOrNull { it.name.equals(name.trim(), ignoreCase = true) }?.gains?.copyOf()

    fun presetForGains(gains: FloatArray): String {
        if (gains.size != BAND_COUNT) return CUSTOM_PRESET
        val match = PRESETS.firstOrNull { preset ->
            preset.gains.indices.all { i -> abs(preset.gains[i] - gains[i]) < 0.05f }
        }
        return match?.name ?: CUSTOM_PRESET
    }
}

/**
 * Lock-free shared EQ parameters updated from UI and read on ExoPlayer's audio thread.
 */
class SharedEqParams {
    private val enabledRef = AtomicBoolean(true)
    private val gainsRef = AtomicReference(FloatArray(EqConstants.BAND_COUNT) { 0f })
    private val revisionRef = AtomicInteger(1)

    var enabled: Boolean
        get() = enabledRef.get()
        set(value) {
            enabledRef.set(value)
            revisionRef.incrementAndGet()
        }

    fun getGains(): FloatArray = gainsRef.get().copyOf()

    fun setGains(newGains: FloatArray) {
        val clamped = FloatArray(EqConstants.BAND_COUNT) { i ->
            EqConstants.clampGain(newGains.getOrElse(i) { 0f })
        }
        gainsRef.set(clamped)
        revisionRef.incrementAndGet()
    }

    fun setBandGain(bandIndex: Int, db: Float) {
        if (bandIndex !in 0 until EqConstants.BAND_COUNT) return
        val copy = gainsRef.get().copyOf()
        copy[bandIndex] = EqConstants.clampGain(db)
        gainsRef.set(copy)
        revisionRef.incrementAndGet()
    }

    fun revision(): Int = revisionRef.get()
}

/**
 * Normalized transposed-direct-form-II biquad coefficients (RBJ Audio EQ Cookbook).
 */
data class BiquadCoeffs(
    val b0: Float,
    val b1: Float,
    val b2: Float,
    val a1: Float,
    val a2: Float,
) {
    companion object {
        val IDENTITY = BiquadCoeffs(1f, 0f, 0f, 0f, 0f)

        fun peaking(freq: Float, sampleRate: Float, gainDb: Float, q: Float = EqConstants.Q): BiquadCoeffs {
            if (sampleRate <= 0f || freq >= sampleRate * 0.5f * 0.95f || gainDb == 0f) {
                return IDENTITY
            }
            val a = 10.0.pow((gainDb / 40.0)).toFloat()
            val w0 = (2.0 * PI * freq / sampleRate).toFloat()
            val sw = sin(w0.toDouble()).toFloat()
            val cw = cos(w0.toDouble()).toFloat()
            val alpha = sw / (2f * q)
            val a0 = 1f + alpha / a
            return BiquadCoeffs(
                b0 = (1f + alpha * a) / a0,
                b1 = (-2f * cw) / a0,
                b2 = (1f - alpha * a) / a0,
                a1 = (-2f * cw) / a0,
                a2 = (1f - alpha / a) / a0,
            )
        }
    }
}

class BiquadState {
    var z1: Float = 0f
    var z2: Float = 0f

    companion object {
        /** Filter state values below this magnitude are flushed to zero. */
        const val DENORMAL_THRESHOLD = 1e-20f
    }

    fun reset() {
        z1 = 0f
        z2 = 0f
    }

    fun process(c: BiquadCoeffs, x: Float): Float {
        val y = c.b0 * x + z1
        z1 = c.b1 * x - c.a1 * y + z2
        z2 = c.b2 * x - c.a2 * y
        // Flush denormals (very slow on some CPUs), as in 1by1Rust.
        if (abs(z1) < DENORMAL_THRESHOLD) z1 = 0f
        if (abs(z2) < DENORMAL_THRESHOLD) z2 = 0f
        return y
    }
}

/**
 * Pure Kotlin 10-band cascaded RBJ peaking biquad DSP engine (zero Android framework deps).
 */
class TenBandEqEngine {
    private var sampleRate: Int = 44100
    private var channels: Int = 2
    private var seenRevision: Int = -1
    var isActive: Boolean = false
        private set

    private val coeffs = Array(EqConstants.BAND_COUNT) { BiquadCoeffs.IDENTITY }
    private var states: Array<Array<BiquadState>> = createStates(2)

    private fun createStates(ch: Int): Array<Array<BiquadState>> =
        Array(ch.coerceAtLeast(1)) { Array(EqConstants.BAND_COUNT) { BiquadState() } }

    fun configure(newSampleRate: Int, newChannels: Int) {
        sampleRate = newSampleRate.coerceAtLeast(8000)
        val safeChannels = newChannels.coerceAtLeast(1)
        if (safeChannels != channels || states.size != safeChannels) {
            channels = safeChannels
            states = createStates(safeChannels)
        }
        seenRevision = -1
    }

    fun resetStates() {
        for (chStates in states) {
            for (s in chStates) s.reset()
        }
    }

    fun refreshIfNeeded(params: SharedEqParams, force: Boolean = false) {
        val rev = params.revision()
        if (!force && rev == seenRevision) return
        seenRevision = rev
        val gains = params.getGains()
        isActive = params.enabled && gains.any { it != 0f }
        for (b in 0 until EqConstants.BAND_COUNT) {
            coeffs[b] = BiquadCoeffs.peaking(
                freq = EqConstants.BAND_FREQUENCIES[b],
                sampleRate = sampleRate.toFloat(),
                gainDb = EqConstants.clampGain(gains[b]),
                q = EqConstants.Q,
            )
        }
    }

    fun processSample(channel: Int, sample: Float): Float {
        if (!isActive) return sample
        val chStates = states.getOrNull(channel) ?: return sample
        var y = sample
        for (b in 0 until EqConstants.BAND_COUNT) {
            y = chStates[b].process(coeffs[b], y)
        }
        return if (y.isFinite()) y else 0f
    }

    companion object {
        /**
         * Analytical steady-state magnitude response (dB) of the 10-band cascade at [freq].
         */
        fun magnitudeResponseDb(freq: Float, sampleRate: Float, gains: FloatArray): Float {
            val w = 2.0 * PI * freq / sampleRate
            val cos1 = cos(w)
            val sin1 = sin(w)
            val cos2 = cos(2.0 * w)
            val sin2 = sin(2.0 * w)
            var mag = 1.0
            for (b in 0 until EqConstants.BAND_COUNT) {
                val c = BiquadCoeffs.peaking(
                    EqConstants.BAND_FREQUENCIES[b],
                    sampleRate,
                    EqConstants.clampGain(gains.getOrElse(b) { 0f }),
                    EqConstants.Q,
                )
                val numRe = c.b0 + c.b1 * cos1 + c.b2 * cos2
                val numIm = -(c.b1 * sin1 + c.b2 * sin2)
                val denRe = 1.0 + c.a1 * cos1 + c.a2 * cos2
                val denIm = -(c.a1 * sin1 + c.a2 * sin2)
                mag *= hypot(numRe, numIm) / hypot(denRe, denIm)
            }
            return (20.0 * log10(mag.coerceAtLeast(1e-12))).toFloat()
        }
    }
}

@UnstableApi
class TenBandEqAudioProcessor(
    private val params: SharedEqParams,
) : BaseAudioProcessor() {

    private val engine = TenBandEqEngine()
    private var encoding: Int = C.ENCODING_INVALID
    private var channelCount: Int = 0

    override fun onConfigure(inputAudioFormat: AudioFormat): AudioFormat {
        val supported = inputAudioFormat.encoding == C.ENCODING_PCM_16BIT ||
            inputAudioFormat.encoding == C.ENCODING_PCM_FLOAT
        if (!supported || inputAudioFormat.channelCount <= 0 || inputAudioFormat.sampleRate <= 0) {
            return AudioFormat.NOT_SET
        }
        encoding = inputAudioFormat.encoding
        channelCount = inputAudioFormat.channelCount
        engine.configure(inputAudioFormat.sampleRate, inputAudioFormat.channelCount)
        engine.refreshIfNeeded(params, force = true)
        return inputAudioFormat
    }

    override fun queueInput(inputBuffer: ByteBuffer) {
        val remaining = inputBuffer.remaining()
        if (remaining == 0) return

        engine.refreshIfNeeded(params)
        val out = replaceOutputBuffer(remaining)

        if (!engine.isActive) {
            out.put(inputBuffer)
            out.flip()
            return
        }

        val chCount = channelCount.coerceAtLeast(1)
        when (encoding) {
            C.ENCODING_PCM_16BIT -> {
                val totalSamples = remaining / 2
                var ch = 0
                for (i in 0 until totalSamples) {
                    val sample = inputBuffer.short.toFloat() / 32768f
                    val processed = engine.processSample(ch, sample).coerceIn(-1f, 1f)
                    val outShort = (processed * 32767f).toInt().coerceIn(-32768, 32767).toShort()
                    out.putShort(outShort)
                    ch++
                    if (ch == chCount) ch = 0
                }
            }
            C.ENCODING_PCM_FLOAT -> {
                val totalSamples = remaining / 4
                var ch = 0
                for (i in 0 until totalSamples) {
                    val sample = inputBuffer.float
                    val processed = engine.processSample(ch, sample).coerceIn(-1f, 1f)
                    out.putFloat(processed)
                    ch++
                    if (ch == chCount) ch = 0
                }
            }
            else -> {
                out.put(inputBuffer)
            }
        }
        out.flip()
    }

    override fun onFlush() {
        engine.resetStates()
        engine.refreshIfNeeded(params, force = true)
    }

    override fun onReset() {
        engine.resetStates()
        encoding = C.ENCODING_INVALID
        channelCount = 0
    }
}
