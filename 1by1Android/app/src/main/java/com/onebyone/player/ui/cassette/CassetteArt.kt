package com.onebyone.player.ui.cassette

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap

/**
 * Static cassette artwork, pre-extracted from frame 0 of 1by1Rust's assets/cassette.gif with the
 * same processing as the Windows build (sigma-1 premultiplied blur, label masks by flood fill,
 * the two reel disks and the whole central tape-window interior cleared to transparent).
 *
 *  - cassette_shell.png   : the static shell (straight RGBA)
 *  - cassette_orange.png  : coverage mask of the orange label band
 *  - cassette_cream.png   : coverage mask of the cream writing area
 *  - cassette_reel_left/right.png : the reel disks, cropped; [REEL_*_ORIGIN] is the crop origin in source px
 */
class CassetteArt private constructor(
    val shell: Bitmap,
    private val orange: IntArray,
    private val cream: IntArray,
    val reelLeft: Bitmap,
    val reelRight: Bitmap,
    /** Soft coverage (0..1) of the plastic shell body plus its dark borders/outlines. */
    private val shellMask: FloatArray,
    /** Median luminance of the plastic shell body, reference for shading-preserving recolouring. */
    private val shellRefLum: Float,
) {
    private data class TintKey(val hueBits: Int?, val shell: CassetteShellColor)

    /** Tinted shells cached per (label hue, shell colour) so switching / animation stays smooth. */
    private val tintCache = object : LinkedHashMap<TintKey, Bitmap>(16, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<TintKey, Bitmap>?): Boolean = size > 12
    }

    @Volatile
    private var shadowCache: Bitmap? = null

    @Volatile
    private var shadowImageCache: ImageBitmap? = null

    /** Compose wrappers of the reel sprites, created once so drawing never re-wraps them per frame. */
    val reelLeftImage: ImageBitmap by lazy(LazyThreadSafetyMode.PUBLICATION) { reelLeft.asImageBitmap() }
    val reelRightImage: ImageBitmap by lazy(LazyThreadSafetyMode.PUBLICATION) { reelRight.asImageBitmap() }

    /** Compose wrapper of [shadowBitmap], created once and reused for every frame. */
    fun shadowImage(): ImageBitmap {
        shadowImageCache?.let { return it }
        val img = shadowBitmap().asImageBitmap()
        shadowImageCache = img
        return img
    }

    /** Cached tinted shell for [hue] and [shellColor] (built on first use; call off the main thread). */
    @Synchronized
    fun tintedShell(hue: Float?, shellColor: CassetteShellColor = CassetteShellColor.Slate): Bitmap {
        val key = TintKey(hue?.toRawBits(), shellColor)
        tintCache[key]?.let { if (!it.isRecycled) return it }
        val bmp = buildTintedShell(hue, shellColor)
        tintCache[key] = bmp
        return bmp
    }

    /** Tints the orange band and cream label to [hue] and recolours the plastic shell + borders to [shellColor]. */
    private fun buildTintedShell(hue: Float?, shellColor: CassetteShellColor): Bitmap {
        val w = shell.width
        val h = shell.height
        val px = IntArray(w * h)
        shell.getPixels(px, 0, w, 0, 0, w, h)
        val base = shellColor.baseRgb
        for (i in px.indices) {
            val p = px[i]
            val a = p ushr 24
            if (a == 0) continue
            var r = (p shr 16) and 0xFF
            var g = (p shr 8) and 0xFF
            var b = p and 0xFF
            if (hue != null) {
                val co = orange[i] / 255f
                val cc = cream[i] / 255f
                if (co > 0f || cc > 0f) {
                    val hsv = CassetteModel.rgbToHsv(r, g, b)
                    val t: IntArray
                    val cov: Float
                    if (co >= cc) {
                        // Orange band: keep its own saturation and shading.
                        t = CassetteModel.hsvToRgb(hue, hsv[1], hsv[2]); cov = co
                    } else {
                        // Cream area: tint softly so the ruled lines stay readable.
                        t = CassetteModel.hsvToRgb(hue, 0.30f, hsv[2]); cov = cc
                    }
                    fun mix(o: Int, n: Int) = Math.round(o + (n - o) * cov).coerceIn(0, 255)
                    r = mix(r, t[0]); g = mix(g, t[1]); b = mix(b, t[2])
                }
            }
            if (base != null) {
                var cs = shellMask[i]
                if (cs > 0f && (CassetteShellRecolor.isShellProtectedPixel(r0(p), g0(p), b0(p)) || orange[i] > 64 || cream[i] > 64)) {
                    cs = 0f
                }
                if (cs > 0f) {
                    val n = CassetteShellRecolor.recolorShell(r, g, b, cs, base, shellRefLum)
                    r = n[0]; g = n[1]; b = n[2]
                }
            }
            px[i] = (a shl 24) or (r shl 16) or (g shl 8) or b
        }
        return Bitmap.createBitmap(px, w, h, Bitmap.Config.ARGB_8888)
    }

    private fun r0(p: Int) = (p shr 16) and 0xFF
    private fun g0(p: Int) = (p shr 8) and 0xFF
    private fun b0(p: Int) = p and 0xFF

    /**
     * Soft drop shadow for the expanded view: a black, alpha-blurred silhouette of the cassette,
     * offset downwards, with [SHADOW_PAD] source px padding on every side. Built once, lazily.
     */
    fun shadowBitmap(): Bitmap {
        shadowCache?.let { return it }
        synchronized(this) {
            shadowCache?.let { return it }
            val w = shell.width
            val h = shell.height
            val pad = Math.round(SHADOW_PAD)
            val sw = w + 2 * pad
            val sh = h + 2 * pad
            val src = IntArray(w * h)
            shell.getPixels(src, 0, w, 0, 0, w, h)
            val alpha = FloatArray(sw * sh)
            val off = Math.round(SHADOW_OFFSET_Y)
            for (y in 0 until h) {
                val ty = y + pad + off
                if (ty >= sh) continue
                for (x in 0 until w) {
                    alpha[ty * sw + x + pad] = (src[y * w + x] ushr 24).toFloat()
                }
            }
            val blurred = CassetteShellRecolor.gaussianBlur(alpha, sw, sh, SHADOW_SIGMA)
            val out = IntArray(sw * sh)
            for (i in out.indices) {
                val a = Math.round(blurred[i] * SHADOW_OPACITY).coerceIn(0, 255)
                out[i] = a shl 24
            }
            val bmp = Bitmap.createBitmap(out, sw, sh, Bitmap.Config.ARGB_8888)
            shadowCache = bmp
            return bmp
        }
    }

    companion object {
        /** Padding (source px) around the cassette inside the shadow image, so the blur is never clipped. */
        const val SHADOW_PAD = 56f
        /** Downward offset of the shadow (source px). */
        const val SHADOW_OFFSET_Y = 14f
        /** Blur sigma of the shadow (source px). */
        private const val SHADOW_SIGMA = 16f
        /** Peak opacity of the shadow. */
        private const val SHADOW_OPACITY = 0.42f
        /** Blur sigma applied to the shell mask (same as the Windows prepare_mask). */
        private const val MASK_BLUR_SIGMA = 1.0f

        /** Crop origins (source px) of the reel sprites, and the reel centres inside each sprite. */
        val REEL_LEFT_ORIGIN = 231f to 231f
        val REEL_RIGHT_ORIGIN = 634f to 229f

        private fun decode(context: Context, name: String): Bitmap {
            val opts = BitmapFactory.Options().apply {
                inScaled = false
                inPreferredConfig = Bitmap.Config.ARGB_8888
            }
            return context.assets.open(name).use { BitmapFactory.decodeStream(it, null, opts) }
                ?: error("cannot decode $name")
        }

        @Volatile
        private var cachedInstance: CassetteArt? = null

        /** Returns the process-wide cached [CassetteArt], loading it once off the main thread. */
        fun getOrLoad(context: Context): CassetteArt? {
            cachedInstance?.let { return it }
            return synchronized(this) {
                cachedInstance?.let { return@synchronized it }
                load(context.applicationContext)?.also { cachedInstance = it }
            }
        }

        /** Loads the artwork (call off the main thread). Returns null if assets are missing. */
        fun load(context: Context): CassetteArt? = try {
            val shell = decode(context, "cassette_shell.png")
            val orangeBmp = decode(context, "cassette_orange.png")
            val creamBmp = decode(context, "cassette_cream.png")
            val w = shell.width
            val h = shell.height
            val n = w * h
            fun mask(b: Bitmap): IntArray {
                val p = IntArray(b.width * b.height)
                b.getPixels(p, 0, b.width, 0, 0, b.width, b.height)
                return IntArray(n) { if (it < p.size) p[it] and 0xFF else 0 }
            }
            val o = mask(orangeBmp)
            val c = mask(creamBmp)
            orangeBmp.recycle()
            creamBmp.recycle()
            val shellPx = IntArray(n)
            shell.getPixels(shellPx, 0, w, 0, 0, w, h)
            val (binary, refLum) = CassetteShellRecolor.buildShellMask(shellPx)
            val soft = CassetteShellRecolor.gaussianBlur(FloatArray(n) { if (binary[it]) 255f else 0f }, w, h, MASK_BLUR_SIGMA)
            val shellMask = FloatArray(n) { (soft[it] / 255f).coerceIn(0f, 1f) }
            CassetteArt(shell, o, c, decode(context, "cassette_reel_left.png"), decode(context, "cassette_reel_right.png"), shellMask, refLum)
        } catch (_: Throwable) {
            null
        }
    }
}

