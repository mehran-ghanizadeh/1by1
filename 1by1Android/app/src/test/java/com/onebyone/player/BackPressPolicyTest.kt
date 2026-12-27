package com.onebyone.player

import com.onebyone.player.ui.BackPressPolicy
import com.onebyone.player.ui.BackPressPolicy.Action
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class BackPressPolicyTest {

    @Test
    fun doubleBackWindowIs450Ms() {
        assertEquals(450L, BackPressPolicy.DOUBLE_BACK_WINDOW_MS)
    }

    @Test
    fun firstBackIsNeverDouble() {
        assertFalse(BackPressPolicy.isQuickDoubleBack(previousBackMs = 0L, nowMs = 10_000L))
    }

    @Test
    fun secondBackWithin450MsIsDouble() {
        assertTrue(BackPressPolicy.isQuickDoubleBack(previousBackMs = 10_000L, nowMs = 10_000L))
        assertTrue(BackPressPolicy.isQuickDoubleBack(previousBackMs = 10_000L, nowMs = 10_200L))
        assertTrue(BackPressPolicy.isQuickDoubleBack(previousBackMs = 10_000L, nowMs = 10_450L))
    }

    @Test
    fun secondBackAfter450MsIsSingle() {
        assertFalse(BackPressPolicy.isQuickDoubleBack(previousBackMs = 10_000L, nowMs = 10_451L))
        assertFalse(BackPressPolicy.isQuickDoubleBack(previousBackMs = 10_000L, nowMs = 12_000L))
    }

    @Test
    fun clockGoingBackwardsIsNotDouble() {
        assertFalse(BackPressPolicy.isQuickDoubleBack(previousBackMs = 10_000L, nowMs = 9_000L))
    }

    @Test
    fun quickDoubleBackExitsFromAnywhere() {
        val prev = 5_000L
        val now = 5_300L
        assertEquals(Action.ExitActivity, BackPressPolicy.decide(prev, now, overlayOpen = true, cassetteExpanded = true, canNavigateUp = true))
        assertEquals(Action.ExitActivity, BackPressPolicy.decide(prev, now, overlayOpen = false, cassetteExpanded = true, canNavigateUp = false))
        assertEquals(Action.ExitActivity, BackPressPolicy.decide(prev, now, overlayOpen = false, cassetteExpanded = false, canNavigateUp = true))
        assertEquals(Action.ExitActivity, BackPressPolicy.decide(prev, now, overlayOpen = false, cassetteExpanded = false, canNavigateUp = false))
    }

    @Test
    fun singleBackClosesOverlayFirst() {
        assertEquals(Action.CloseOverlay, BackPressPolicy.decide(1_000L, 3_000L, overlayOpen = true, cassetteExpanded = true, canNavigateUp = true))
        assertEquals(Action.CloseOverlay, BackPressPolicy.decide(0L, 3_000L, overlayOpen = true, cassetteExpanded = false, canNavigateUp = false))
    }

    @Test
    fun singleBackLeavesExpandedCassetteBeforeNavigatingUp() {
        assertEquals(Action.CollapseCassette, BackPressPolicy.decide(1_000L, 3_000L, overlayOpen = false, cassetteExpanded = true, canNavigateUp = true))
        assertEquals(Action.CollapseCassette, BackPressPolicy.decide(0L, 3_000L, overlayOpen = false, cassetteExpanded = true, canNavigateUp = false))
    }

    @Test
    fun singleBackGoesToParentFolder() {
        assertEquals(Action.NavigateUp, BackPressPolicy.decide(1_000L, 3_000L, overlayOpen = false, cassetteExpanded = false, canNavigateUp = true))
    }

    @Test
    fun singleBackAtRootIsIgnored() {
        assertEquals(Action.Ignore, BackPressPolicy.decide(0L, 3_000L, overlayOpen = false, cassetteExpanded = false, canNavigateUp = false))
        assertEquals(Action.Ignore, BackPressPolicy.decide(1_000L, 3_000L, overlayOpen = false, cassetteExpanded = false, canNavigateUp = false))
    }
}
