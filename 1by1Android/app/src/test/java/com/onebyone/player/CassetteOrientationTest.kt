package com.onebyone.player

import android.content.pm.ActivityInfo
import com.onebyone.player.ui.cassette.CassetteOrientation
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CassetteOrientationTest {
    @Test
    fun normalViewUsesManifestDefault() {
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED, CassetteOrientation.requestedOrientation(expanded = false, locked = false))
        // Even if a stale lock flag were set, the normal view is never locked.
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED, CassetteOrientation.requestedOrientation(expanded = false, locked = true))
    }

    @Test
    fun expandedUnlockedFollowsSensor() {
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_SENSOR, CassetteOrientation.requestedOrientation(expanded = true, locked = false))
    }

    @Test
    fun expandedLockedKeepsCurrentOrientation() {
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_LOCKED, CassetteOrientation.requestedOrientation(expanded = true, locked = true))
    }

    @Test
    fun lockToggles() {
        assertTrue(CassetteOrientation.toggleLock(false))
        assertFalse(CassetteOrientation.toggleLock(true))
    }

    @Test
    fun leavingExpandedClearsLock() {
        assertFalse(CassetteOrientation.lockAfterExpandedChange(expanded = false, locked = true))
        assertFalse(CassetteOrientation.lockAfterExpandedChange(expanded = false, locked = false))
        assertTrue(CassetteOrientation.lockAfterExpandedChange(expanded = true, locked = true))
        assertFalse(CassetteOrientation.lockAfterExpandedChange(expanded = true, locked = false))
    }

    @Test
    fun fullCycleEnterLockUnlockExit() {
        var expanded = false
        var locked = false
        fun req() = CassetteOrientation.requestedOrientation(expanded, locked)

        assertEquals(CassetteOrientation.NORMAL, req())
        expanded = true
        locked = CassetteOrientation.lockAfterExpandedChange(expanded, locked)
        assertEquals(CassetteOrientation.FOLLOW_SENSOR, req())
        locked = CassetteOrientation.toggleLock(locked)
        assertEquals(CassetteOrientation.LOCKED, req())
        locked = CassetteOrientation.toggleLock(locked)
        assertEquals(CassetteOrientation.FOLLOW_SENSOR, req())
        locked = CassetteOrientation.toggleLock(locked)
        expanded = false
        locked = CassetteOrientation.lockAfterExpandedChange(expanded, locked)
        assertFalse(locked)
        assertEquals(CassetteOrientation.NORMAL, req())
        // Re-entering starts unlocked again.
        expanded = true
        assertEquals(CassetteOrientation.FOLLOW_SENSOR, req())
    }
}
