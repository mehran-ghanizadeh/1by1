package com.onebyone.player.ui.dancer

/**
 * Pure geometry for the expanded dancer stage (v1.0.14).
 *
 * Dancer frames are normalized 576x532 bitmaps; every character's feet rest on the baseline
 * y = 512 and the head top is around y = 137, leaving ~115-135 px of empty transparent space at
 * the top of the frame. Instead of fitting the full 532 px frame height, the stage scale is
 * computed from the visible figure region (srcTop = 108 .. srcBottom = 520), so the character is
 * drawn noticeably taller (~25 %). The full frame is still drawn (it may extend above / beside the
 * stage) and the stage clips it with clipToBounds(); the horizontal scale is capped per dancer by
 * the widest extent of that dancer's frames, so arms / swords during the spin never clip sideways.
 * The feet (y = 512) stay right above the soft elliptical ground shadow at the bottom of the stage,
 * directly above the seek slider.
 */
object DancerStageLayout {
    const val FRAME_W = 576f
    const val FRAME_H = 532f
    /** Baseline the characters' feet rest on, in frame pixels. */
    const val FEET_Y = 512f
    const val FEET_FRACTION = FEET_Y / FRAME_H

    /** Visible figure region used to compute the draw scale (frame px). */
    const val VISIBLE_SRC_TOP = 108f
    const val VISIBLE_SRC_BOTTOM = 520f
    const val VISIBLE_SRC_H = VISIBLE_SRC_BOTTOM - VISIBLE_SRC_TOP

    /** Vertical radius of the contact shadow, as a fraction of the fitted frame height. */
    const val SHADOW_RY_FRACTION = 0.034f
    /** Horizontal radius of the contact shadow, as a fraction of the fitted frame width. */
    const val SHADOW_RX_FRACTION = 0.30f
    /** How far (fraction of the shadow's vertical radius) the shadow centre sits below the feet line. */
    const val SHADOW_CENTER_DROP = 0.35f

    /** Safety margin (frame px) kept between a dancer's widest pixel and the stage edge. */
    const val SIDE_MARGIN = 6f

    /**
     * Half-width (frame px, from the frame centre x = 288) of the widest content across all 30 frames
     * of each dancer, measured from the alpha channel. Used so horizontal overflow never clips art.
     */
    fun contentHalfWidth(dancerId: String?): Float = when (dancerId) {
        "anna_williams" -> 180f
        "catalina" -> 137f
        "christie_monteiro" -> 151f
        "julia_chang" -> 135f
        "katarina_alves" -> 128f
        "lara_croft" -> 132f
        "nina_bikini" -> 147f
        "nina_williams" -> 116f
        "tyris_flare" -> 272f
        else -> FRAME_W / 2f - SIDE_MARGIN
    } + SIDE_MARGIN

    data class Rect(val x: Float, val y: Float, val w: Float, val h: Float) {
        val bottom: Float get() = y + h
        val right: Float get() = x + w
    }

    data class Shadow(val cx: Float, val cy: Float, val rx: Float, val ry: Float) {
        val bottom: Float get() = cy + ry
    }

    /** Source y of the bottom of the contact shadow (frame px). */
    private fun shadowBottomSrc(): Float {
        val shadowBelowFeet = SHADOW_RY_FRACTION * FRAME_H * (1f + SHADOW_CENTER_DROP)
        return maxOf(FRAME_H, FEET_Y + shadowBelowFeet)
    }

    /**
     * Fits the frame so the visible figure region fills the stage height, horizontally centred, with
     * the contact shadow bottom on the stage bottom. The returned rect is the FULL 576x532 frame in
     * stage px; it can start above the stage (negative y) or extend past its sides.
     */
    fun fittedBottomRect(availW: Float, availH: Float, dancerId: String? = null): Rect {
        if (availW <= 0f || availH <= 0f) return Rect(0f, 0f, 0f, 0f)
        val bottomSrc = shadowBottomSrc()
        val verticalSpan = bottomSrc - VISIBLE_SRC_TOP
        val scaleH = availH / verticalSpan
        val scaleW = availW / (2f * contentHalfWidth(dancerId))
        val scale = minOf(scaleW, scaleH)
        val w = FRAME_W * scale
        val h = FRAME_H * scale
        val x = (availW - w) / 2f
        val y = availH - bottomSrc * scale
        return Rect(x, y, w, h)
    }

    /** Y coordinate (stage px) of the feet baseline inside a fitted frame [rect]. */
    fun feetY(rect: Rect): Float = rect.y + rect.h * FEET_FRACTION

    /** Soft contact shadow ellipse right beneath the character's feet. */
    fun shadowFor(rect: Rect): Shadow {
        val ry = rect.h * SHADOW_RY_FRACTION
        return Shadow(
            cx = rect.x + rect.w / 2f,
            cy = feetY(rect) + ry * SHADOW_CENTER_DROP,
            rx = rect.w * SHADOW_RX_FRACTION,
            ry = ry,
        )
    }
}