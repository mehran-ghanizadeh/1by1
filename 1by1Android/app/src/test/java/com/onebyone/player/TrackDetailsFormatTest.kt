package com.onebyone.player

import com.onebyone.player.model.Formatters
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class TrackDetailsFormatTest {

    @Test
    fun combinesBitrateAndChannels() {
        // Both present: "Bitrate (Ch)" / "320 kbps (Stereo)"
        assertEquals("320 kbps (Stereo)", Formatters.formatBitrateChannels(320, 2))
        assertEquals("Bitrate (Ch)", Formatters.bitrateChannelsLabel(2))
        assertEquals("128 kbps (Mono)", Formatters.formatBitrateChannels(128, 1))
        assertEquals("900 kbps (6 ch)", Formatters.formatBitrateChannels(900, 6))
        // Only bitrate: "Bitrate" / "320 kbps"
        assertEquals("320 kbps", Formatters.formatBitrateChannels(320, 0))
        assertEquals("Bitrate", Formatters.bitrateChannelsLabel(0))
        // Only channels: "Bitrate (Ch)" / "(Stereo)"
        assertEquals("(Stereo)", Formatters.formatBitrateChannels(0, 2))
        assertEquals("Bitrate (Ch)", Formatters.bitrateChannelsLabel(2))
        // Neither: "Bitrate" / "" (the sheet shows the dash)
        assertEquals("", Formatters.formatBitrateChannels(0, 0))
        assertEquals("Bitrate", Formatters.bitrateChannelsLabel(0))
    }

    @Test
    fun parentFolderOfFilesystemPath() {
        assertEquals(
            "/storage/emulated/0/Music/Dariush",
            Formatters.parentFolderForDisplay("/storage/emulated/0/Music/Dariush/07 Shab Khon  .mp3", "", "07 Shab Khon  .mp3"),
        )
        assertEquals(
            "/storage/emulated/0/Music/Dariush",
            Formatters.parentFolderForDisplay(null, "file:///storage/emulated/0/Music/Dariush/song.mp3", "song.mp3"),
        )
    }

    @Test
    fun parentFolderOfSafDocumentUri() {
        assertEquals(
            "/storage/emulated/0/Music/Dariush",
            Formatters.parentFolderForDisplay(
                null,
                "content://com.android.externalstorage.documents/tree/primary%3AMusic/document/primary%3AMusic%2FDariush%2Fsong.mp3",
                "song.mp3",
            ),
        )
        assertEquals(
            "/storage/1A2B-3C4D/Albums",
            Formatters.parentFolderForDisplay(
                null,
                "content://com.android.externalstorage.documents/document/1A2B-3C4D%3AAlbums%2Fa%2Bb.flac",
                "a+b.flac",
            ),
        )
        assertEquals(
            "/storage/emulated/0",
            Formatters.parentFolderForDisplay(
                null,
                "content://com.android.externalstorage.documents/document/primary%3Asong.mp3",
                "song.mp3",
            ),
        )
    }

    @Test
    fun unknownFolderIsOmitted() {
        assertNull(Formatters.parentFolderForDisplay(null, "content://media/external/audio/media/1234", "song.mp3"))
    }
}
