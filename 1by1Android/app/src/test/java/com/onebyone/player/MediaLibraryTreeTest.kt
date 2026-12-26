package com.onebyone.player

import com.onebyone.player.audio.MediaLibraryTree
import com.onebyone.player.model.FolderItem
import com.onebyone.player.model.TrackItem
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class MediaLibraryTreeTest {

    @Test
    fun buildsRootAndChildrenProperly() {
        val root = MediaLibraryTree.buildRootItem()
        assertEquals(MediaLibraryTree.ROOT_ID, root.mediaId)
        assertEquals(true, root.mediaMetadata.isBrowsable)
        assertEquals(false, root.mediaMetadata.isPlayable)

        val withCurrent = MediaLibraryTree.buildRootChildren(hasCurrentFolder = true, currentFolderLabel = "Rock")
        assertEquals(2, withCurrent.size)
        assertEquals(MediaLibraryTree.CURRENT_FOLDER_ID, withCurrent[0].mediaId)
        assertEquals("Rock", withCurrent[0].mediaMetadata.title.toString())
        assertEquals(MediaLibraryTree.MUSIC_ROOT_ID, withCurrent[1].mediaId)

        val withoutCurrent = MediaLibraryTree.buildRootChildren(hasCurrentFolder = false, currentFolderLabel = "")
        assertEquals(1, withoutCurrent.size)
        assertEquals(MediaLibraryTree.MUSIC_ROOT_ID, withoutCurrent[0].mediaId)
    }

    @Test
    fun encodesAndDecodesFolderAndSafIds() {
        val fsFolder = FolderItem("1", "Jazz", "/storage/emulated/0/Music/Jazz", isSaf = false)
        val fsId = MediaLibraryTree.folderMediaId(fsFolder)
        assertEquals("folder:/storage/emulated/0/Music/Jazz", fsId)
        assertEquals(Pair("/storage/emulated/0/Music/Jazz", false), MediaLibraryTree.parseFolderPath(fsId))

        val safFolder = FolderItem("2", "SD", "content://com.android.externalstorage/tree/1234", isSaf = true)
        val safId = MediaLibraryTree.folderMediaId(safFolder)
        assertEquals("saf:content://com.android.externalstorage/tree/1234", safId)
        assertEquals(Pair("content://com.android.externalstorage/tree/1234", true), MediaLibraryTree.parseFolderPath(safId))

        assertNull(MediaLibraryTree.parseFolderPath("unknown:abc"))
    }

    @Test
    fun mapsPlayableTrackItemWithTagsAndArtwork() {
        val track = TrackItem(
            id = "/music/song.mp3",
            uri = "file:///music/song.mp3",
            displayName = "song.mp3",
            extension = "mp3",
            artist = "Homayoun Shajarian",
            album = "Iran-e Man",
        )
        val fakeArt = byteArrayOf(0xFF.toByte(), 0xD8.toByte(), 0xFF.toByte())
        val item = MediaLibraryTree.buildPlayableTrackItem(track, fakeArt)

        assertEquals("track:file:///music/song.mp3", item.mediaId)
        assertEquals("file:///music/song.mp3", MediaLibraryTree.parseTrackUri(item.mediaId))
        assertEquals("song.mp3", item.mediaMetadata.title.toString())
        assertEquals("Homayoun Shajarian", item.mediaMetadata.artist.toString())
        assertEquals("Iran-e Man", item.mediaMetadata.albumTitle.toString())
        assertTrue(item.mediaMetadata.isPlayable == true)
        assertFalse(item.mediaMetadata.isBrowsable == true)
        assertEquals(3, item.mediaMetadata.artworkData?.size)
    }
}
