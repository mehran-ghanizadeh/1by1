package com.onebyone.player.ui.dancer

/**
 * Pure geometry for the dancer stage.
 *
 * Dancer frames are normalized 576x532 bitmaps; every character's feet rest on the baseline
 * y = 512 and the head top is around y = 137.
 *
 * v1.0.26 fix: earlier versions (v1.0.14+) computed the scale from the visible figure region
 * (srcTop = 108 .. srcBottom = 520) to draw the character ~25 % taller. The full 576x532 frame was
 * then larger than the stage: it started above the stage top and, for narrow dancers, extended past
 * the sides. The stage clipped it, and because the oversized Image was measured with the stage's
 * own max constraints, Compose shrank its laid-out height to the stage height while keeping the
 * requested width, so ContentScale.FillBounds squashed the bitmap vertically. Result: head / sides
 * cut off and a wrong aspect ratio.
 *
 * Now the whole frame is contain-fitted with one uniform scale,
 * scale = min(boxW / frameW, boxH / bottomSrc), where bottomSrc covers the frame and the soft
 * contact shadow just below the feet. The frame is centred horizontally and anchored so the shadow
 * bottom sits on the stage bottom: head to feet and both sides are always inside the box, the
 * aspect ratio is preserved, and the feet stay right above the seek slider.
 */
object DancerStageLayout {
    const val FRAME_W = 576f
    const val FRAME_H = 532f
    /** Baseline the characters' feet rest on, in frame pixels. */
    const val FEET_Y = 512f
    const val FEET_FRACTION = FEET_Y / FRAME_H

    /** Vertical radius of the contact shadow, as a fraction of the fitted frame height. */
    const val SHADOW_RY_FRACTION = 0.034f
    /** Horizontal radius of the contact shadow, as a fraction of the fitted frame width. */
    const val SHADOW_RX_FRACTION = 0.30f
    /** How far (fraction of the shadow's vertical radius) the shadow centre sits below the feet line. */
    const val SHADOW_CENTER_DROP = 0.35f

    data class Rect(val x: Float, val y: Float, val w: Float, val h: Float) {
        val bottom: Float get() = y + h
        val right: Float get() = x + w
    }

    data class Shadow(val cx: Float, val cy: Float, val rx: Float, val ry: Float) {
        val bottom: Float get() = cy + ry
    }

    /** Frame size (px) of a dancer asset; all 9 dancers are normalized to 576x532. */
    fun frameSize(dancerId: String?): Pair<Float, Float> = Pair(FRAME_W, FRAME_H)

    /** Source y of the bottom of the contact shadow (frame px), never above the frame bottom. */
    fun shadowBottomSrc(frameH: Float = FRAME_H): Float {
        val feetY = FEET_Y / FRAME_H * frameH
        val shadowBelowFeet = SHADOW_RY_FRACTION * frameH * (1f + SHADOW_CENTER_DROP)
        return maxOf(frameH, feetY + shadowBelowFeet)
    }

    /**
     * Contain-fits the whole dancer frame into [availW] x [availH] with a uniform scale, centred
     * horizontally, with the contact-shadow bottom on the stage bottom. The returned rect is the
     * FULL frame in stage px and always lies inside the stage.
     */
    fun fittedBottomRect(availW: Float, availH: Float, dancerId: String? = null): Rect {
        if (availW <= 0f || availH <= 0f) return Rect(0f, 0f, 0f, 0f)
        val (frameW, frameH) = frameSize(dancerId)
        val bottomSrc = shadowBottomSrc(frameH)
        val scale = minOf(availW / frameW, availH / bottomSrc)
        val w = frameW * scale
        val h = frameH * scale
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
