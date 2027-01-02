package com.onebyone.player.audio

import androidx.annotation.OptIn
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.extractor.DefaultExtractorsFactory
import androidx.media3.extractor.mp3.Mp3Extractor

/**
 * VLC-grade fallback configuration for files the platform decoders refuse
 * (ALAC inside .m4a, MP2/MP1, odd MP3/AAC variants, WMA, APE, WavPack, ...).
 *
 * - [EXTENSION_RENDERER_MODE] = ON: platform/hardware decoders are tried first and the
 *   FFmpeg extension renderer ([FFMPEG_AUDIO_RENDERER_CLASS]) is only used when none of
 *   them supports the format. Decoded PCM still flows through the audio sink's processor
 *   chain (speed/pitch + 10-band EQ).
 * - [createExtractorsFactory] enables constant-bitrate seeking (also "always") and MP3
 *   index seeking so MP3s with missing/broken Xing/VBRI headers or odd ID3 tags still
 *   open and seek.
 */
@OptIn(UnstableApi::class)
object TolerantPlayback {

    const val FFMPEG_AUDIO_RENDERER_CLASS = "androidx.media3.decoder.ffmpeg.FfmpegAudioRenderer"
    const val FFMPEG_LIBRARY_CLASS = "androidx.media3.decoder.ffmpeg.FfmpegLibrary"

    const val EXTENSION_RENDERER_MODE: Int = DefaultRenderersFactory.EXTENSION_RENDERER_MODE_ON

    const val MP3_EXTRACTOR_FLAGS: Int =
        Mp3Extractor.FLAG_ENABLE_CONSTANT_BITRATE_SEEKING or
            Mp3Extractor.FLAG_ENABLE_CONSTANT_BITRATE_SEEKING_ALWAYS or
            Mp3Extractor.FLAG_ENABLE_INDEX_SEEKING

    /** Extractors that sniff the real container from its magic bytes; no MIME is forced from the extension. */
    fun createExtractorsFactory(): DefaultExtractorsFactory =
        DefaultExtractorsFactory()
            .setConstantBitrateSeekingEnabled(true)
            .setConstantBitrateSeekingAlwaysEnabled(true)
            .setMp3ExtractorFlags(MP3_EXTRACTOR_FLAGS)

    fun createSafeExtractorsFactory(): androidx.media3.extractor.ExtractorsFactory =
        SafeExtractorsFactory(createExtractorsFactory())

    /** True when the FFmpeg extension is packaged and its native library loads. */
    fun isFfmpegAvailable(): Boolean = try {
        val lib = Class.forName(FFMPEG_LIBRARY_CLASS)
        lib.getMethod("isAvailable").invoke(null) as? Boolean ?: false
    } catch (_: Throwable) {
        false
    }
}
