package com.onebyone.player.audio.midi

import java.io.OutputStream
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.tanh

/**
 * Pure-Kotlin polyphonic MIDI synthesizer that renders a [MidiFileParser.MidiSong]
 * to 44.1 kHz 16-bit stereo PCM / WAV using either a loaded [SoundFont2] or a built-in
 * General MIDI synthesizer fallback (so MIDI files always produce musical audio even
 * without an external .sf2 file).
 */
object MidiSynthesizer {

    const val SAMPLE_RATE = 44_100
    const val CHANNELS = 2
    private const val MAX_VOICES = 64
    private const val BLOCK_FRAMES = 256

    private enum class EnvStage { ATTACK, DECAY, SUSTAIN, RELEASE, DONE }

    private class ChannelState {
        var bankMsb: Int = 0
        var program: Int = 0
        var volume: Float = 100f / 127f
        var expression: Float = 1f
        var pan: Float = 0f // -1..1
        var pitchBendSemitones: Float = 0f // +-2 semitones default
        var sustainPedal: Boolean = false
    }

    private class Voice(
        val channel: Int,
        val note: Int,
        val velocityGain: Float,
        val isDrum: Boolean,
        val sf2Region: SoundFont2.Region?,
        val program: Int,
    ) {
        var pos: Double = sf2Region?.sampleStart?.toDouble() ?: 0.0
        var phase: Double = 0.0
        var ageSamples: Long = 0L
        var stage: EnvStage = EnvStage.ATTACK
        var envLevel: Float = 0f
        var heldBySustain: Boolean = false
        var noiseState: Int = (note * 1103515245 + 12345)

        val attackRate: Float
        val decayRate: Float
        val sustainLevel: Float
        val releaseRate: Float
        val basePan: Float
        val regionGain: Float

        init {
            if (sf2Region != null) {
                attackRate = 1f / (sf2Region.attackSec * SAMPLE_RATE).coerceAtLeast(1f)
                decayRate = 1f / (sf2Region.decaySec * SAMPLE_RATE).coerceAtLeast(1f)
                sustainLevel = sf2Region.sustainLevel
                releaseRate = 1f / (sf2Region.releaseSec * SAMPLE_RATE).coerceAtLeast(1f)
                basePan = sf2Region.pan
                regionGain = sf2Region.attenuationGain
            } else {
                val (a, d, s, r) = builtInAdsr(program, isDrum, note)
                attackRate = 1f / (a * SAMPLE_RATE).coerceAtLeast(1f)
                decayRate = 1f / (d * SAMPLE_RATE).coerceAtLeast(1f)
                sustainLevel = s
                releaseRate = 1f / (r * SAMPLE_RATE).coerceAtLeast(1f)
                basePan = 0f
                regionGain = 1f
            }
        }

        fun nextNoise(): Float {
            noiseState = noiseState * 1664525 + 1013904223
            return ((noiseState ushr 16) and 0x7FFF) / 16383.5f - 1f
        }
    }

    /**
     * Renders [song] directly as a complete RIFF WAVE (44.1 kHz, 16-bit stereo) stream.
     * Returns total PCM frames written.
     */
    fun renderToWavStream(
        song: MidiFileParser.MidiSong,
        soundFont: SoundFont2?,
        output: OutputStream,
    ): Long {
        val totalSeconds = if (song.durationSeconds.isFinite()) {
            (song.durationSeconds + MidiFileParser.TAIL_SECONDS).coerceAtLeast(0.5)
        } else {
            throw java.io.IOException("Invalid MIDI duration")
        }
        val totalFrames = (totalSeconds * SAMPLE_RATE).toLong().coerceAtMost(SAMPLE_RATE.toLong() * 3600L)
        val dataBytes = totalFrames * CHANNELS * 2L

        writeWavHeader(output, dataBytes)

        val channels = Array(16) { idx ->
            ChannelState().apply {
                if (idx == 9) bankMsb = 128 // MIDI channel 10 (0-based 9) = percussion
            }
        }
        val voices = ArrayList<Voice>(MAX_VOICES)
        val events = song.events
        var eventIdx = 0
        var currentFrame = 0L

        val mixL = FloatArray(BLOCK_FRAMES)
        val mixR = FloatArray(BLOCK_FRAMES)
        val outBuf = ByteArray(BLOCK_FRAMES * CHANNELS * 2)

        while (currentFrame < totalFrames) {
            val framesThisBlock = minOf(BLOCK_FRAMES.toLong(), totalFrames - currentFrame).toInt()
            val blockEndSec = (currentFrame + framesThisBlock).toDouble() / SAMPLE_RATE

            // Process MIDI events scheduled up to the end of this block
            while (eventIdx < events.size && events[eventIdx].timeSeconds <= blockEndSec) {
                val ev = events[eventIdx++]
                val ch = channels[ev.channel and 0x0F]
                when (ev.type) {
                    MidiFileParser.EventType.PROGRAM_CHANGE -> {
                        ch.program = ev.data1
                    }
                    MidiFileParser.EventType.CONTROL_CHANGE -> {
                        when (ev.data1) {
                            0 -> if (ev.channel != 9) ch.bankMsb = ev.data2
                            7 -> ch.volume = ev.data2 / 127f
                            10 -> ch.pan = ((ev.data2 - 64) / 63f).coerceIn(-1f, 1f)
                            11 -> ch.expression = ev.data2 / 127f
                            64 -> {
                                val down = ev.data2 >= 64
                                if (ch.sustainPedal && !down) {
                                    for (v in voices) {
                                        if (v.channel == ev.channel && v.heldBySustain) {
                                            v.heldBySustain = false
                                            v.stage = EnvStage.RELEASE
                                        }
                                    }
                                }
                                ch.sustainPedal = down
                            }
                            120, 123 -> {
                                for (v in voices) {
                                    if (v.channel == ev.channel) {
                                        v.heldBySustain = false
                                        v.stage = EnvStage.RELEASE
                                    }
                                }
                            }
                            121 -> {
                                ch.volume = 100f / 127f
                                ch.expression = 1f
                                ch.pan = 0f
                                ch.pitchBendSemitones = 0f
                                ch.sustainPedal = false
                            }
                        }
                    }
                    MidiFileParser.EventType.PITCH_BEND -> {
                        ch.pitchBendSemitones = ((ev.data1 - 8192) / 8192f) * 2f
                    }
                    MidiFileParser.EventType.NOTE_ON -> {
                        val isDrum = ev.channel == 9
                        val bank = if (isDrum) 128 else ch.bankMsb
                        val velGain = (ev.data2 / 127f).pow(1.6f)
                        val regions = soundFont?.findRegions(bank, ch.program, ev.data1, ev.data2)
                        if (!regions.isNullOrEmpty()) {
                            for (r in regions) {
                                addVoice(
                                    voices,
                                    Voice(ev.channel, ev.data1, velGain, isDrum, r, ch.program)
                                )
                            }
                        } else {
                            addVoice(
                                voices,
                                Voice(ev.channel, ev.data1, velGain, isDrum, null, ch.program)
                            )
                        }
                    }
                    MidiFileParser.EventType.NOTE_OFF -> {
                        for (v in voices) {
                            if (v.channel == ev.channel && v.note == ev.data1 &&
                                v.stage != EnvStage.RELEASE && v.stage != EnvStage.DONE
                            ) {
                                if (ch.sustainPedal && !v.isDrum) {
                                    v.heldBySustain = true
                                } else {
                                    v.stage = EnvStage.RELEASE
                                }
                            }
                        }
                    }
                }
            }

            mixL.fill(0f, 0, framesThisBlock)
            mixR.fill(0f, 0, framesThisBlock)

            val sfSamples = soundFont?.sampleData
            var vi = voices.size - 1
            while (vi >= 0) {
                val v = voices[vi]
                val ch = channels[v.channel]
                val chGain = ch.volume * ch.expression * v.velocityGain * v.regionGain * 0.28f
                val pan = (ch.pan + v.basePan).coerceIn(-1f, 1f)
                val angle = (pan + 1f) * (PI * 0.25)
                val gainL = chGain * cos(angle).toFloat()
                val gainR = chGain * sin(angle).toFloat()

                val region = v.sf2Region
                if (region != null && sfSamples != null) {
                    val semitones = (v.note - region.rootKey) +
                        region.coarseTuneSemitones +
                        (region.fineTuneCents + region.pitchCorrectionCents) / 100.0 +
                        ch.pitchBendSemitones
                    val step = (region.sampleRate.toDouble() / SAMPLE_RATE) * 2.0.pow(semitones / 12.0)
                    val loopEnabled = (region.sampleModes == 1 || region.sampleModes == 3) &&
                        region.loopEnd > region.loopStart

                    for (f in 0 until framesThisBlock) {
                        val env = advanceEnvelope(v)
                        if (v.stage == EnvStage.DONE) break

                        val idx = v.pos.toInt()
                        if (idx >= region.sampleEnd - 1) {
                            v.stage = EnvStage.DONE
                            break
                        }
                        val frac = (v.pos - idx).toFloat()
                        val s0 = sfSamples[idx].toFloat()
                        val s1 = sfSamples[idx + 1].toFloat()
                        val sample = ((s0 + (s1 - s0) * frac) / 32768f) * env
                        mixL[f] += sample * gainL
                        mixR[f] += sample * gainR

                        v.pos += step
                        if (loopEnabled && v.pos >= region.loopEnd) {
                            if (region.sampleModes == 1 || v.stage != EnvStage.RELEASE) {
                                val loopLen = (region.loopEnd - region.loopStart).toDouble()
                                v.pos = region.loopStart + ((v.pos - region.loopStart) % loopLen)
                            }
                        }
                        v.ageSamples++
                    }
                } else {
                    // Built-in pure-Kotlin General MIDI synth voice
                    val freq = 440.0 * 2.0.pow((v.note - 69.0 + ch.pitchBendSemitones) / 12.0)
                    val phaseInc = (2.0 * PI * freq) / SAMPLE_RATE
                    for (f in 0 until framesThisBlock) {
                        val env = advanceEnvelope(v)
                        if (v.stage == EnvStage.DONE) break
                        val raw = if (v.isDrum) {
                            synthesizeDrumSample(v)
                        } else {
                            synthesizeGmSample(v.program, v.phase)
                        }
                        val sample = raw * env
                        mixL[f] += sample * gainL
                        mixR[f] += sample * gainR
                        v.phase += phaseInc
                        if (v.phase > 2.0 * PI) v.phase -= 2.0 * PI
                        v.ageSamples++
                    }
                }

                if (v.stage == EnvStage.DONE) {
                    voices.removeAt(vi)
                }
                vi--
            }

            // Soft-limit and convert float stereo block -> 16-bit LE PCM
            var o = 0
            for (f in 0 until framesThisBlock) {
                val l = (tanh(mixL[f].toDouble()) * 32767.0).toInt().coerceIn(-32768, 32767)
                val r = (tanh(mixR[f].toDouble()) * 32767.0).toInt().coerceIn(-32768, 32767)
                outBuf[o++] = (l and 0xFF).toByte()
                outBuf[o++] = ((l shr 8) and 0xFF).toByte()
                outBuf[o++] = (r and 0xFF).toByte()
                outBuf[o++] = ((r shr 8) and 0xFF).toByte()
            }
            output.write(outBuf, 0, framesThisBlock * CHANNELS * 2)
            currentFrame += framesThisBlock
        }

        output.flush()
        return totalFrames
    }

    private fun addVoice(voices: ArrayList<Voice>, voice: Voice) {
        if (voices.size >= MAX_VOICES) {
            // Steal oldest releasing voice, or oldest voice overall
            var victimIdx = 0
            var bestScore = Long.MIN_VALUE
            for (i in voices.indices) {
                val v = voices[i]
                val score = v.ageSamples + if (v.stage == EnvStage.RELEASE) 10_000_000L else 0L
                if (score > bestScore) {
                    bestScore = score
                    victimIdx = i
                }
            }
            voices.removeAt(victimIdx)
        }
        voices.add(voice)
    }

    private fun advanceEnvelope(v: Voice): Float {
        when (v.stage) {
            EnvStage.ATTACK -> {
                v.envLevel += v.attackRate
                if (v.envLevel >= 1f) {
                    v.envLevel = 1f
                    v.stage = EnvStage.DECAY
                }
            }
            EnvStage.DECAY -> {
                v.envLevel -= v.decayRate * (1f - v.sustainLevel).coerceAtLeast(0.05f)
                if (v.envLevel <= v.sustainLevel) {
                    v.envLevel = v.sustainLevel
                    v.stage = if (v.isDrum && v.sustainLevel <= 0.01f) EnvStage.DONE else EnvStage.SUSTAIN
                }
            }
            EnvStage.SUSTAIN -> {
                if (v.isDrum) v.stage = EnvStage.RELEASE
            }
            EnvStage.RELEASE -> {
                v.envLevel -= v.releaseRate
                if (v.envLevel <= 0.0005f) {
                    v.envLevel = 0f
                    v.stage = EnvStage.DONE
                }
            }
            EnvStage.DONE -> return 0f
        }
        return v.envLevel
    }

    private data class Adsr(val a: Float, val d: Float, val s: Float, val r: Float)

    private fun builtInAdsr(program: Int, isDrum: Boolean, note: Int): Adsr {
        if (isDrum) {
            return when (note) {
                35, 36 -> Adsr(0.002f, 0.14f, 0.0f, 0.05f) // Kick
                38, 40 -> Adsr(0.002f, 0.16f, 0.0f, 0.06f) // Snare
                42, 44 -> Adsr(0.001f, 0.05f, 0.0f, 0.02f) // Closed HH
                46, 49, 51 -> Adsr(0.002f, 0.45f, 0.0f, 0.25f) // Open HH / Cymbal
                else -> Adsr(0.002f, 0.18f, 0.0f, 0.08f)
            }
        }
        return when (program) {
            in 0..7 -> Adsr(0.004f, 0.55f, 0.35f, 0.30f)   // Piano
            in 8..15 -> Adsr(0.003f, 0.40f, 0.20f, 0.35f)  // Chromatic perc / bells
            in 16..23 -> Adsr(0.010f, 0.10f, 0.85f, 0.12f) // Organ
            in 24..31 -> Adsr(0.003f, 0.45f, 0.25f, 0.25f) // Guitar
            in 32..39 -> Adsr(0.005f, 0.30f, 0.50f, 0.18f) // Bass
            in 40..55 -> Adsr(0.090f, 0.25f, 0.78f, 0.45f) // Strings / Ensemble
            in 56..79 -> Adsr(0.025f, 0.18f, 0.75f, 0.20f) // Brass / Reed / Pipe
            in 80..95 -> Adsr(0.030f, 0.25f, 0.70f, 0.35f) // Synth lead / pad
            else -> Adsr(0.008f, 0.35f, 0.50f, 0.25f)
        }
    }

    private fun synthesizeGmSample(program: Int, phase: Double): Float {
        val s1 = sin(phase)
        return when (program) {
            in 0..7 -> // Piano: warm fundamental + 2nd & 3rd harmonics
                (s1 * 0.62 + sin(phase * 2.0) * 0.26 + sin(phase * 3.0) * 0.12).toFloat()
            in 16..23 -> // Organ: drawbar harmonics
                (s1 * 0.50 + sin(phase * 2.0) * 0.25 + sin(phase * 4.0) * 0.15 + sin(phase * 3.0) * 0.10).toFloat()
            in 24..31 -> // Guitar: plucked bright
                (s1 * 0.55 + sin(phase * 2.0) * 0.25 + sin(phase * 3.0) * 0.13 + sin(phase * 5.0) * 0.07).toFloat()
            in 32..39 -> // Bass: strong fundamental + 2nd
                (s1 * 0.75 + sin(phase * 2.0) * 0.25).toFloat()
            in 40..55 -> // Strings: saw-like soft harmonics
                (s1 * 0.50 + sin(phase * 2.0) * 0.24 + sin(phase * 3.0) * 0.15 + sin(phase * 4.0) * 0.11).toFloat()
            in 56..79 -> // Brass / Reed: odd-rich
                (s1 * 0.52 + sin(phase * 2.0) * 0.18 + sin(phase * 3.0) * 0.20 + sin(phase * 5.0) * 0.10).toFloat()
            else ->
                (s1 * 0.65 + sin(phase * 2.0) * 0.22 + sin(phase * 3.0) * 0.13).toFloat()
        }
    }

    private fun synthesizeDrumSample(v: Voice): Float {
        val t = v.ageSamples.toDouble() / SAMPLE_RATE
        return when (v.note) {
            35, 36 -> { // Kick: pitch-swept sine
                val f = 52.0 + 110.0 * exp(-t * 35.0)
                sin(2.0 * PI * f * t).toFloat()
            }
            38, 40 -> { // Snare: body tone + white noise
                val body = sin(2.0 * PI * 185.0 * t).toFloat() * exp(-t * 18.0).toFloat()
                body * 0.45f + v.nextNoise() * 0.55f
            }
            42, 44, 46, 49, 51 -> { // Hi-hat / cymbal: bright noise
                v.nextNoise() * 0.7f
            }
            else -> { // Toms / percussion
                val baseFreq = 90.0 + ((v.note - 40).coerceIn(0, 36) * 8.0)
                sin(2.0 * PI * baseFreq * t).toFloat() * 0.75f + v.nextNoise() * 0.25f
            }
        }
    }

    private fun writeWavHeader(out: OutputStream, dataBytes: Long) {
        val byteRate = SAMPLE_RATE * CHANNELS * 2
        val blockAlign = CHANNELS * 2
        val chunkSize = (36L + dataBytes).coerceAtMost(0xFFFFFFFFL)
        val header = ByteArray(44)
        fun putAscii(o: Int, s: String) {
            for (i in s.indices) header[o + i] = s[i].code.toByte()
        }
        fun putU32(o: Int, v: Long) {
            header[o] = (v and 0xFF).toByte()
            header[o + 1] = ((v shr 8) and 0xFF).toByte()
            header[o + 2] = ((v shr 16) and 0xFF).toByte()
            header[o + 3] = ((v shr 24) and 0xFF).toByte()
        }
        fun putU16(o: Int, v: Int) {
            header[o] = (v and 0xFF).toByte()
            header[o + 1] = ((v shr 8) and 0xFF).toByte()
        }

        putAscii(0, "RIFF")
        putU32(4, chunkSize)
        putAscii(8, "WAVE")
        putAscii(12, "fmt ")
        putU32(16, 16L)
        putU16(20, 1) // PCM
        putU16(22, CHANNELS)
        putU32(24, SAMPLE_RATE.toLong())
        putU32(28, byteRate.toLong())
        putU16(32, blockAlign)
        putU16(34, 16) // bits per sample
        putAscii(36, "data")
        putU32(40, dataBytes.coerceAtMost(0xFFFFFFFFL))
        out.write(header)
    }
}
