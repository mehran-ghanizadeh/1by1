package com.onebyone.player.ui.cassette

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory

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
) {
    /** Tints ONLY the orange band and the cream label to [hue] (null = original colours). */
    fun tintedShell(hue: Float?): Bitmap {
        val w = shell.width
        val h = shell.height
        val px = IntArray(w * h)
        shell.getPixels(px, 0, w, 0, 0, w, h)
        if (hue != null) {
            for (i in px.indices) {
                val p = px[i]
                val a = p ushr 24
                if (a == 0) continue
                val co = orange[i] / 255f
                val cc = cream[i] / 255f
                if (co <= 0f && cc <= 0f) continue
                val r = (p shr 16) and 0xFF
                val g = (p shr 8) and 0xFF
                val b = p and 0xFF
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
                px[i] = (a shl 24) or (mix(r, t[0]) shl 16) or (mix(g, t[1]) shl 8) or mix(b, t[2])
            }
        }
        return Bitmap.createBitmap(px, w, h, Bitmap.Config.ARGB_8888)
    }

    companion object {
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

        /** Loads the artwork (call off the main thread). Returns null if assets are missing. */
        fun load(context: Context): CassetteArt? = try {
            val shell = decode(context, "cassette_shell.png")
            val orangeBmp = decode(context, "cassette_orange.png")
            val creamBmp = decode(context, "cassette_cream.png")
            val n = shell.width * shell.height
            fun mask(b: Bitmap): IntArray {
                val p = IntArray(b.width * b.height)
                b.getPixels(p, 0, b.width, 0, 0, b.width, b.height)
                return IntArray(n) { if (it < p.size) p[it] and 0xFF else 0 }
            }
            val o = mask(orangeBmp)
            val c = mask(creamBmp)
            orangeBmp.recycle()
            creamBmp.recycle()
            CassetteArt(shell, o, c, decode(context, "cassette_reel_left.png"), decode(context, "cassette_reel_right.png"))
        } catch (_: Throwable) {
            null
        }
    }
}
