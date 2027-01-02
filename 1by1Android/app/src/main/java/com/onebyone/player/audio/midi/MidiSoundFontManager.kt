package com.onebyone.player.audio.midi

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import java.io.BufferedOutputStream
import java.io.File
import java.io.FileOutputStream
import java.security.MessageDigest

/**
 * Loads and caches the user-selected SoundFont 2 (.sf2) and caches rendered MIDI -> WAV files
 * in the app's cacheDir so ExoPlayer gets instant seek, Speed/Pitch, 10-band EQ, and Android Auto support.
 */
class MidiSoundFontManager(private val context: Context) {

    @Volatile
    private var activeSoundFontUri: String = ""

    @Volatile
    private var cachedSoundFont: SoundFont2? = null

    private val lock = Any()

    fun setSoundFontUri(uriString: String) {
        synchronized(lock) {
            if (activeSoundFontUri == uriString) return
            activeSoundFontUri = uriString
            cachedSoundFont = null
        }
    }

    fun getActiveSoundFontUri(): String = activeSoundFontUri

    fun getOrLoadSoundFont(): SoundFont2? {
        val uriStr = activeSoundFontUri
        if (uriStr.isBlank()) return null
        cachedSoundFont?.let { return it }
        synchronized(lock) {
            if (activeSoundFontUri != uriStr) return cachedSoundFont
            cachedSoundFont?.let { return it }
            val loaded = loadSoundFontInternal(uriStr)
            cachedSoundFont = loaded
            return loaded
        }
    }

    /** Validates that [uri] points to a readable RIFF sfbk (.sf2) file and returns its display name or null. */
    fun validateSoundFontUri(uri: Uri): String? {
        return try {
            val header = ByteArray(12)
            val read = context.contentResolver.openInputStream(uri)?.use { it.read(header) } ?: 0
            if (read < 12 || !SoundFont2.isValidSf2Header(header)) return null
            resolveDisplayName(uri) ?: "Custom SoundFont.sf2"
        } catch (_: Throwable) {
            null
        }
    }

    /**
     * Renders the MIDI file at [midiUri] to a cached WAV file in cacheDir/midi_cache.
     * Reuses an existing cached WAV if the MIDI URI + SoundFont URI match.
     */
    fun getOrRenderWav(midiUri: Uri): File {
        val cacheDir = File(context.cacheDir, "midi_cache").apply { mkdirs() }
        val sfUri = activeSoundFontUri
        val key = sha256("${midiUri}|${sfUri}")
        val wavFile = File(cacheDir, "$key.wav")
        if (wavFile.exists() && wavFile.length() > 44L) {
            wavFile.setLastModified(System.currentTimeMillis())
            return wavFile
        }

        val midiBytes = readUriBytes(midiUri, midi = true)
            ?: throw IllegalStateException("Unable to read MIDI data from $midiUri")
        val song = MidiFileParser.parse(midiBytes)
        val soundFont = getOrLoadSoundFont()

        val tempFile = File(cacheDir, "$key.tmp")
        try {
            BufferedOutputStream(FileOutputStream(tempFile), 32 * 1024).use { out ->
                MidiSynthesizer.renderToWavStream(song, soundFont, out)
            }
            if (wavFile.exists()) wavFile.delete()
            if (!tempFile.renameTo(wavFile)) {
                tempFile.copyTo(wavFile, overwrite = true)
                tempFile.delete()
            }
        } catch (t: Throwable) {
            tempFile.delete()
            throw t
        }

        pruneCache(cacheDir, maxFiles = 6)
        return wavFile
    }

    fun clearWavCache() {
        val cacheDir = File(context.cacheDir, "midi_cache")
        cacheDir.listFiles()?.forEach { it.delete() }
    }

    private fun loadSoundFontInternal(uriStr: String): SoundFont2? {
        return try {
            val uri = Uri.parse(uriStr)
            val bytes = readUriBytes(uri) ?: return null
            if (!SoundFont2.isValidSf2Header(bytes)) return null
            SoundFont2.parse(bytes)
        } catch (_: Throwable) {
            null
        }
    }

    private fun readUriBytes(uri: Uri, midi: Boolean = false): ByteArray? {
        return if (uri.scheme == "file" || uri.scheme.isNullOrEmpty()) {
            val path = uri.path ?: return null
            val f = File(path)
            if (f.exists() && f.isFile) {
                if (midi) com.onebyone.player.model.SafeAudio.readMidiFile(f) else f.readBytes()
            } else null
        } else {
            context.contentResolver.openInputStream(uri)?.use {
                if (midi) com.onebyone.player.model.SafeAudio.readBounded(it, com.onebyone.player.model.SafeAudio.MAX_MIDI_BYTES)
                else it.readBytes()
            }
        }
    }

    private fun resolveDisplayName(uri: Uri): String? {
        if (uri.scheme == "file") return uri.lastPathSegment
        try {
            context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
                ?.use { c ->
                    if (c.moveToFirst()) {
                        val idx = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                        if (idx >= 0) return c.getString(idx)
                    }
                }
        } catch (_: Throwable) {
        }
        return uri.lastPathSegment
    }

    private fun pruneCache(cacheDir: File, maxFiles: Int) {
        val files = cacheDir.listFiles { f -> f.isFile && f.name.endsWith(".wav") } ?: return
        if (files.size <= maxFiles) return
        files.sortByDescending { it.lastModified() }
        for (i in maxFiles until files.size) {
            files[i].delete()
        }
    }

    private fun sha256(text: String): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(text.toByteArray())
        return digest.take(16).joinToString("") { "%02x".format(it) }
    }
}
