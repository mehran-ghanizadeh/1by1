package com.onebyone.player.model

import java.io.ByteArrayOutputStream
import java.io.InputStream

/** Pure-Kotlin sanitising of audio metadata. 0 always means an unknown duration. */
object SafeAudio {
    /** One year. Anything longer cannot be a plausible audio file. */
    const val MAX_DURATION_MS: Long = 365L * 24L * 60L * 60L * 1000L
    const val MAX_MIDI_BYTES = 32 * 1024 * 1024

    fun duration(ms: Long?): Long =
        if (ms != null && ms > 0L && ms <= MAX_DURATION_MS) ms else 0L

    fun firstDuration(vararg candidates: Long?): Long {
        for (c in candidates) {
            val d = duration(c)
            if (d > 0L) return d
        }
        return 0L
    }

    fun parseDuration(raw: String?): Long = duration(raw?.trim()?.toLongOrNull())

    fun fromMicroseconds(us: Long?): Long =
        if (us != null && us > 0L && us <= MAX_DURATION_MS * 1000L) duration(us / 1000L) else 0L

    fun fromSeconds(seconds: Double): Long {
        if (!seconds.isFinite() || seconds <= 0.0) return 0L
        val ms = seconds * 1000.0
        if (!ms.isFinite() || ms > MAX_DURATION_MS.toDouble()) return 0L
        return duration(ms.toLong())
    }

    fun bitrateKbps(bitsPerSecond: Long?, fallback: Int = 0): Int =
        if (bitsPerSecond != null && bitsPerSecond > 0L)
            (bitsPerSecond / 1000L).coerceAtMost(Int.MAX_VALUE.toLong()).toInt()
        else fallback.coerceAtLeast(0)

    fun clampProgress(value: Float): Float = when {
        value.isNaN() -> 0f
        else -> value.coerceIn(0f, 1f)
    }

    fun progress(positionMs: Long, durationMs: Long): Float {
        val d = duration(durationMs)
        if (d <= 0L) return 0f
        return clampProgress(positionMs.toFloat() / d.toFloat())
    }

    fun seekPosition(fraction: Float, durationMs: Long): Long {
        val d = duration(durationMs)
        if (d <= 0L || !fraction.isFinite()) return 0L
        return (fraction.coerceIn(0f, 1f) * d.toFloat()).toLong().coerceIn(0L, d)
    }

    fun totalDuration(tracks: Iterable<TrackItem>): Long {
        var total = 0L
        for (t in tracks) {
            val d = duration(t.durationMs)
            total = if (Long.MAX_VALUE - total < d) Long.MAX_VALUE else total + d
        }
        return total
    }

    fun formatTotalDuration(ms: Long): String {
        if (duration(ms) > 0L) return Formatters.formatDuration(ms)
        if (ms <= 0L) return "00:00"
        val s = ms / 1000L
        return String.format(java.util.Locale.US, "%d:%02d:%02d", s / 3600L, (s % 3600L) / 60L, s % 60L)
    }

    fun readBounded(input: InputStream, limit: Int): ByteArray {
        val out = ByteArrayOutputStream()
        val buf = ByteArray(16 * 1024)
        var total = 0
        while (true) {
            var n = input.read(buf)
            if (n < 0) break
            if (n == 0) {
                val b = input.read()
                if (b < 0) break
                buf[0] = b.toByte()
                n = 1
            }
            if (n > limit - total) throw java.io.IOException("Audio file is too large to read")
            out.write(buf, 0, n)
            total += n
        }
        return out.toByteArray()
    }

    fun readMidiFile(file: java.io.File): ByteArray =
        file.inputStream().use { readBounded(it, MAX_MIDI_BYTES) }
}

/** Bounded MP3 duration estimate, used only when the reported duration is missing or invalid. */
object Mp3DurationEstimator {
    const val PREFIX_BYTES = 64 * 1024

    data class Frame(
        val version: Int, val layer: Int, val bitrate: Int, val sampleRate: Int,
        val channels: Int, val samples: Int, val size: Int,
    )

    private val V1_L1 = intArrayOf(0,32,64,96,128,160,192,224,256,288,320,352,384,416,448)
    private val V1_L2 = intArrayOf(0,32,48,56,64,80,96,112,128,160,192,224,256,320,384)
    private val V1_L3 = intArrayOf(0,32,40,48,56,64,80,96,112,128,160,192,224,256,320)
    private val V2_L1 = intArrayOf(0,32,48,56,64,80,96,112,128,144,160,176,192,224,256)
    private val V2_L23 = intArrayOf(0,8,16,24,32,40,48,56,64,80,96,112,128,144,160)

    private fun u8(b: ByteArray, i: Int): Int = b[i].toInt() and 255
    private fun u32(b: ByteArray, i: Int): Long =
        (u8(b,i).toLong() shl 24) or (u8(b,i+1).toLong() shl 16) or
            (u8(b,i+2).toLong() shl 8) or u8(b,i+3).toLong()

    private fun matches(b: ByteArray, i: Int, limit: Int, tag: String): Boolean {
        if (i < 0 || i > limit - tag.length) return false
        for (k in tag.indices) if (u8(b, i + k) != tag[k].code) return false
        return true
    }

    fun frameAt(b: ByteArray, i: Int, limit: Int = b.size): Frame? {
        if (i < 0 || limit > b.size || i > limit - 4) return null
        val b1 = u8(b, i + 1)
        val b2 = u8(b, i + 2)
        val b3 = u8(b, i + 3)
        if (u8(b, i) != 255 || (b1 and 0xE0) != 0xE0) return null
        val version = (b1 shr 3) and 3
        val layerBits = (b1 shr 1) and 3
        val bi = (b2 shr 4) and 15
        val si = (b2 shr 2) and 3
        if (version == 1 || layerBits == 0 || bi == 0 || bi == 15 || si == 3) return null
        val layer = 4 - layerBits
        val base = when (si) { 0 -> 44100; 1 -> 48000; else -> 32000 }
        val rate = when (version) { 3 -> base; 2 -> base / 2; else -> base / 4 }
        val kbps = if (version == 3) when (layer) {
            1 -> V1_L1[bi]
            2 -> V1_L2[bi]
            else -> V1_L3[bi]
        } else if (layer == 1) V2_L1[bi] else V2_L23[bi]
        val samples = when (layer) {
            1 -> 384
            2 -> 1152
            else -> if (version == 3) 1152 else 576
        }
        val padding = (b2 shr 1) and 1
        val bitrate = kbps * 1000
        val size = if (layer == 1) (12 * bitrate / rate + padding) * 4
            else samples / 8 * bitrate / rate + padding
        if (size < 4) return null
        return Frame(version, layer, bitrate, rate, if ((b3 shr 6) == 3) 1 else 2, samples, size)
    }

    private fun same(a: Frame, b: Frame) =
        a.version == b.version && a.layer == b.layer && a.sampleRate == b.sampleRate

    fun estimatePrefix(prefix: ByteArray, prefixLength: Int, availableBytes: Long, trustedHeader: Boolean = true): Long {
      try {
        val limit = prefixLength.coerceIn(0, prefix.size)
        if (limit < 4 || availableBytes <= 0L) return 0L
        var start = -1
        var first: Frame? = null
        for (i in 0..limit - 4) {
            val f = frameAt(prefix, i, limit) ?: continue
            val next = frameAt(prefix, i + f.size, limit)
            if ((next != null && same(f, next)) || (i + f.size).toLong() == availableBytes) {
                start = i
                first = f
                break
            }
        }
        val head = first ?: return 0L
        var audioStart = start
        val side = if (head.version == 3) (if (head.channels == 1) 21 else 36)
            else (if (head.channels == 1) 13 else 21)
        val endFrame = minOf(limit, start + head.size)
        val x = start + side
        var headerFrames = 0L
        if (head.layer == 3 && (matches(prefix,x,endFrame,"Xing") || matches(prefix,x,endFrame,"Info"))) {
            audioStart = start + head.size
            if (x + 12 <= endFrame && (u32(prefix, x + 4) and 1L) != 0L) headerFrames = u32(prefix, x + 8)
        } else if (matches(prefix, start + 36, endFrame, "VBRI")) {
            audioStart = start + head.size
            if (start + 54 <= endFrame) headerFrames = u32(prefix, start + 50)
        }
        if (trustedHeader && headerFrames > 0L) {
            val d = SafeAudio.duration(headerFrames * head.samples * 1000L / head.sampleRate)
            if (d > 0L) return d
        }
        val complete = availableBytes <= limit.toLong()
        var end = availableBytes
        if (complete) {
            end = limit.toLong()
            if (limit >= 128 && matches(prefix, limit - 128, limit, "TAG")) end -= 128L
        }
        if (audioStart.toLong() >= end) return 0L
        var p = audioStart
        var bytes = 0L
        var samples = 0L
        while (p <= limit - 4) {
            val f = frameAt(prefix, p, limit) ?: break
            if (!same(head, f) || p.toLong() + f.size > end || p + f.size > limit) break
            bytes += f.size
            samples += f.samples
            p += f.size
        }
        if (complete && bytes > 0L && p.toLong() >= end)
            return SafeAudio.duration(samples * 1000L / head.sampleRate)
        val audioBytes = (end - audioStart).toDouble()
        if (bytes > 0L)
            return SafeAudio.fromSeconds(audioBytes * samples.toDouble() / bytes.toDouble() / head.sampleRate)
        return SafeAudio.fromSeconds(audioBytes * 8.0 / head.bitrate)
      } catch (_: Throwable) {
        return 0L
      }
    }

    private fun readUpTo(input: InputStream, b: ByteArray, offset: Int, length: Int): Int {
        var total = 0
        while (total < length) {
            val r = input.read(b, offset + total, length - total)
            if (r < 0) break
            if (r == 0) {
                val c = input.read()
                if (c < 0) break
                b[offset + total++] = c.toByte()
            } else total += r
        }
        return total
    }

    /** Skips ID3v2 tags and reads only a bounded prefix. Returns 0 when the file cannot be estimated. */
    fun estimate(input: InputStream, length: Long, trustedHeader: Boolean = true): Long {
        if (length <= 0L) return 0L
        return try {
            var consumed = 0L
            var tags = 0
            while (tags <= 32) {
                val h = ByteArray(10)
                val got = readUpTo(input, h, 0, 10)
                var tag = 0L
                if (got == 10 && matches(h,0,10,"ID3") && (6..9).all { (u8(h,it) and 128) == 0 }) {
                    for (i in 6..9) tag = (tag shl 7) or u8(h,i).toLong()
                    tag += 10L
                    if (u8(h,3) == 4 && (u8(h,5) and 16) != 0) tag += 10L
                }
                if (tag > 0L) {
                    tags++
                    if (consumed + tag >= length) return 0L
                    var skip = tag - 10L
                    val discard = ByteArray(8192)
                    while (skip > 0L) {
                        val r = readUpTo(input, discard, 0, minOf(skip, discard.size.toLong()).toInt())
                        if (r <= 0) return 0L
                        skip -= r.toLong()
                    }
                    consumed += tag
                    continue
                }
                val prefix = ByteArray(minOf(PREFIX_BYTES.toLong(), maxOf(got.toLong(), length - consumed)).toInt())
                System.arraycopy(h, 0, prefix, 0, got)
                val n = got + readUpTo(input, prefix, got, prefix.size - got)
                return estimatePrefix(prefix, n, length - consumed, trustedHeader)
            }
            0L
        } catch (_: Throwable) {
            0L
        }
    }
}
