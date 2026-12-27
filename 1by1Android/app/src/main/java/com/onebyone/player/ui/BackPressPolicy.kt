package com.onebyone.player.ui

/**
 * System Back behaviour of MainActivity:
 * - two Back presses within [DOUBLE_BACK_WINDOW_MS] (quick double-Back), anywhere, close the activity
 *   without stopping playback;
 * - a single Back press closes an open overlay/sheet/dialog first, otherwise leaves the expanded cassette
 *   view, otherwise goes up to the parent folder (like tapping [..]), and is ignored at the storage root.
 */
object BackPressPolicy {
    const val DOUBLE_BACK_WINDOW_MS = 450L

    enum class Action { ExitActivity, CloseOverlay, CollapseCassette, NavigateUp, Ignore }

    /** True when [nowMs] is a second Back press arriving within the double-Back window after [previousBackMs]. */
    fun isQuickDoubleBack(
        previousBackMs: Long,
        nowMs: Long,
        windowMs: Long = DOUBLE_BACK_WINDOW_MS,
    ): Boolean {
        if (previousBackMs <= 0L) return false
        val elapsed = nowMs - previousBackMs
        return elapsed in 0..windowMs
    }

    fun decide(
        previousBackMs: Long,
        nowMs: Long,
        overlayOpen: Boolean,
        cassetteExpanded: Boolean,
        canNavigateUp: Boolean,
    ): Action = when {
        isQuickDoubleBack(previousBackMs, nowMs) -> Action.ExitActivity
        overlayOpen -> Action.CloseOverlay
        cassetteExpanded -> Action.CollapseCassette
        canNavigateUp -> Action.NavigateUp
        else -> Action.Ignore
    }
}
