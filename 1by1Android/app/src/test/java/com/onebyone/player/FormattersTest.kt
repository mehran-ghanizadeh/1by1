package com.onebyone.player

import com.onebyone.player.model.Formatters
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class FormattersTest {

    @Test
    fun formatsDurationsCorrectly() {
        assertEquals("00:00", Formatters.formatDuration(0L))
        assertEquals("00:09", Formatters.formatDuration(9_000L))
        assertEquals("03:19", Formatters.formatDuration(199_000L))
        assertEquals("1:01:01", Formatters.formatDuration(3_661_000L))
        assertEquals("3:50:35", Formatters.formatDuration(13_835_000L))
    }

    @Test
    fun formatsTrackTechnicalInfo() {
        assertEquals(
            "MP3 · 323 kbps · 03:19",
            Formatters.formatTrackTechInfo("mp3", 323, 199_000L),
        )
        assertEquals(
            "FLAC · 04:12",
            Formatters.formatTrackTechInfo("flac", 0, 252_000L),
        )
    }

    @Test
    fun buildsFileSystemBreadcrumbsWithInternalRoot() {
        val crumbs = Formatters.buildFileSystemBreadcrumbs("/storage/emulated/0/Music/Persian")
        assertEquals(listOf("Internal", "Music", "Persian"), crumbs.map { it.label })
        assertEquals("/storage/emulated/0", crumbs[0].pathOrUri)
        assertEquals("/storage/emulated/0/Music", crumbs[1].pathOrUri)
        assertEquals("/storage/emulated/0/Music/Persian", crumbs[2].pathOrUri)
    }

    @Test
    fun detectsSupportedAudioExtensions() {
        assertTrue(Formatters.isSupportedAudioFile("track.mp3"))
        assertTrue(Formatters.isSupportedAudioFile("Track.FLAC"))
        assertTrue(Formatters.isSupportedAudioFile("song.opus"))
        assertTrue(Formatters.isSupportedAudioFile("voice.m4a"))
        assertTrue(Formatters.isSupportedAudioFile("classic.mid"))
        assertFalse(Formatters.isSupportedAudioFile("cover.jpg"))
        assertFalse(Formatters.isSupportedAudioFile("readme.txt"))
        assertFalse(Formatters.isSupportedAudioFile("noextension"))
    }
}
