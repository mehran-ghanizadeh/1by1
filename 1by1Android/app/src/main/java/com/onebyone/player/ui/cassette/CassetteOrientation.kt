package com.onebyone.player.ui.cassette

import android.content.pm.ActivityInfo

/**
 * Screen-orientation policy for the expanded cassette view.
 *
 * - Normal player view: the manifest default (unspecified) - unchanged behaviour.
 * - Expanded cassette, unlocked (default): follow the physical device orientation (all four rotations),
 *   so turning the phone sideways shows a big landscape cassette.
 * - Expanded cassette, locked: stay in whichever orientation (portrait or landscape, normal or reverse)
 *   the phone is in at the moment of locking.
 * - Leaving the expanded cassette always restores the normal behaviour and clears the lock.
 */
object CassetteOrientation {
    const val NORMAL = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
    const val FOLLOW_SENSOR = ActivityInfo.SCREEN_ORIENTATION_SENSOR
    const val LOCKED = ActivityInfo.SCREEN_ORIENTATION_LOCKED

    /** requestedOrientation value for the given expanded / locked state. */
    fun requestedOrientation(expanded: Boolean, locked: Boolean): Int = when {
        !expanded -> NORMAL
        locked -> LOCKED
        else -> FOLLOW_SENSOR
    }

    /** Lock state after the expanded flag changes: leaving the expanded view always unlocks. */
    fun lockAfterExpandedChange(expanded: Boolean, locked: Boolean): Boolean = expanded && locked

    /** Lock state after tapping the lock button (only meaningful while expanded). */
    fun toggleLock(locked: Boolean): Boolean = !locked
}
