package com.onebyone.player.ui.cassette

import kotlin.random.Random

/**
 * Plastic-shell colour choice: Random (a new colour per loaded track) or one fixed colour.
 * Ported from 1by1Rust `src/ui/cassette.rs` (CassetteShellColor).
 */
enum class CassetteShellColor {
    Random, Slate, Charcoal, Ivory, Cobalt, Burgundy, Forest, Amber, Smoke;

    /** Name stored in settings and shown in Settings -> Display. */
    val settingName: String get() = name

    /**
     * Base plastic colour (sRGB) that the shell's shading is applied to. null = original art
     * (Random is never resolved to a base directly; Slate keeps the original purple-slate body).
     */
    val baseRgb: FloatArray?
        get() = when (this) {
            Random, Slate -> null
            Charcoal -> floatArrayOf(46f, 46f, 50f)
            Ivory -> floatArrayOf(226f, 216f, 190f)
            Cobalt -> floatArrayOf(30f, 54f, 112f)
            Burgundy -> floatArrayOf(112f, 30f, 46f)
            Forest -> floatArrayOf(30f, 80f, 50f)
            Amber -> floatArrayOf(142f, 90f, 38f)
            Smoke -> floatArrayOf(72f, 98f, 104f)
        }

    /** Swatch colour for the Settings selector (Slate / Random fallback = the original purple-slate body). */
    val swatchRgb: IntArray
        get() = baseRgb?.let { intArrayOf(it[0].toInt(), it[1].toInt(), it[2].toInt()) } ?: intArrayOf(76, 68, 100)

    companion object {
        /** Every selectable option, in Settings order. */
        val OPTIONS = listOf(Random, Slate, Charcoal, Ivory, Cobalt, Burgundy, Forest, Amber, Smoke)

        /** The fixed colours Random picks from. */
        val FIXED = listOf(Slate, Charcoal, Ivory, Cobalt, Burgundy, Forest, Amber, Smoke)

        /** Parses a stored/selected name (case-insensitive); unknown values fall back to Random. */
        fun fromSetting(name: String?): CassetteShellColor {
            val n = name?.trim() ?: return Random
            return OPTIONS.firstOrNull { it.name.equals(n, ignoreCase = true) } ?: Random
        }

        /** Canonical stored name (unknown -> "Random"). */
        fun sanitizeSetting(name: String?): String = fromSetting(name).name

        /**
         * Random fixed shell colour for a newly loaded track, never equal to the shell colour of the
         * immediately previous track.
         */
        fun randomForTrack(previous: CassetteShellColor?, random: kotlin.random.Random = kotlin.random.Random.Default): CassetteShellColor {
            val n = FIXED.size
            var ix = random.nextInt(n)
            if (previous != null && FIXED[ix] == previous) {
                val step = 1 + random.nextInt(n - 1)
                ix = (ix + step) % n
            }
            return FIXED[ix]
        }
    }
}

/**
 * Tracks the Settings "Cassette shell" choice and the resolved shell colour, mirroring
 * 1by1Rust CassetteWidget::{sync_track, set_shell_preference}.
 */
class CassetteShellTracker {
    var pref: CassetteShellColor = CassetteShellColor.Random
        private set

    /** Resolved plastic-shell colour (never Random). */
    var shell: CassetteShellColor = CassetteShellColor.Slate
        private set
    private var prevShell: CassetteShellColor? = null
    private var track: String? = null

    /** Applies the Settings choice. Returns true if the resolved shell colour changed. */
    fun setPreference(name: String?): Boolean {
        val p = CassetteShellColor.fromSetting(name)
        if (p == pref) return false
        pref = p
        if (p != CassetteShellColor.Random && p != shell) {
            shell = p
            return true
        }
        // Switched to Random (or to the colour already shown): keep the current colour until the next track.
        return false
    }

    /**
     * Call whenever the loaded track changes (same calls as [CassetteHueTracker.syncTrack]).
     * When the setting is Random, picks a new shell colour for every newly loaded file.
     * Returns true if the resolved shell colour changed.
     */
    fun syncTrack(path: String?, random: kotlin.random.Random = kotlin.random.Random.Default): Boolean {
        return when {
            path != null && path != track -> {
                var changed = false
                if (pref == CassetteShellColor.Random) {
                    val previous = if (track != null || prevShell == null) shell else prevShell
                    // The very first load has no previous track: avoid repeating the initial Slate.
                    val next = TrackColorHash.randomShell(TrackColorHash.trackColorHash(TrackColorHash.fileNameOf(path) ?: path))
                    prevShell = shell
                    changed = next != shell
                    shell = next
                }
                track = path
                changed
            }
            path == null -> {
                track = null
                false
            }
            else -> false
        }
    }
}

/** Pixel classification and shading-preserving recolouring of the plastic shell and its borders. */
object CassetteShellRecolor {
    fun luminance(r: Int, g: Int, b: Int): Float = 0.2126f * r + 0.7152f * g + 0.0722f * b

    private fun isDarkShellOutline(s: Float, v: Float): Boolean =
        (v < 0.28f && s > 0.47f) || (v < 0.30f && s > 0.42f)

    /**
     * Plastic shell body pixels: opaque, purple/blue-violet and not neutral (silver screws, cream
     * label and white reels excluded), and not a dark saturated outline.
     */
    fun isShellPlasticPixel(a: Int, r: Int, g: Int, b: Int): Boolean {
        if (a < 8) return false
        val hsv = CassetteModel.rgbToHsv(r, g, b)
        val h = hsv[0]
        val s = hsv[1]
        val v = hsv[2]
        if (s < 0.15f || h < 200f || h > 320f) return false
        return !isDarkShellOutline(s, v)
    }

    /**
     * Dark purple/blue-violet outline pixels of the shell: outer border, inner contour lines and
     * bevels, label and window frames, screw rings and the bottom trapezoid border.
     */
    fun isShellOutlinePixel(a: Int, r: Int, g: Int, b: Int): Boolean {
        if (a < 8) return false
        val hsv = CassetteModel.rgbToHsv(r, g, b)
        return hsv[0] >= 200f && hsv[0] <= 320f && isDarkShellOutline(hsv[1], hsv[2])
    }

    /**
     * Pixels that must never take shell colour even if the blurred mask bleeds slightly into them:
     * light neutral pixels (silver screws, cream label, white reels) and warm pixels (orange band, tape).
     */
    fun isShellProtectedPixel(r: Int, g: Int, b: Int): Boolean {
        val hsv = CassetteModel.rgbToHsv(r, g, b)
        val h = hsv[0]
        val s = hsv[1]
        val v = hsv[2]
        if (s < 0.15f && v > 0.62f) return true
        return s >= 0.25f && (h <= 60f || h >= 340f) && v > 0.45f
    }

    /**
     * Binary shell mask (body + dark outlines) of a straight-ARGB pixel array, plus the median
     * luminance of the opaque body pixels (reference shading).
     */
    fun buildShellMask(px: IntArray): Pair<BooleanArray, Float> {
        val mask = BooleanArray(px.size)
        val lums = ArrayList<Float>()
        for (i in px.indices) {
            val p = px[i]
            val a = p ushr 24
            val r = (p shr 16) and 0xFF
            val g = (p shr 8) and 0xFF
            val b = p and 0xFF
            val body = isShellPlasticPixel(a, r, g, b)
            if (body || isShellOutlinePixel(a, r, g, b)) mask[i] = true
            if (body && a > 200) lums.add(luminance(r, g, b))
        }
        lums.sort()
        val reference = if (lums.isEmpty()) 70f else maxOf(lums[lums.size / 2], 1f)
        return mask to reference
    }

    /** Recolours one straight-RGB pixel of the shell towards the base colour, keeping its relative shading. */
    fun recolorShell(r: Int, g: Int, b: Int, cov: Float, base: FloatArray, reference: Float): IntArray {
        val k = luminance(r, g, b) / maxOf(reference, 1f)
        fun mix(o: Int, t: Float) = Math.round(o + (minOf(t, 255f) - o) * cov).coerceIn(0, 255)
        return intArrayOf(mix(r, base[0] * k), mix(g, base[1] * k), mix(b, base[2] * k))
    }

    /** Separable Gaussian blur (sigma) with clamped edges, like image::imageops::blur on a GrayImage. */
    fun gaussianBlur(src: FloatArray, w: Int, h: Int, sigma: Float): FloatArray {
        if (sigma <= 0f) return src.copyOf()
        val radius = Math.ceil(sigma * 3.0).toInt().coerceAtLeast(1)
        val kernel = FloatArray(2 * radius + 1)
        var sum = 0f
        for (i in -radius..radius) {
            val k = Math.exp(-(i * i) / (2.0 * sigma * sigma)).toFloat()
            kernel[i + radius] = k
            sum += k
        }
        for (i in kernel.indices) kernel[i] /= sum
        val tmp = FloatArray(src.size)
        for (y in 0 until h) {
            val row = y * w
            for (x in 0 until w) {
                var acc = 0f
                for (k in -radius..radius) {
                    val xx = (x + k).coerceIn(0, w - 1)
                    acc += src[row + xx] * kernel[k + radius]
                }
                tmp[row + x] = acc
            }
        }
        val out = FloatArray(src.size)
        for (y in 0 until h) {
            for (x in 0 until w) {
                var acc = 0f
                for (k in -radius..radius) {
                    val yy = (y + k).coerceIn(0, h - 1)
                    acc += tmp[yy * w + x] * kernel[k + radius]
                }
                out[y * w + x] = acc
            }
        }
        return out
    }
}
