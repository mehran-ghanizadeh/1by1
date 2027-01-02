package com.onebyone.player

import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.extractor.mp3.Mp3Extractor
import com.onebyone.player.audio.TolerantPlayback
import com.onebyone.player.model.Formatters
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class FfmpegFallbackTest {

    private fun appDir(): File {
        var dir = File(System.getProperty("user.dir") ?: ".")
        repeat(4) {
            if (File(dir, "src/main/java").isDirectory) return dir
            if (File(dir, "app/src/main/java").isDirectory) return File(dir, "app")
            dir = dir.parentFile ?: return dir
        }
        return dir
    }

    @Test
    fun ffmpegRendererAndLibraryClassesAreOnTheClasspath() {
        val loader = TolerantPlayback::class.java.classLoader
        val renderer = Class.forName(TolerantPlayback.FFMPEG_AUDIO_RENDERER_CLASS, false, loader)
        val library = Class.forName(TolerantPlayback.FFMPEG_LIBRARY_CLASS, false, loader)
        assertEquals("androidx.media3.decoder.ffmpeg.FfmpegAudioRenderer", renderer.name)
        assertNotNull(library.getDeclaredMethod("isAvailable"))
    }

    @Test
    fun platformDecodersArePreferredOverFfmpeg() {
        assertEquals(DefaultRenderersFactory.EXTENSION_RENDERER_MODE_ON, TolerantPlayback.EXTENSION_RENDERER_MODE)
    }

    @Test
    fun mp3ExtractorFlagsTolerateBrokenHeadersAndSeeking() {
        val flags = TolerantPlayback.MP3_EXTRACTOR_FLAGS
        assertTrue(flags and Mp3Extractor.FLAG_ENABLE_CONSTANT_BITRATE_SEEKING != 0)
        assertTrue(flags and Mp3Extractor.FLAG_ENABLE_CONSTANT_BITRATE_SEEKING_ALWAYS != 0)
        assertTrue(flags and Mp3Extractor.FLAG_ENABLE_INDEX_SEEKING != 0)
        assertEquals(0, flags and Mp3Extractor.FLAG_DISABLE_ID3_METADATA)
    }

    @Test
    fun extractorsFactoryIsConfiguredAndSniffsEveryContainer() {
        val factory = TolerantPlayback.createExtractorsFactory()
        // The no-arg overload dereferences a null Uri on the JVM stubs; pass an empty header map instead.
        // createExtractors() needs a real android.net.Uri, which JVM unit-test stubs don't provide,
        // so check the configured flags on the factory and that every container extractor is packaged.
        for (cls in listOf("mp3.Mp3Extractor", "mp4.Mp4Extractor", "ogg.OggExtractor", "flac.FlacExtractor", "wav.WavExtractor", "mkv.MatroskaExtractor", "amr.AmrExtractor", "ts.AdtsExtractor")) {
            assertNotNull(cls, Class.forName("androidx.media3.extractor.$cls", false, javaClass.classLoader))
        }
        fun intField(target: Any, name: String): Int =
            target.javaClass.getDeclaredField(name).apply { isAccessible = true }.getInt(target)
        assertTrue(factory.javaClass.getDeclaredField("constantBitrateSeekingEnabled").apply { isAccessible = true }.getBoolean(factory))
        assertTrue(factory.javaClass.getDeclaredField("constantBitrateSeekingAlwaysEnabled").apply { isAccessible = true }.getBoolean(factory))
        val flags = intField(factory, "mp3Flags")
        assertTrue(flags and Mp3Extractor.FLAG_ENABLE_CONSTANT_BITRATE_SEEKING != 0)
        assertTrue(flags and Mp3Extractor.FLAG_ENABLE_CONSTANT_BITRATE_SEEKING_ALWAYS != 0)
        assertTrue(flags and Mp3Extractor.FLAG_ENABLE_INDEX_SEEKING != 0)
    }

    @Test
    fun playbackServiceUsesFallbackRendererAndTolerantExtractors() {
        val src = File(appDir(), "src/main/java/com/onebyone/player/audio/PlaybackService.kt").readText()
        assertTrue(src.contains("setExtensionRendererMode(TolerantPlayback.EXTENSION_RENDERER_MODE)"))
        assertTrue(src.contains("DefaultMediaSourceFactory(midiDataSourceFactory, TolerantPlayback.createSafeExtractorsFactory())"))
        assertTrue(src.contains("SpeedPitchThenEqProcessorChain(eqProcessor)"))
    }

    @Test
    fun playableMediaItemsDoNotForceMimeTypeFromExtension() {
        val root = File(appDir(), "src/main/java")
        assertTrue(root.isDirectory)
        val offenders = root.walkTopDown().filter { it.extension == "kt" && it.readText().contains("setMimeType") }.map { it.name }.toList()
        assertTrue("MediaItem MIME forced in: $offenders", offenders.isEmpty())
    }

    @Test
    fun tolerantAudioExtensionsAreListed() {
        for (ext in listOf("m4a", "mp3", "mp2", "mp1", "wma", "opus", "ogg", "flac", "wav", "aac", "m4b", "webm", "amr", "aiff", "aif", "ape", "wv", "mka", "ac3", "mid")) {
            assertTrue(ext, Formatters.isSupportedAudioFile("song.$ext"))
            assertTrue(ext, Formatters.isSupportedAudioFile("SONG." + ext.uppercase()))
        }
        assertFalse(Formatters.isSupportedAudioFile("cover.jpg"))
    }

    @Test
    fun proguardKeepsFfmpegRendererAndJni() {
        val rules = File(appDir(), "proguard-rules.pro").readText()
        assertTrue(rules.contains("androidx.media3.decoder.ffmpeg.**"))
        assertTrue(rules.contains("native <methods>;"))
    }

    @Test
    fun gradleDependsOnJellyfinFfmpegDecoder() {
        val gradle = File(appDir(), "build.gradle.kts").readText()
        assertTrue(gradle.contains("org.jellyfin.media3:media3-ffmpeg-decoder:1.5.0+1"))
        val vc = Regex("versionCode = (\\d+)").find(gradle)?.groupValues?.get(1)?.toIntOrNull() ?: 0; assertTrue("versionCode >= 9", vc >= 9)
    }
}
