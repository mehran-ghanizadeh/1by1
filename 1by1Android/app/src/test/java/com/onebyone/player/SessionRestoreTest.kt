package com.onebyone.player

import com.onebyone.player.data.PlaybackSessionCodec
import com.onebyone.player.data.SavedPlaybackSession
import com.onebyone.player.data.ViewModeRestore
import com.onebyone.player.model.PlayerSettings
import com.onebyone.player.model.TrackItem
import com.onebyone.player.ui.cassette.CassetteOrientation
import android.content.pm.ActivityInfo
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SessionRestoreTest {

    private fun track(i: Int, name: String = "track$i.mp3") = TrackItem(
        id = "id-$i",
        uri = "file:///storage/emulated/0/Music/$name",
        displayName = name,
        extension = "mp3",
        durationMs = 60_000L * (i + 1),
        bitrateKbps = 320,
        sizeBytes = 1234L + i,
        filePath = "/storage/emulated/0/Music/$name",
        artist = "Artist $i",
        album = "Album",
    )

    @Test
    fun viewModeDefaultsToNormalList() {
        val s = PlayerSettings()
        assertFalse(s.cassetteExpanded)
        assertFalse(s.cassetteOrientationLocked)
    }

    @Test
    fun expandedModeIsRestored() {
        val mode = ViewModeRestore.sanitize(expanded = true, locked = false)
        assertTrue(mode.cassetteExpanded)
        assertFalse(mode.orientationLocked)
        assertEquals(
            ActivityInfo.SCREEN_ORIENTATION_SENSOR,
            CassetteOrientation.requestedOrientation(mode.cassetteExpanded, mode.orientationLocked),
        )
    }

    @Test
    fun expandedModeKeepsOrientationLock() {
        val mode = ViewModeRestore.sanitize(expanded = true, locked = true)
        assertTrue(mode.cassetteExpanded)
        assertTrue(mode.orientationLocked)
        assertEquals(
            ActivityInfo.SCREEN_ORIENTATION_LOCKED,
            CassetteOrientation.requestedOrientation(mode.cassetteExpanded, mode.orientationLocked),
        )
    }

    @Test
    fun normalListNeverRestoresOrientationLock() {
        val mode = ViewModeRestore.sanitize(expanded = false, locked = true)
        assertFalse(mode.cassetteExpanded)
        assertFalse(mode.orientationLocked)
        assertEquals(
            ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED,
            CassetteOrientation.requestedOrientation(mode.cassetteExpanded, mode.orientationLocked),
        )
    }

    @Test
    fun playbackSessionRoundTripsQueueTrackAndPosition() {
        val queue = listOf(track(0), track(1), track(2))
        val session = SavedPlaybackSession(queue, index = 1, positionMs = 42_500L)
        val decoded = PlaybackSessionCodec.decode(PlaybackSessionCodec.encode(session))
        assertEquals(session, decoded)
        assertEquals("id-1", decoded!!.currentTrack!!.id)
        assertEquals(42_500L, decoded.positionMs)
    }

    @Test
    fun playbackSessionRoundTripsPersianNamesAndSeparators() {
        val weird = track(0, "آهنگ: من\n1:تست.mp3").copy(
            filePath = null,
            artist = "خواننده: الف",
            album = "",
        )
        val session = SavedPlaybackSession(listOf(weird, track(1, "فارسی ۲.flac")), index = 0, positionMs = 7L)
        val decoded = PlaybackSessionCodec.decode(PlaybackSessionCodec.encode(session))
        assertEquals(session, decoded)
        assertNull(decoded!!.queue[0].filePath)
    }

    @Test
    fun corruptOrMissingSessionIsIgnored() {
        assertNull(PlaybackSessionCodec.decode(null))
        assertNull(PlaybackSessionCodec.decode(""))
        assertNull(PlaybackSessionCodec.decode("garbage"))
        assertNull(PlaybackSessionCodec.decode("1BY1SESSION1\n0\n0\n1\n99:short"))
        // Index outside the queue -> nothing to restore.
        val encoded = PlaybackSessionCodec.encode(SavedPlaybackSession(listOf(track(0)), index = 0, positionMs = 0L))
        assertNull(PlaybackSessionCodec.decode(encoded.replaceFirst("1BY1SESSION1\n0\n", "1BY1SESSION1\n5\n")))
    }

    @Test
    fun negativePositionIsClampedOnSave() {
        val decoded = PlaybackSessionCodec.decode(
            PlaybackSessionCodec.encode(SavedPlaybackSession(listOf(track(0)), 0, -10L))
        )
        assertEquals(0L, decoded!!.positionMs)
    }

    @Test
    fun restoresOnlyWhenPlayerIsIdleAndNothingElseWasRequested() {
        val saved = SavedPlaybackSession(listOf(track(0)), 0, 1000L)
        assertTrue(PlaybackSessionCodec.shouldRestore(playerItemCount = 0, playbackRequestedByUi = false, saved = saved))
        // Service still has the queue (playing or paused in background): keep it as is.
        assertFalse(PlaybackSessionCodec.shouldRestore(playerItemCount = 3, playbackRequestedByUi = false, saved = saved))
        // "Open with" / tap already started playback.
        assertFalse(PlaybackSessionCodec.shouldRestore(playerItemCount = 0, playbackRequestedByUi = true, saved = saved))
        assertFalse(PlaybackSessionCodec.shouldRestore(playerItemCount = 0, playbackRequestedByUi = false, saved = null))
    }

    @Test
    fun restoredPositionStaysInsideTrack() {
        assertEquals(30_000L, PlaybackSessionCodec.restorePosition(30_000L, 60_000L))
        assertEquals(0L, PlaybackSessionCodec.restorePosition(60_000L, 60_000L))
        assertEquals(0L, PlaybackSessionCodec.restorePosition(-5L, 60_000L))
        // Unknown duration: keep the saved position.
        assertEquals(90_000L, PlaybackSessionCodec.restorePosition(90_000L, 0L))
    }
}
