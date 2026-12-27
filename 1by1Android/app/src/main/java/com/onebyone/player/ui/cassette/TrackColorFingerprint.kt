package com.onebyone.player.ui.cassette

import android.content.Context
import android.net.Uri
import com.onebyone.player.model.TrackItem
import java.io.File
import java.io.FileInputStream
import java.nio.ByteBuffer
import java.util.concurrent.ConcurrentHashMap

/**
 * Resolves the deterministic colour hash of a track: content fingerprint when the file / content URI
 * can be read, otherwise the file-name hash. Results are cached per path/URI so the UI never repeats
 * file I/O for the same track.
 */
object TrackColorFingerprint {
    private val cache = ConcurrentHashMap<String, ULong>()

    fun fallbackName(track: TrackItem): String =
        track.filePath?.substringAfterLast('/')?.substringAfterLast('\\')?.takeIf { it.isNotBlank() }
            ?: track.displayName

    fun hashForTrack(context: Context, track: TrackItem): ULong {
        val key = track.filePath ?: track.uri.ifBlank { track.id }
        cache[key]?.let { return it }
        val content = readContent(context, track.filePath, track.uri.ifBlank { track.id })
        if (content != null) {
            cache[key] = content
            return content
        }
        return TrackColorHash.trackColorHash(fallbackName(track))
    }

    /** When only an id / path / URI string is known (no TrackItem). */
    fun hashForKey(context: Context, key: String): ULong {
        cache[key]?.let { return it }
        val content = readContent(context, null, key)
        if (content != null) {
            cache[key] = content
            return content
        }
        val name = TrackColorHash.fileNameOf(key.removePrefix("track:")) ?: key
        return TrackColorHash.trackColorHash(name)
    }

    private fun readContent(context: Context, filePath: String?, uriStr: String?): ULong? {
        val candidates = ArrayList<String>(3)
        if (!filePath.isNullOrBlank()) candidates.add(filePath)
        if (!uriStr.isNullOrBlank()) candidates.add(uriStr.removePrefix("track:"))
        for (c in candidates) {
            val h = when {
                c.startsWith("content://") -> hashContentUri(context, c)
                c.startsWith("file://") -> Uri.parse(c).path?.let { TrackColorHash.contentHashOfFile(File(it)) }
                c.startsWith("/") -> TrackColorHash.contentHashOfFile(File(c))
                else -> null
            }
            if (h != null) return h
        }
        return null
    }

    private fun hashContentUri(context: Context, uriStr: String): ULong? = try {
        context.contentResolver.openAssetFileDescriptor(Uri.parse(uriStr), "r")?.use { afd ->
            var size = afd.length
            if (size < 0L) size = afd.parcelFileDescriptor.statSize
            if (size < 0L) return null
            val start = afd.startOffset.coerceAtLeast(0L)
            FileInputStream(afd.fileDescriptor).use { input ->
                val ch = input.channel
                TrackColorHash.contentHash(size) { offset, buf, len ->
                    ch.position(start + offset)
                    val bb = ByteBuffer.wrap(buf, 0, len)
                    var total = 0
                    while (bb.hasRemaining()) {
                        val n = ch.read(bb)
                        if (n <= 0) break
                        total += n
                    }
                    total
                }
            }
        }
    } catch (_: Throwable) {
        null
    }
}
