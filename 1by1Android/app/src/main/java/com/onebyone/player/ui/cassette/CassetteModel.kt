package com.onebyone.player.ui.cassette

import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sqrt
import kotlin.random.Random

/** A rectangle in pixels (or any consistent unit). */
data class CRect(val x: Float, val y: Float, val w: Float, val h: Float) {
    val right: Float get() = x + w
    val bottom: Float get() = y + h
}

/**
 * Pure geometry / colour logic of the animated cassette, ported from 1by1Rust
 * `src/ui/cassette.rs` so the Android widget matches the Windows one exactly.
 * All source coordinates are measured on the 978x636 cassette GIF.
 */
object CassetteModel {
    const val SRC_W = 978f
    const val SRC_H = 636f
    const val ASPECT = SRC_W / SRC_H

    /** Reel centres (outer white ring radius ~51.1). */
    val REEL_LEFT = 287.54f to 287.83f
    val REEL_RIGHT = 690.46f to 285.60f
    const val REEL_DISK_R = 52.2f
    /** One GIF loop (48 frames x 40 ms) is one full revolution. */
    const val REEL_REV_MS = 1920f

    /** Interior of the central viewing window (x0, y0, x1, y1) and its corner radius. */
    val WIN = floatArrayOf(366.5f, 234.0f, 611.5f, 340.0f)
    const val WIN_RADIUS = 5f

    /** Wound-tape radii measured from the reel centres. */
    const val SPOOL_R_MAX = 200f
    const val SPOOL_R_MIN = 84f

    /** Ruled lines of the label: (x0, x1, y of the line's top edge). */
    val RULED_LINES = arrayOf(floatArrayOf(184f, 853f, 114f), floatArrayOf(215f, 854f, 161f))
    /** Horizontal span of the label text boxes, symmetric around the cassette centre. */
    val LABEL_TEXT_X = 165f to 813f
    /** Square cover-art thumbnail on the cream label: (x, y, side). */
    val LABEL_COVER_SRC = floatArrayOf(92f, 87.5f, 100f)
    const val LABEL_COVER_GAP = 16f
    const val LABEL_COVER_RADIUS = 8f

    /** Where the cassette is painted inside an availW x availH box when fitted with contain (centred). */
    fun fittedCassetteRect(availW: Float, availH: Float): CRect {
        if (availW <= 0f || availH <= 0f) return CRect(0f, 0f, 0f, 0f)
        val (w, h) = if (availW / availH > ASPECT) (availH * ASPECT) to availH else availW to (availW / ASPECT)
        return CRect((availW - w) / 2f, (availH - h) / 2f, w, h)
    }

    /** Radii of the left and right wound-tape rolls at progress [p] (clamped to [0, 1]). Constant tape area. */
    fun spoolRadii(p: Float): Pair<Float, Float> {
        val pc = if (p.isNaN()) 0f else p.coerceIn(0f, 1f)
        val mn2 = SPOOL_R_MIN * SPOOL_R_MIN
        val mx2 = SPOOL_R_MAX * SPOOL_R_MAX
        // At the start (p = 0) the left supply reel is full and the right take-up reel is small;
        // as the track plays the tape unwinds from the left onto the right (same as Windows).
        val left = sqrt(mn2 + (1f - pc) * (mx2 - mn2))
        val right = sqrt(mn2 + pc * (mx2 - mn2))
        return left to right
    }

    /** Reel rotation angle in degrees (clockwise) after [elapsedMs] of playing animation. */
    fun reelAngleDeg(elapsedMs: Double): Float {
        val a = (elapsedMs / REEL_REV_MS * 360.0) % 360.0
        return (if (a < 0) a + 360.0 else a).toFloat()
    }

    /** Playback progress in [0, 1] driving the spools; a seek preview wins over the live position. */
    fun progress(positionMs: Long, durationMs: Long, seekPreview: Float?, stopped: Boolean): Float {
        if (seekPreview != null) return if (seekPreview.isNaN()) 0f else seekPreview.coerceIn(0f, 1f)
        if (durationMs <= 0L || stopped) return 0f
        return (positionMs.toFloat() / durationMs.toFloat()).coerceIn(0f, 1f)
    }

    /** Text box for ruled line N (0 or 1), relative to the fitted cassette rectangle. */
    fun labelLineRect(cassette: CRect, line: Int): CRect {
        val yLine = RULED_LINES[line.coerceIn(0, 1)][2]
        val (x0, x1) = LABEL_TEXT_X
        val top = if (line == 0) 72f else 121f
        // Title sits slightly lower now that the ruled lines are gone (bottom edge 114 -> 120).
        val bottomEdge = if (line == 0) 120f else yLine
        val sx = cassette.w / SRC_W
        val sy = cassette.h / SRC_H
        return CRect(cassette.x + x0 * sx, cassette.y + top * sy, (x1 - x0) * sx, (bottomEdge - top) * sy)
    }

    /** Vertical shift (source px) of the label overlay for models whose label strip is at the bottom. */
    const val BOTTOM_LABEL_DY = 404f
    /** Side of the cover thumbnail when it sits on the bottom label strip. */
    const val BOTTOM_LABEL_COVER_SIDE = 76f

    /**
     * v1.0.15: both label text lines are drawn slightly lower so they sit comfortably inside the label
     * band with balanced padding (source px).
     */
    const val LABEL_TEXT_DY = 6f
    /** Extra downward shift of the text on METAL_SUNBURST's bottom strip (centres the two lines in it). */
    const val BOTTOM_LABEL_TEXT_DY = 6f

    private fun shiftDown(cassette: CRect, r: CRect, style: CassetteShellStyle): CRect {
        val sy = cassette.h / SRC_H
        val dy = if (style.labelAtBottom) BOTTOM_LABEL_DY + BOTTOM_LABEL_TEXT_DY else LABEL_TEXT_DY
        return CRect(r.x, r.y + dy * sy, r.w, r.h)
    }

    fun labelLineRect(cassette: CRect, line: Int, style: CassetteShellStyle): CRect =
        shiftDown(cassette, labelLineRect(cassette, line), style)

    fun labelCoverRect(cassette: CRect, style: CassetteShellStyle): CRect {
        val r = labelCoverRect(cassette)
        if (!style.labelAtBottom) return r
        val sy = cassette.h / SRC_H
        val side = BOTTOM_LABEL_COVER_SIDE * cassette.w / SRC_W
        // Vertically centred on the two shifted text lines.
        val cy = r.y + (r.h / 2f) + (BOTTOM_LABEL_DY + BOTTOM_LABEL_TEXT_DY) * sy + 2f * sy
        return CRect(r.x + 6f * cassette.w / SRC_W, cy - side / 2f, side, side * r.h / r.w)
    }

    fun labelLineRectFor(cassette: CRect, line: Int, hasCover: Boolean, style: CassetteShellStyle): CRect {
        val r = labelLineRectFor(cassette, line, hasCover)
        val shifted = shiftDown(cassette, r, style)
        if (!style.labelAtBottom) return shifted
        if (!hasCover) return shifted
        val cover = labelCoverRect(cassette, style)
        val left = cover.x + cover.w + LABEL_COVER_GAP * cassette.w / SRC_W
        val right = labelLineRect(cassette, line).let { it.x + it.w }
        return CRect(left, shifted.y, max(right - left, 0f), shifted.h)
    }

    fun labelCoverRect(cassette: CRect): CRect {
        val (x, y, side) = LABEL_COVER_SRC
        val sx = cassette.w / SRC_W
        val sy = cassette.h / SRC_H
        return CRect(cassette.x + x * sx, cassette.y + y * sy, side * sx, side * sy)
    }

    fun labelCoverRadiusPx(cassetteH: Float): Float = max(LABEL_COVER_RADIUS * cassetteH / SRC_H, 1f)

    /** Text box for ruled line N with or without a cover thumbnail (then left-aligned after the cover). */
    fun labelLineRectFor(cassette: CRect, line: Int, hasCover: Boolean): CRect {
        val r = labelLineRect(cassette, line)
        if (!hasCover) return r
        val cover = labelCoverRect(cassette)
        val sx = cassette.w / SRC_W
        val left = cover.x + cover.w + LABEL_COVER_GAP * sx
        val right = r.x + r.w
        return CRect(left, r.y, max(right - left, 0f), r.h)
    }

    /** Font size (px) for a label line, proportional to the rendered cassette height, bounded. */
    fun labelFontPx(cassetteH: Float, line: Int): Float {
        val frac = if (line == 0) 30f / SRC_H else 25f / SRC_H
        return (cassetteH * frac).coerceIn(7f, 64f)
    }

    /**
     * The two lines written on the label: (title line, filename line), or null when no track is loaded.
     * [fileName] is the file name including extension.
     */
    fun labelLines(fileName: String?, tagTitle: String?, tagArtist: String?): Pair<String, String>? {
        val filename = fileName ?: return null
        val dot = filename.lastIndexOf('.')
        val stem = if (dot > 0) filename.substring(0, dot) else filename
        val title = tagTitle?.trim()?.takeIf { it.isNotEmpty() }
        val artist = tagArtist?.trim()?.takeIf { it.isNotEmpty() }
        val line1 = when {
            artist != null && title != null -> "$artist — $title"
            title != null -> title
            artist != null -> "$artist — $stem"
            else -> stem
        }
        return line1 to filename
    }

    /** Shortest angular distance between two hues, in degrees. */
    fun hueDistance(a: Float, b: Float): Float {
        val d = ((a - b) % 360f + 360f) % 360f
        return min(d, 360f - d)
    }

    /**
     * Random label hue in [0, 360) for a newly loaded track, kept at least 40 degrees away from
     * [previous] so consecutive tracks visibly change colour.
     */
    fun randomHueForTrack(previous: Float?, random: Random = Random.Default): Float {
        var hue = random.nextFloat() * 360f
        if (previous != null && hueDistance(hue, previous) < 40f) {
            hue = (previous + 40f + random.nextInt(280)) % 360f
        }
        return ((hue % 360f) + 360f) % 360f
    }

    // ---- colour helpers (same formulas as the Rust tint) ----

    fun rgbToHsv(r: Int, g: Int, b: Int): FloatArray {
        val rf = r / 255f; val gf = g / 255f; val bf = b / 255f
        val mx = max(rf, max(gf, bf)); val mn = min(rf, min(gf, bf))
        val d = mx - mn
        var h = if (d <= 1e-7f) 0f else if (mx == rf) 60f * (((gf - bf) / d) % 6f)
        else if (mx == gf) 60f * ((bf - rf) / d + 2f) else 60f * ((rf - gf) / d + 4f)
        if (h < 0f) h += 360f
        val s = if (mx <= 0f) 0f else d / mx
        return floatArrayOf(h, s, mx)
    }

    fun hsvToRgb(h: Float, s: Float, v: Float): IntArray {
        val hh = ((h % 360f) + 360f) % 360f
        val c = v * s
        val x = c * (1f - abs((hh / 60f) % 2f - 1f))
        val m = v - c
        val (r, g, b) = when ((hh / 60f).toInt()) {
            0 -> Triple(c, x, 0f)
            1 -> Triple(x, c, 0f)
            2 -> Triple(0f, c, x)
            3 -> Triple(0f, x, c)
            4 -> Triple(x, 0f, c)
            else -> Triple(c, 0f, x)
        }
        fun q(f: Float) = Math.round((f + m) * 255f).coerceIn(0, 255)
        return intArrayOf(q(r), q(g), q(b))
    }
}

/** Tracks the loaded file and picks a new random label hue whenever a different file is loaded. */
class CassetteHueTracker {
    var track: String? = null
        private set
    var hue: Float? = null
        private set

    /** Returns true when the hue changed and the tinted shell must be rebuilt. */
    fun syncTrack(path: String?, random: Random = Random.Default): Boolean {
        return when {
            path != null && path != track -> {
                hue = TrackColorHash.labelHue(TrackColorHash.trackColorHash(TrackColorHash.fileNameOf(path) ?: path))
                track = path
                true
            }
            // Stopped: keep the last colour, but forget the file so replaying it counts as a new load.
            path == null -> {
                track = null
                false
            }
            else -> false
        }
    }
}
