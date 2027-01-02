package com.onebyone.player.audio.midi

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import androidx.annotation.OptIn
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.FileDataSource
import androidx.media3.datasource.TransferListener
import com.onebyone.player.model.Formatters

/**
 * Media3 [DataSource] that transparently intercepts MIDI files (.mid/.midi/.rmi/.kar),
 * synthesizes them to a cached WAV via [MidiSoundFontManager], and serves the WAV via
 * [FileDataSource] so ExoPlayer gets full Seek, Speed/Pitch, 10-band EQ, and Android Auto support.
 * All non-MIDI URIs pass directly through [DefaultDataSource].
 */
@OptIn(UnstableApi::class)
class MidiAwareDataSourceFactory(
    private val context: Context,
    private val soundFontManager: MidiSoundFontManager,
) : DataSource.Factory {
    private val defaultFactory = DefaultDataSource.Factory(context)

    override fun createDataSource(): DataSource {
        return MidiAwareDataSource(
            context = context,
            soundFontManager = soundFontManager,
            delegate = defaultFactory.createDataSource(),
        )
    }
}

@OptIn(UnstableApi::class)
private class MidiAwareDataSource(
    private val context: Context,
    private val soundFontManager: MidiSoundFontManager,
    private val delegate: DataSource,
) : DataSource {

    private val fileDataSource = FileDataSource()
    private var active: DataSource = delegate

    override fun addTransferListener(transferListener: TransferListener) {
        delegate.addTransferListener(transferListener)
        fileDataSource.addTransferListener(transferListener)
    }

    override fun open(dataSpec: DataSpec): Long {
        val uri = dataSpec.uri
        if (isMidiUri(uri)) {
            val wavFile = try {
                soundFontManager.getOrRenderWav(uri)
            } catch (e: java.io.IOException) {
                throw e
            } catch (e: kotlin.coroutines.cancellation.CancellationException) {
                throw e
            } catch (e: Throwable) {
                throw java.io.IOException("Unable to read MIDI file", e)
            }
            val wavUri = Uri.fromFile(wavFile)
            val wavSpec = dataSpec.buildUpon().setUri(wavUri).build()
            active = fileDataSource
            return fileDataSource.open(wavSpec)
        }
        active = delegate
        return delegate.open(dataSpec)
    }

    override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
        return active.read(buffer, offset, length)
    }

    override fun getUri(): Uri? = active.uri

    override fun close() {
        active.close()
    }

    private fun isMidiUri(uri: Uri): Boolean {
        val path = uri.path ?: ""
        if (MidiFileParser.isMidiExtension(Formatters.fileExtension(path))) return true
        val last = uri.lastPathSegment ?: ""
        if (MidiFileParser.isMidiExtension(Formatters.fileExtension(last))) return true
        if (uri.scheme == "content") {
            try {
                val mime = context.contentResolver.getType(uri)?.lowercase() ?: ""
                if (mime.contains("midi")) return true
                context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
                    ?.use { c ->
                        if (c.moveToFirst()) {
                            val idx = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                            if (idx >= 0) {
                                val name = c.getString(idx) ?: ""
                                if (MidiFileParser.isMidiExtension(Formatters.fileExtension(name))) {
                                    return true
                                }
                            }
                        }
                    }
            } catch (_: Throwable) {
            }
        }
        return false
    }
}
