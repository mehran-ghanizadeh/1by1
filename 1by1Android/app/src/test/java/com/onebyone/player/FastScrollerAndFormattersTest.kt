package com.onebyone.player

import com.onebyone.player.model.FolderItem
import com.onebyone.player.model.Formatters
import com.onebyone.player.model.TrackItem
import com.onebyone.player.ui.components.FastScrollerHelpers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class FastScrollerAndFormattersTest {

    @Test
    fun computesLeadingLabelsForEnglishPersianAndDigits() {
        assertEquals("A", FastScrollerHelpers.leadingLabel("alpha.mp3"))
        assertEquals("Z", FastScrollerHelpers.leadingLabel("Zebra.flac"))
        assertEquals("م", FastScrollerHelpers.leadingLabel("موزیک شب.mp3"))
        assertEquals("آ", FastScrollerHelpers.leadingLabel("آهنگ جدید.mp3"))
        assertEquals("#", FastScrollerHelpers.leadingLabel("01 Intro.mp3"))
        assertEquals("#", FastScrollerHelpers.leadingLabel("   "))
        assertEquals("#", FastScrollerHelpers.leadingLabel("---"))
    }

    @Test
    fun buildsFastScrollerBubbleTextForFoldersAndTracks() {
        val folders = listOf(FolderItem("f1", "Albums", "/Music/Albums"))
        val tracks = listOf(
            TrackItem("t1", "file:///a.mp3", "Bohemian.mp3", "mp3"),
            TrackItem("t2", "file:///b.mp3", "سنتور.mp3", "mp3"),
        )
        assertEquals("A", FastScrollerHelpers.bubbleText(0, folders, tracks))
        assertEquals("B · 1", FastScrollerHelpers.bubbleText(1, folders, tracks))
        assertEquals("س · 2", FastScrollerHelpers.bubbleText(2, folders, tracks))
    }

    @Test
    fun validatesFileNamesForRename() {
        assertNull(Formatters.validateFileName("New Song.mp3"))
        assertNull(Formatters.validateFileName("آهنگ زیبا.flac"))
        assertNotNull(Formatters.validateFileName(""))
        assertNotNull(Formatters.validateFileName("   "))
        assertNotNull(Formatters.validateFileName("."))
        assertNotNull(Formatters.validateFileName(".."))
        assertNotNull(Formatters.validateFileName("bad/name.mp3"))
        assertNotNull(Formatters.validateFileName("bad:name.mp3"))
        assertNotNull(Formatters.validateFileName("bad*name.mp3"))
    }

    @Test
    fun formatsFileSizeAndArtistAlbum() {
        assertEquals("512 B", Formatters.formatFileSize(512L))
        assertEquals("2.5 KB", Formatters.formatFileSize(2560L))
        assertEquals("3.50 MB", Formatters.formatFileSize((3.5 * 1024 * 1024).toLong()))
        assertEquals("Artist · Album", Formatters.formatArtistAlbum("Artist", "Album"))
        assertEquals("Artist", Formatters.formatArtistAlbum("Artist", ""))
        assertEquals("Album", Formatters.formatArtistAlbum("", "Album"))
        assertEquals("", Formatters.formatArtistAlbum("", ""))
    }
}
