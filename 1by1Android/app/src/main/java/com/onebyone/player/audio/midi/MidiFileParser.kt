package com.onebyone.player.audio.midi

import java.nio.charset.StandardCharsets

/**
 * Pure-Kotlin Standard MIDI File (SMF .mid/.midi and RIFF RMID .rmi) parser.
 * Merges all tracks into a chronologically sorted event stream with sample-accurate
 * timestamps computed from the song's tempo map.
 */
object MidiFileParser {

    enum class EventType {
        NOTE_ON,
        NOTE_OFF,
        PROGRAM_CHANGE,
        CONTROL_CHANGE,
        PITCH_BEND,
    }

    data class MidiEvent(
        val timeSeconds: Double,
        val tick: Long,
        val channel: Int,
        val type: EventType,
        val data1: Int,
        val data2: Int,
    )

    data class MidiSong(
        val events: List<MidiEvent>,
        val durationSeconds: Double,
        val title: String = "",
        val trackCount: Int = 0,
    )

    private data class RawEvent(
        val tick: Long,
        val order: Int,
        val channel: Int,
        val type: EventType,
        val data1: Int,
        val data2: Int,
    )

    private data class TempoChange(
        val tick: Long,
        val microsecondsPerQuarter: Int,
    )

    fun isMidiExtension(ext: String): Boolean {
        val lower = ext.lowercase()
        return lower == "mid" || lower == "midi" || lower == "rmi" || lower == "kar"
    }

    /** Unwraps RIFF RMID (.rmi) container if present, otherwise returns input bytes as-is. */
    fun unwrapSmfBytes(bytes: ByteArray): ByteArray {
        if (bytes.size >= 12 &&
            bytes[0] == 'R'.code.toByte() && bytes[1] == 'I'.code.toByte() &&
            bytes[2] == 'F'.code.toByte() && bytes[3] == 'F'.code.toByte() &&
            bytes[8] == 'R'.code.toByte() && bytes[9] == 'M'.code.toByte() &&
            bytes[10] == 'I'.code.toByte() && bytes[11] == 'D'.code.toByte()
        ) {
            var pos = 12
            while (pos + 8 <= bytes.size) {
                val id0 = bytes[pos]; val id1 = bytes[pos + 1]
                val id2 = bytes[pos + 2]; val id3 = bytes[pos + 3]
                val size = readU32LE(bytes, pos + 4)
                val start = pos + 8
                if (id0 == 'd'.code.toByte() && id1 == 'a'.code.toByte() &&
                    id2 == 't'.code.toByte() && id3 == 'a'.code.toByte()
                ) {
                    val end = (start.toLong() + size.toLong()).coerceIn(0L, bytes.size.toLong()).toInt()
                    if (end > start) return bytes.copyOfRange(start, end)
                    break
                }
                val nextPos = start.toLong() + size.toLong() + (size and 1).toLong()
            pos = if (size < 0 || nextPos > bytes.size.toLong()) start else nextPos.toInt()
                if (pos <= start) break
            }
        }
        return bytes
    }

    fun probeDurationMs(bytes: ByteArray): Long {
        return try {
            val song = parse(bytes)
            com.onebyone.player.model.SafeAudio.fromSeconds(song.durationSeconds + TAIL_SECONDS)
        } catch (_: Throwable) {
            0L
        }
    }

    fun parse(rawBytes: ByteArray): MidiSong {
        val bytes = unwrapSmfBytes(rawBytes)
        if (bytes.size < 14 ||
            bytes[0] != 'M'.code.toByte() || bytes[1] != 'T'.code.toByte() ||
            bytes[2] != 'h'.code.toByte() || bytes[3] != 'd'.code.toByte()
        ) {
            throw IllegalArgumentException("Not a valid Standard MIDI File (missing MThd)")
        }

        val headerLen = readU32BE(bytes, 4)
        if (headerLen < 6 || 8L + headerLen.toLong() > bytes.size.toLong()) {
            throw IllegalArgumentException("Corrupt MIDI header length: $headerLen")
        }

        // format = readU16BE(bytes, 8)
        val numTracks = readU16BE(bytes, 10)
        val division = readU16BE(bytes, 12)
        val isSmpte = (division and 0x8000) != 0
        val ticksPerQuarter = if (!isSmpte) (division and 0x7FFF).coerceAtLeast(1) else 480
        val smpteTicksPerSec = if (isSmpte) {
            val negFps = ((division shr 8) and 0xFF).toByte().toInt()
            val fps = (-negFps).coerceAtLeast(1)
            val subFrames = (division and 0xFF).coerceAtLeast(1)
            fps * subFrames.toDouble()
        } else {
            0.0
        }

        val rawEvents = ArrayList<RawEvent>(1024)
        val tempoChanges = ArrayList<TempoChange>(16)
        var detectedTitle = ""
        var pos = 8 + headerLen
        var maxTick = 0L
        var orderCounter = 0
        var tracksParsed = 0

        while (pos + 8 <= bytes.size && tracksParsed < numTracks) {
            val isMTrk = bytes[pos] == 'M'.code.toByte() &&
                bytes[pos + 1] == 'T'.code.toByte() &&
                bytes[pos + 2] == 'r'.code.toByte() &&
                bytes[pos + 3] == 'k'.code.toByte()
            val chunkLen = readU32BE(bytes, pos + 4)
            val trackStart = pos + 8
            val trackEnd = (trackStart.toLong() + chunkLen.toLong()).coerceIn(trackStart.toLong(), bytes.size.toLong()).toInt()
            pos = trackEnd
            if (!isMTrk) continue
            tracksParsed++

            var p = trackStart
            var tick = 0L
            var runningStatus = 0

            while (p < trackEnd) {
                val (delta, nextP) = readVlq(bytes, p, trackEnd)
                p = nextP
                tick += delta
                if (p >= trackEnd) break

                val b = bytes[p].toInt() and 0xFF
                val status: Int
                if (b >= 0x80) {
                    status = b
                    p++
                    if (status < 0xF0) runningStatus = status
                } else {
                    if (runningStatus == 0) break
                    status = runningStatus
                }

                when {
                    status == 0xFF -> {
                        if (p >= trackEnd) break
                        val metaType = bytes[p++].toInt() and 0xFF
                        val (len, afterLen) = readVlq(bytes, p, trackEnd)
                        p = afterLen
                        val lenInt = len.toInt()
                        val metaEnd = (p + lenInt).coerceAtMost(trackEnd)
                        if (metaType == 0x51 && lenInt >= 3 && p + 3 <= trackEnd) {
                            val usPerQuarter =
                                ((bytes[p].toInt() and 0xFF) shl 16) or
                                    ((bytes[p + 1].toInt() and 0xFF) shl 8) or
                                    (bytes[p + 2].toInt() and 0xFF)
                            if (usPerQuarter > 0) {
                                tempoChanges.add(TempoChange(tick, usPerQuarter))
                            }
                        } else if (metaType == 0x03 && detectedTitle.isEmpty() && lenInt > 0 && metaEnd > p) {
                            val text = String(bytes, p, metaEnd - p, StandardCharsets.UTF_8).trim()
                            if (text.isNotEmpty()) detectedTitle = text
                        } else if (metaType == 0x2F) {
                            if (tick > maxTick) maxTick = tick
                            p = trackEnd
                            break
                        }
                        p = metaEnd
                    }

                    status == 0xF0 || status == 0xF7 -> {
                        val (len, afterLen) = readVlq(bytes, p, trackEnd)
                        p = (afterLen + len.toInt()).coerceAtMost(trackEnd)
                    }

                    status >= 0xF1 -> {
                        // System common/realtime - skip payload if any
                        p += when (status) {
                            0xF2 -> 2
                            0xF1, 0xF3 -> 1
                            else -> 0
                        }
                    }

                    else -> {
                        val hi = status and 0xF0
                        val ch = status and 0x0F
                        when (hi) {
                            0x80 -> {
                                if (p + 2 > trackEnd) { p = trackEnd; break }
                                val note = bytes[p++].toInt() and 0x7F
                                val vel = bytes[p++].toInt() and 0x7F
                                rawEvents.add(RawEvent(tick, orderCounter++, ch, EventType.NOTE_OFF, note, vel))
                            }
                            0x90 -> {
                                if (p + 2 > trackEnd) { p = trackEnd; break }
                                val note = bytes[p++].toInt() and 0x7F
                                val vel = bytes[p++].toInt() and 0x7F
                                val type = if (vel == 0) EventType.NOTE_OFF else EventType.NOTE_ON
                                rawEvents.add(RawEvent(tick, orderCounter++, ch, type, note, vel))
                            }
                            0xA0 -> {
                                p = (p + 2).coerceAtMost(trackEnd) // poly aftertouch
                            }
                            0xB0 -> {
                                if (p + 2 > trackEnd) { p = trackEnd; break }
                                val cc = bytes[p++].toInt() and 0x7F
                                val value = bytes[p++].toInt() and 0x7F
                                rawEvents.add(RawEvent(tick, orderCounter++, ch, EventType.CONTROL_CHANGE, cc, value))
                            }
                            0xC0 -> {
                                if (p + 1 > trackEnd) { p = trackEnd; break }
                                val prog = bytes[p++].toInt() and 0x7F
                                rawEvents.add(RawEvent(tick, orderCounter++, ch, EventType.PROGRAM_CHANGE, prog, 0))
                            }
                            0xD0 -> {
                                p = (p + 1).coerceAtMost(trackEnd) // channel pressure
                            }
                            0xE0 -> {
                                if (p + 2 > trackEnd) { p = trackEnd; break }
                                val lsb = bytes[p++].toInt() and 0x7F
                                val msb = bytes[p++].toInt() and 0x7F
                                val bend14 = (msb shl 7) or lsb
                                rawEvents.add(RawEvent(tick, orderCounter++, ch, EventType.PITCH_BEND, bend14, 0))
                            }
                        }
                    }
                }
                if (tick > maxTick) maxTick = tick
            }
        }

        rawEvents.sortWith(compareBy<RawEvent> { it.tick }.thenBy { it.order })
        tempoChanges.sortBy { it.tick }

        // Build tempo timeline and convert ticks -> seconds
        val events = ArrayList<MidiEvent>(rawEvents.size)
        if (isSmpte) {
            for (ev in rawEvents) {
                events.add(
                    MidiEvent(
                        timeSeconds = ev.tick / smpteTicksPerSec,
                        tick = ev.tick,
                        channel = ev.channel,
                        type = ev.type,
                        data1 = ev.data1,
                        data2 = ev.data2,
                    )
                )
            }
            val duration = maxTick / smpteTicksPerSec
            return MidiSong(events, duration, detectedTitle, tracksParsed)
        }

        // Standard TPQN tempo map
        var tempoIdx = 0
        var currentUsPerQuarter = 500_000 // default 120 BPM
        var lastTempoTick = 0L
        var accSeconds = 0.0

        fun tickToSeconds(targetTick: Long): Double {
            while (tempoIdx < tempoChanges.size && tempoChanges[tempoIdx].tick <= targetTick) {
                val tc = tempoChanges[tempoIdx++]
                if (tc.tick > lastTempoTick) {
                    accSeconds += (tc.tick - lastTempoTick) * (currentUsPerQuarter / 1_000_000.0) / ticksPerQuarter
                    lastTempoTick = tc.tick
                }
                currentUsPerQuarter = tc.microsecondsPerQuarter
            }
            return accSeconds + (targetTick - lastTempoTick) * (currentUsPerQuarter / 1_000_000.0) / ticksPerQuarter
        }

        for (ev in rawEvents) {
            val sec = tickToSeconds(ev.tick)
            events.add(
                MidiEvent(
                    timeSeconds = sec,
                    tick = ev.tick,
                    channel = ev.channel,
                    type = ev.type,
                    data1 = ev.data1,
                    data2 = ev.data2,
                )
            )
        }

        val totalDuration = tickToSeconds(maxTick)
        return MidiSong(
            events = events,
            durationSeconds = totalDuration.coerceAtLeast(0.0),
            title = detectedTitle,
            trackCount = tracksParsed,
        )
    }

    private fun readVlq(bytes: ByteArray, start: Int, end: Int): Pair<Long, Int> {
        var value = 0L
        var p = start
        var count = 0
        while (p < end && count < 4) {
            val b = bytes[p++].toInt() and 0xFF
            value = (value shl 7) or (b and 0x7F).toLong()
            count++
            if ((b and 0x80) == 0) break
        }
        return Pair(value, p)
    }

    private fun readU16BE(b: ByteArray, o: Int): Int =
        ((b[o].toInt() and 0xFF) shl 8) or (b[o + 1].toInt() and 0xFF)

    private fun readU32BE(b: ByteArray, o: Int): Int =
        ((b[o].toInt() and 0xFF) shl 24) or
            ((b[o + 1].toInt() and 0xFF) shl 16) or
            ((b[o + 2].toInt() and 0xFF) shl 8) or
            (b[o + 3].toInt() and 0xFF)

    private fun readU32LE(b: ByteArray, o: Int): Int =
        (b[o].toInt() and 0xFF) or
            ((b[o + 1].toInt() and 0xFF) shl 8) or
            ((b[o + 2].toInt() and 0xFF) shl 16) or
            ((b[o + 3].toInt() and 0xFF) shl 24)

    const val TAIL_SECONDS = 1.5
}
