package com.onebyone.player.ui.cassette

import java.io.File
import java.io.RandomAccessFile
import java.util.Locale

/**
 * Deterministic cassette colours derived from the track itself, identical on Windows and Android.
 *
 * Primary source: a fast content fingerprint (file size + first/last 32 KiB) hashed with
 * FNV-1a 64-bit and a SplitMix64 finalizer. Fallback when the file cannot be read or its size is
 * unknown: the same hash over the lower-cased file name.
 */
object TrackColorHash {
    private const val FNV_OFFSET = 0xcbf29ce484222325UL
    private const val FNV_PRIME = 0x100000001b3UL
    const val FULL_READ_LIMIT = 65536L
    const val CHUNK = 32768

    private fun feed(h0: ULong, bytes: ByteArray, len: Int = bytes.size): ULong {
        var h = h0
        for (i in 0 until len) {
            h = h xor bytes[i].toUByte().toULong()
            h *= FNV_PRIME
        }
        return h
    }

    private fun feedSize(h0: ULong, size: Long): ULong {
        var h = h0
        for (i in 0 until 8) {
            h = h xor ((size ushr (8 * i)) and 0xFF).toULong()
            h *= FNV_PRIME
        }
        return h
    }

    fun splitMix64(h0: ULong): ULong {
        var h = h0
        h = h xor (h shr 30)
        h *= 0xbf58476d1ce4e5b9UL
        h = h xor (h shr 27)
        h *= 0x94d049bb133111ebUL
        return h xor (h shr 31)
    }

    /** Fallback: FNV-1a 64 + SplitMix64 over the trimmed, lower-cased (Locale.ROOT) file name. */
    fun trackColorHash(trackKey: String): ULong {
        val bytes = trackKey.trim().lowercase(Locale.ROOT).toByteArray(Charsets.UTF_8)
        return splitMix64(feed(FNV_OFFSET, bytes))
    }

    /**
     * Content fingerprint. [readAt] fills the buffer with [len] bytes starting at [offset] and
     * returns the number of bytes read. Returns null when the size is unknown or a read is short.
     */
    fun contentHash(fileSize: Long, readAt: (offset: Long, buf: ByteArray, len: Int) -> Int): ULong? {
        if (fileSize < 0L) return null
        var h = feedSize(FNV_OFFSET, fileSize)
        val buf = ByteArray(CHUNK)
        fun readChunk(offset: Long, len: Int): Boolean {
            var done = 0
            while (done < len) {
                val tmp = if (done == 0) buf else ByteArray(len - done)
                val n = readAt(offset + done, tmp, len - done)
                if (n <= 0) return false
                if (done != 0) System.arraycopy(tmp, 0, buf, done, n)
                done += n
            }
            return true
        }
        if (fileSize <= FULL_READ_LIMIT) {
            var off = 0L
            while (off < fileSize) {
                val len = minOf(CHUNK.toLong(), fileSize - off).toInt()
                if (!readChunk(off, len)) return null
                h = feed(h, buf, len)
                off += len
            }
        } else {
            if (!readChunk(0L, CHUNK)) return null
            h = feed(h, buf, CHUNK)
            if (!readChunk(fileSize - CHUNK, CHUNK)) return null
            h = feed(h, buf, CHUNK)
        }
        return splitMix64(h)
    }

    /** Content fingerprint of a plain file, or null if it cannot be read. */
    fun contentHashOfFile(file: File): ULong? = try {
        if (!file.isFile) null
        else RandomAccessFile(file, "r").use { raf ->
            contentHash(raf.length()) { offset, buf, len ->
                raf.seek(offset)
                var done = 0
                while (done < len) {
                    val n = raf.read(buf, done, len - done)
                    if (n <= 0) break
                    done += n
                }
                done
            }
        }
    } catch (_: Throwable) {
        null
    }

    /** Label hue in [0, 360) from the low 32 bits. */
    fun labelHue(h: ULong): Float = ((h and 0xFFFFFFFFUL) % 360UL).toFloat()

    /** Shell colour for the Random setting, from the high 32 bits over the 8 fixed colours. */
    fun randomShell(h: ULong): CassetteShellColor =
        CassetteShellColor.FIXED[((h shr 32) % CassetteShellColor.FIXED.size.toULong()).toInt()]

    /** File name part of a path / URI (used for the fallback hash). */
    fun fileNameOf(pathOrUri: String?): String? =
        pathOrUri?.substringBefore('?')?.substringAfterLast('/')?.substringAfterLast('\\')?.takeIf { it.isNotBlank() }
}
