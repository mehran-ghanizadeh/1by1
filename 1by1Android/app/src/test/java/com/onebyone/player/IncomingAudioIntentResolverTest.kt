package com.onebyone.player

import com.onebyone.player.data.IncomingAudioIntentResolver
import com.onebyone.player.data.IncomingAudioIntentResolver.Companion.indexOfTrackInFolder
import com.onebyone.player.data.IncomingAudioIntentResolver.Companion.mapExternalStorageDocumentId
import com.onebyone.player.data.IncomingAudioIntentResolver.Companion.mapFileUriPath
import com.onebyone.player.data.IncomingAudioIntentResolver.Companion.parentPathOf
import com.onebyone.player.data.IncomingAudioIntentResolver.Companion.providerPathCandidates
import com.onebyone.player.data.IncomingAudioIntentResolver.Companion.selectIncomingUriStrings
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class IncomingAudioIntentResolverTest {

    private val root = "/storage/emulated/0"

    // ---- file:// ----

    @Test
    fun resolvesFileUriPaths() {
        assertEquals("/storage/emulated/0/Music/song.mp3", mapFileUriPath("/storage/emulated/0/Music/song.mp3"))
        assertEquals("/storage/emulated/0/Music/My Song.mp3", mapFileUriPath("/storage/emulated/0/Music/My%20Song.mp3"))
        assertEquals("/sdcard/a+b.flac", mapFileUriPath("/sdcard/a+b.flac"))
        assertEquals("/storage/emulated/0/x.ogg", mapFileUriPath("file:///storage/emulated/0/x.ogg"))
        assertNull(mapFileUriPath(null))
        assertNull(mapFileUriPath(""))
    }

    // ---- externalstorage.documents ----

    @Test
    fun resolvesPrimaryExternalStorageDocumentIds() {
        assertEquals("/storage/emulated/0/Music/song.mp3", mapExternalStorageDocumentId("primary:Music/song.mp3", root))
        assertEquals("/storage/emulated/0/Music/Rock/01. Song.flac", mapExternalStorageDocumentId("primary:Music/Rock/01. Song.flac", root))
        assertEquals("/storage/emulated/0", mapExternalStorageDocumentId("primary:", root))
        assertEquals("/storage/emulated/0/Download/a.m4a", mapExternalStorageDocumentId("primary%3ADownload%2Fa.m4a", root))
    }

    @Test
    fun resolvesSdCardExternalStorageDocumentIds() {
        assertEquals("/storage/1A2B-3C4D/Music/b.flac", mapExternalStorageDocumentId("1A2B-3C4D:Music/b.flac", root))
        assertEquals("/storage/sdcard1/x.ogg", mapExternalStorageDocumentId("sdcard1:x.ogg", root))
        assertEquals("/storage/emulated/0/Documents/rec.wav", mapExternalStorageDocumentId("home:rec.wav", root))
        assertEquals("/storage/emulated/0/Download/z.mp3", mapExternalStorageDocumentId("raw:/storage/emulated/0/Download/z.mp3", root))
        assertNull(mapExternalStorageDocumentId("", root))
    }

    // ---- FileProvider paths ----

    @Test
    fun extractsExternalFilesProviderPaths() {
        val c = providerPathCandidates("/external_files/Music/song.mp3", root)
        assertEquals("/storage/emulated/0/Music/song.mp3", c.first())
    }

    @Test
    fun extractsRootProviderPaths() {
        val c = providerPathCandidates("/root/storage/emulated/0/Music/song.mp3", root)
        assertEquals("/storage/emulated/0/Music/song.mp3", c.first())

        val sd = providerPathCandidates("/root/storage/1A2B-3C4D/Album/t.flac", root)
        assertTrue(sd.contains("/storage/1A2B-3C4D/Album/t.flac"))
    }

    @Test
    fun extractsDirectStorageAndSdcardProviderPaths() {
        assertEquals(
            "/storage/emulated/0/Download/a.mp3",
            providerPathCandidates("/storage/emulated/0/Download/a.mp3", root).first(),
        )
        assertTrue(providerPathCandidates("/sdcard/Music/a.mp3", root).contains("/storage/emulated/0/Music/a.mp3"))
        assertTrue(providerPathCandidates("/mnt/sdcard/Music/a.mp3", root).contains("/storage/emulated/0/Music/a.mp3"))
        assertEquals(
            "/storage/emulated/0/Podcasts/p.opus",
            providerPathCandidates("/external/Podcasts/p.opus", root).first(),
        )
    }

    @Test
    fun keepsUnicodeAndSpacedNamesInProviderPaths() {
        val c = providerPathCandidates("/external_files/Music/آهنگ شب.mp3", root)
        assertEquals("/storage/emulated/0/Music/آهنگ شب.mp3", c.first())
        assertFalse(providerPathCandidates(null, root).isNotEmpty())
    }

    // ---- parent folder & track lookup ----

    @Test
    fun extractsParentFolder() {
        assertEquals("/storage/emulated/0/Music/Rock", parentPathOf("/storage/emulated/0/Music/Rock/song.mp3"))
        assertEquals("/storage/emulated/0", parentPathOf("/storage/emulated/0/song.mp3"))
        assertEquals("/", parentPathOf("/song.mp3"))
        assertEquals("/storage/emulated/0", parentPathOf("/storage/emulated/0/Music/"))
        assertNull(parentPathOf("song.mp3"))
    }

    @Test
    fun findsTrackInFolderByPathThenByName() {
        val paths = listOf<String?>(
            "/storage/emulated/0/Music/a.mp3",
            "/storage/emulated/0/Music/b.flac",
            "/storage/emulated/0/Music/c.ogg",
        )
        val names = listOf("a.mp3", "b.flac", "c.ogg")
        assertEquals(1, indexOfTrackInFolder(paths, names, "/storage/emulated/0/Music/b.flac", "b.flac"))
        // Path differs (e.g. symlink alias) -> fall back to name, case-insensitive.
        assertEquals(2, indexOfTrackInFolder(paths, names, "/sdcard/Music/c.ogg", "C.OGG"))
        assertEquals(-1, indexOfTrackInFolder(paths, names, "/storage/emulated/0/Music/zzz.mp3", "zzz.mp3"))
    }

    // ---- intent extraction ----

    @Test
    fun extractsActionViewUri() {
        assertEquals(
            listOf("content://media/external/audio/media/42"),
            selectIncomingUriStrings("android.intent.action.VIEW", "content://media/external/audio/media/42", emptyList(), emptyList()),
        )
        assertEquals(
            listOf("content://x/1"),
            selectIncomingUriStrings("android.intent.action.VIEW", null, emptyList(), listOf("content://x/1")),
        )
    }

    @Test
    fun extractsActionSendStream() {
        assertEquals(
            listOf("content://fm/external_files/Music/a.mp3"),
            selectIncomingUriStrings(
                "android.intent.action.SEND",
                null,
                listOf("content://fm/external_files/Music/a.mp3"),
                listOf("content://fm/external_files/Music/a.mp3"),
            ),
        )
        // EXTRA_STREAM missing -> clipData fallback
        assertEquals(
            listOf("content://clip/9"),
            selectIncomingUriStrings("android.intent.action.SEND", null, emptyList(), listOf("content://clip/9")),
        )
    }

    @Test
    fun extractsActionSendMultipleStreams() {
        assertEquals(
            listOf("content://fm/a.mp3", "content://fm/b.mp3", "content://fm/c.mp3"),
            selectIncomingUriStrings(
                "android.intent.action.SEND_MULTIPLE",
                null,
                listOf("content://fm/a.mp3", "content://fm/b.mp3"),
                listOf("content://fm/b.mp3", "content://fm/c.mp3"),
            ),
        )
    }

    @Test
    fun ignoresUnrelatedActions() {
        assertTrue(selectIncomingUriStrings("android.intent.action.MAIN", null, emptyList(), emptyList()).isEmpty())
        assertTrue(selectIncomingUriStrings(null, "content://x", emptyList(), emptyList()).isEmpty())
    }
}
