package com.onebyone.player.ui.cassette

import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.SweepGradient
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.roundToInt
import kotlin.math.sin

/**
 * Pure-vector renderers for the seven additional cassette shell models (see [CassetteShellStyle]).
 *
 * Ported from the Windows renderer (1by1Rust src/ui/cassette/cassette_models.rs) so every model has
 * the same geometry, paint order and colours on Android and Windows: the shared traced outer
 * silhouette, the shared traced label outline (68..912 x 66..432), bottom trapezoid, corner screws,
 * capstan/guide holes and reel centres. Everything is drawn in the 978x636 source coordinate space
 * with cached [Path] / [Shader] objects: no allocations happen per animation frame.
 */
internal object CassetteShellVariants {
    private val LX = CassetteModel.REEL_LEFT.first; private val LY = CassetteModel.REEL_LEFT.second
    private val RX = CassetteModel.REEL_RIGHT.first; private val RY = CassetteModel.REEL_RIGHT.second
    private const val LH = CassetteModel.SRC_H

    // Windows cassette_models.rs constants.
    private val GOLD = intArrayOf(214, 172, 78)
    private val GOLD_LIGHT = intArrayOf(246, 220, 140)
    private val GOLD_DARK = intArrayOf(150, 112, 40)
    private val IVORY = intArrayOf(244, 240, 226)
    private val CREAM = intArrayOf(240, 232, 206)
    private val DARK_INK = intArrayOf(17, 17, 17)

    // ---- paints (reused; all cassette drawing is serialised on the UI thread / one notification worker) ----
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeJoin = Paint.Join.ROUND
        strokeCap = Paint.Cap.BUTT
    }
    private val spoolPaint = Paint(Paint.ANTI_ALIAS_FLAG)

    private fun argb(rgb: IntArray, alpha: Int = 255) = CassetteVector.argb(rgb, alpha)
    private fun shade(rgb: IntArray, k: Float) = CassetteVector.shade(rgb, k)
    private fun tint(rgb: IntArray, t: Float) = CassetteVector.tint(rgb, t)
    private fun mix(a: IntArray, b: IntArray, t: Float) = IntArray(3) { (a[it] + (b[it] - a[it]) * t).roundToInt().coerceIn(0, 255) }
    private fun hsv(h: Float, s: Float, v: Float) = CassetteModel.hsvToRgb(h, s, v)
    private fun clamp01(t: Float) = t.coerceIn(0f, 1f)

    /** Subtle label-hue wash that keeps a light writing strip light enough for dark ink (Windows label_wash). */
    private fun labelWash(light: IntArray, hash: ULong?, amount: Float): IntArray =
        if (hash == null) light else mix(light, hsv(CassettePalette.labelHue(hash), 0.40f, 0.97f), amount)

    private fun vGrad(y0: Float, y1: Float, colors: IntArray, stops: FloatArray? = null) =
        LinearGradient(0f, y0, 0f, y1, colors, stops, Shader.TileMode.CLAMP)

    // ---- cached geometry ----

    private fun roundRect(l: Float, t: Float, r: Float, b: Float, rad: Float) = Path().apply {
        addRoundRect(RectF(l, t, r, b), rad, rad, Path.Direction.CW)
    }

    private val shellPath: Path get() = CassetteVector.outerShellPath

    /** Shared traced label outline, identical to the Windows traced label path (and to CLASSIC on Android). */
    private val labelPath: Path by lazy {
        Path().apply {
            moveTo(110f, 72.5f)
            cubicTo(290f, 66.5f, 660f, 65.5f, 868f, 69.5f)
            cubicTo(898f, 70.5f, 911f, 86.0f, 911.5f, 118.0f)
            cubicTo(912.5f, 210.0f, 911.0f, 315.0f, 905.5f, 386.0f)
            cubicTo(903.0f, 415.0f, 888.0f, 428.0f, 858.0f, 429.0f)
            cubicTo(680.0f, 431.5f, 300.0f, 433.0f, 122.0f, 431.5f)
            cubicTo(90.0f, 431.0f, 76.0f, 417.0f, 73.5f, 386.0f)
            cubicTo(69.0f, 315.0f, 67.5f, 210.0f, 68.5f, 118.0f)
            cubicTo(69.0f, 87.0f, 82.0f, 73.5f, 110.0f, 72.5f)
            close()
        }
    }

    /** Inner right-wall & bottom-edge shadow bevel step, mirroring CLASSIC's top-left catchlight ribbon. */
    private val bottomRightBevelPath: Path by lazy {
        Path().apply {
            moveTo(946.5f, 52.0f)
            cubicTo(951.0f, 141.0f, 960.5f, 336.0f, 959.5f, 574.0f)
            cubicTo(959.0f, 600.0f, 947.0f, 611.5f, 920.0f, 612.5f)
            cubicTo(884.0f, 613.0f, 842.0f, 613.5f, 819.0f, 614.0f)
            cubicTo(809.0f, 614.5f, 802.0f, 620.5f, 786.0f, 621.0f)
            cubicTo(640.0f, 622.0f, 340.0f, 622.0f, 194.0f, 621.0f)
            cubicTo(180.0f, 620.5f, 174.0f, 614.5f, 162.0f, 614.0f)
            cubicTo(132.0f, 614.0f, 96.0f, 613.5f, 63.0f, 612.5f)
            cubicTo(38.0f, 611.5f, 25.0f, 600.0f, 23.0f, 574.0f)
        }
    }

    /** Only the two hollow reel spindle holes. */
    private val reelHolesPath: Path by lazy {
        Path().apply {
            addCircle(LX, LY, CassetteVector.REEL_HOLE_R, Path.Direction.CW)
            addCircle(RX, RY, CassetteVector.REEL_HOLE_R, Path.Direction.CW)
        }
    }

    private fun openings(window: Path?): Path = Path(reelHolesPath).apply { if (window != null) addPath(window) }

    /** Classic central cavity (CLEAR_SMOKE, TRICOLOR_C60, CHROME_CHEVRON uses its own recessed window). */
    private val classicWindow: Path get() = CassetteVector.cavityPath
    private val classicOpenings: Path by lazy { openings(classicWindow) }

    /** SVEMA: narrow central tape window (Windows rrect 392,236 - 586,338, radius 6). */
    private val svemaWindow: Path by lazy { roundRect(392f, 236f, 586f, 338f, 6f) }
    private val svemaOpenings: Path by lazy { openings(svemaWindow) }

    /** CHROME_CHEVRON recessed central window (Windows rrect 372,238 - 606,336, radius 8). */
    private val chromeWindow: Path by lazy { roundRect(372f, 238f, 606f, 336f, 8f) }
    private val chromeOpenings: Path by lazy { openings(chromeWindow) }

    /** Accent ring around each TricolorC60 reel opening (Windows: |d - 60.5| < 6, i.e. 12 thick). */
    private const val TRICOLOR_REEL_RING_W = 12f
    private const val TRICOLOR_REEL_RING_R = 60.5f

    /** METAL_SUNBURST centre window (Windows rrect 384,240 - 594,334, radius 10). */
    private val metalWindow: Path by lazy { roundRect(384f, 240f, 594f, 334f, 10f) }
    private val metalOpenings: Path by lazy { openings(metalWindow) }

    /** OVAL_WINDOW: capsule / sausage spanning both reels, semicircular ends centred on the reels
     *  (Windows CAPSULE_R = 76). */
    const val CAPSULE_R = 76f
    private val capsuleCy = (LY + RY) * 0.5f
    private fun capsule(expand: Float): Path = roundRect(
        LX - CAPSULE_R - expand, capsuleCy - CAPSULE_R - expand,
        RX + CAPSULE_R + expand, capsuleCy + CAPSULE_R + expand,
        CAPSULE_R + expand,
    )
    private val ovalWindow: Path by lazy { capsule(0f) }
    private val ovalOpenings: Path by lazy { openings(ovalWindow) }
    /** Silver rim: Windows paints -1 < ld < 24 around the capsule edge. */
    private val ovalSilverRim: Path by lazy {
        Path().apply { if (!op(capsule(24f), capsule(-1f), Path.Op.DIFFERENCE)) set(capsule(24f)) }
    }

    /** GOLD_REEL gold flange outer radius (Windows disk 54..108). */
    const val GOLD_SPOOL_R = 108f

    /**
     * GOLD_REEL punches only the reel spindle holes: the gold flanges are opaque and sit on the shell,
     * and the tape pack is drawn inside them (never a punched circular window or a centre window).
     */
    private val goldOpenings: Path by lazy { Path(reelHolesPath) }

    /** Inner edge of the GOLD_REEL tape pack (just outside the hub), matching Windows. */
    const val GOLD_TAPE_R_MIN = 56f
    /** Full natural winding radius cap so a full pack stays inside the smoky window (Windows: 170). */
    const val GOLD_TAPE_R_MAX = 170f

    /** Smoky window area of GOLD_REEL that the tape and gold flanges may occupy (Windows band 196..426, x 78..900). */
    const val GOLD_WINDOW_TOP = 196f
    const val GOLD_WINDOW_BOTTOM = 426f
    const val GOLD_WINDOW_LEFT = 78f
    const val GOLD_WINDOW_RIGHT = 900f

    /** Full natural spool radius, clamped to [GOLD_TAPE_R_MIN, GOLD_TAPE_R_MAX]; may extend beyond the gold flange. */
    fun goldTapeRadius(classicRadius: Float): Float = classicRadius.coerceIn(GOLD_TAPE_R_MIN, GOLD_TAPE_R_MAX)

    /** Left / right GOLD_REEL tape-pack radii at [progress] (same winding direction as Classic). */
    fun goldTapeRadii(progress: Float): Pair<Float, Float> {
        val (l, r) = CassetteModel.spoolRadii(progress)
        return goldTapeRadius(l) to goldTapeRadius(r)
    }

    private val goldWindowClip: Path by lazy {
        Path().apply { addRect(GOLD_WINDOW_LEFT, GOLD_WINDOW_TOP, GOLD_WINDOW_RIGHT, GOLD_WINDOW_BOTTOM, Path.Direction.CW) }
    }

    /** Warm oxide-brown concentric grooves with a soft sheen (same colours as Windows). */
    private val goldTapeShader: RadialGradient by lazy {
        val rMax = GOLD_TAPE_R_MAX
        val n = 170
        val colors = IntArray(n + 1)
        val stops = FloatArray(n + 1)
        val dark = intArrayOf(138, 74, 30)
        val light = intArrayOf(206, 132, 62)
        for (i in 0..n) {
            val d = rMax * i / n
            val groove = 0.5f + 0.5f * sin(d * 0.62f)
            val t = 0.25f + 0.7f * groove
            colors[i] = Color.rgb(
                (dark[0] + (light[0] - dark[0]) * t).roundToInt(),
                (dark[1] + (light[1] - dark[1]) * t).roundToInt(),
                (dark[2] + (light[2] - dark[2]) * t).roundToInt(),
            )
            stops[i] = d / rMax
        }
        RadialGradient(0f, 0f, rMax, colors, stops, Shader.TileMode.CLAMP)
    }

    /** One open sector cutout of the gold flange (Windows: angular half-width 0.2 sector, 66 < d < 98), pointing +x. */
    private val goldSector: Path by lazy {
        val half = 0.20f * (2f * PI.toFloat() / 3f)
        val c = cos(half); val s = sin(half)
        Path().apply {
            moveTo(66f * c, -66f * s)
            lineTo(98f * c, -98f * s)
            arcTo(RectF(-98f, -98f, 98f, 98f), -Math.toDegrees(half.toDouble()).toFloat(), 2f * Math.toDegrees(half.toDouble()).toFloat())
            lineTo(66f * c, 66f * s)
            arcTo(RectF(-66f, -66f, 66f, 66f), Math.toDegrees(half.toDouble()).toFloat(), -2f * Math.toDegrees(half.toDouble()).toFloat())
            close()
        }
    }

    /** Brushed-gold flange (54..108) with its 3 sector cutouts subtracted, so the cutouts are open. */
    private val goldFlangePath: Path by lazy {
        val disk = Path().apply {
            fillType = Path.FillType.EVEN_ODD
            addCircle(0f, 0f, GOLD_SPOOL_R, Path.Direction.CW)
            addCircle(0f, 0f, 54f, Path.Direction.CW)
        }
        val cuts = Path()
        val m = Matrix()
        for (k in 0 until 3) {
            m.setRotate(k * 120f)
            cuts.addPath(goldSector, m)
        }
        Path().apply {
            if (!op(disk, cuts, Path.Op.DIFFERENCE)) set(disk)
        }
    }

    private val goldCutoutsPath: Path by lazy {
        val cuts = Path()
        val m = Matrix()
        for (k in 0 until 3) {
            m.setRotate(k * 120f)
            cuts.addPath(goldSector, m)
        }
        cuts
    }

    /** SVEMA cream writing panel behind the title / artist lines (Windows rrect 150,80 - 828,186, radius 6). */
    private val svemaPanel: Path by lazy { roundRect(150f, 80f, 828f, 186f, 6f) }

    /** METAL_SUNBURST label panel: the shared traced label outline (68..912 x 66..432), ending well above
     *  the bottom trapezoid (top edge y = 452). White top writing band, dark middle, white lower band. */
    const val METAL_LABEL_L = 68f
    const val METAL_LABEL_T = 66f
    const val METAL_LABEL_R = 912f
    const val METAL_LABEL_B = 432f
    const val METAL_TOP_BAND_B = 196f
    const val METAL_LOWER_BAND_T = 376f

    /** SVEMA tilted corner sticker (Windows rrect centre 846,404, half 34x13, rotated -0.14 rad). */
    private val svemaSticker: Path by lazy { roundRect(846f - 34f, 404f - 13f, 846f + 34f, 404f + 13f, 2f) }

    private val goldSpoolShader: SweepGradient by lazy {
        SweepGradient(
            0f, 0f,
            intArrayOf(
                argb(GOLD_LIGHT), argb(GOLD), argb(GOLD_DARK), argb(GOLD), argb(GOLD_LIGHT),
                argb(shade(GOLD, 0.86f)), argb(GOLD_DARK), argb(GOLD), argb(GOLD_LIGHT),
            ),
            floatArrayOf(0f, 0.12f, 0.25f, 0.38f, 0.5f, 0.62f, 0.75f, 0.88f, 1f),
        )
    }

    private val spoolShaders: Array<RadialGradient> by lazy {
        Array(CassettePalette.TAPE_COUNT) { idx ->
            val (dark, light) = CassettePalette.tapeColors(idx)
            val rMax = CassetteModel.SPOOL_R_MAX
            val n = 120
            val colors = IntArray(n + 1)
            val stops = FloatArray(n + 1)
            for (i in 0..n) {
                val d = rMax * i / n
                val s = 0.5f + 0.5f * cos(d / 8.4f * 2f * PI.toFloat())
                fun ch(c: Int) = (dark[c] + (light[c] - dark[c]) * s).roundToInt().coerceIn(0, 255)
                colors[i] = Color.rgb(ch(0), ch(1), ch(2))
                stops[i] = d / rMax
            }
            RadialGradient(0f, 0f, rMax, colors, stops, Shader.TileMode.CLAMP)
        }
    }

    /** ClearSmoke tape visible through the translucent body: vertical band 200..372 (Windows). */
    private val clearSmokeTapeClip: Path by lazy {
        Path().apply { addRect(0f, 200f, 978f, 372f, Path.Direction.CW) }
    }

    // ---- colours ----

    /** Body colour of a non-classic model, exactly the Windows per-model body formula. */
    fun bodyRgb(style: CassetteShellStyle, shellIndex: Int): IntArray {
        val shell = CassetteVector.shellBaseRgb(shellIndex)
        return when (style) {
            CassetteShellStyle.CLEAR_SMOKE -> mix(shade(shell, 0.78f), tint(shell, 0.10f), 0.22f)
            CassetteShellStyle.GOLD_REEL -> mix(shade(shell, 0.70f), tint(shell, 0.06f), 0.28f)
            CassetteShellStyle.SVEMA_VINTAGE -> mix(shade(shell, 0.72f), shell, 0.42f)
            CassetteShellStyle.TRICOLOR_C60 ->
                if (CassetteVector.luminance(shell) > 175f) mix(intArrayOf(214, 210, 198), shell, 0.62f)
                else mix(tint(shell, 0.34f), shell, 0.28f)
            CassetteShellStyle.CHROME_CHEVRON -> mix(shade(shell, 0.58f), tint(shell, 0.10f), 0.18f)
            CassetteShellStyle.OVAL_WINDOW -> mix(shade(shell, 0.66f), tint(shell, 0.14f), 0.24f)
            CassetteShellStyle.METAL_SUNBURST -> mix(intArrayOf(12, 12, 14), shade(shell, 0.58f), 0.62f)
            CassetteShellStyle.CLASSIC -> shell
        }
    }

    /** Background colour behind the track title text for [style] (Windows writing-strip colours). */
    fun labelBackgroundRgb(style: CassetteStyle): IntArray {
        val shell = CassetteVector.shellBaseRgb(style.shellIndex)
        val h = style.hash
        return when (style.shellStyle) {
            CassetteShellStyle.CLASSIC -> CassetteVector.upperLabelRgb(h)
            CassetteShellStyle.CLEAR_SMOKE -> labelWash(mix(intArrayOf(236, 234, 226), tint(shell, 0.55f), 0.10f), h, 0.16f)
            CassetteShellStyle.GOLD_REEL -> labelWash(IVORY, h, 0.16f)
            CassetteShellStyle.SVEMA_VINTAGE -> CREAM
            CassetteShellStyle.TRICOLOR_C60 -> intArrayOf(246, 243, 232)
            CassetteShellStyle.CHROME_CHEVRON -> labelWash(intArrayOf(236, 234, 226), h, 0.16f)
            CassetteShellStyle.OVAL_WINDOW -> labelWash(intArrayOf(248, 248, 246), h, 0.16f)
            CassetteShellStyle.METAL_SUNBURST -> labelWash(intArrayOf(248, 248, 246), h, 0.14f)
        }
    }

    /** Title / artist ink: Windows draws the label text in dark ink (0x111111) on every model. */
    fun labelInkRgb(style: CassetteStyle): IntArray = DARK_INK

    private val goldDiamond: Path by lazy {
        Path().apply {
            moveTo(864f, 107f); lineTo(877f, 120f); lineTo(864f, 133f); lineTo(851f, 120f); close()
        }
    }

    // ---- entry point ----

    fun draw(canvas: Canvas, style: CassetteStyle, progress: Float, angleDeg: ReelAngles, shadow: Boolean) {
        val model = style.shellStyle
        val window: Path
        val openings: Path
        when (model) {
            CassetteShellStyle.SVEMA_VINTAGE -> { window = svemaWindow; openings = svemaOpenings }
            CassetteShellStyle.METAL_SUNBURST -> { window = metalWindow; openings = metalOpenings }
            CassetteShellStyle.OVAL_WINDOW -> { window = ovalWindow; openings = ovalOpenings }
            CassetteShellStyle.GOLD_REEL -> { window = goldWindowClip; openings = goldOpenings }
            CassetteShellStyle.CHROME_CHEVRON -> { window = chromeWindow; openings = chromeOpenings }
            else -> { window = classicWindow; openings = classicOpenings }
        }
        val shell = CassetteVector.shellBaseRgb(style.shellIndex)
        val body = bodyRgb(model, style.shellIndex)

        // Punch the reel spindle holes (and the model's window) out of the shell and its shadow, so the
        // spindle centres stay fully transparent on every model.
        canvas.save()
        canvas.clipOutPath(openings)
        if (shadow) CassetteVector.drawShadow(canvas)

        // Large tape spools visible through the translucent CLEAR_SMOKE body (Windows band y 200..372).
        if (model == CassetteShellStyle.CLEAR_SMOKE) {
            canvas.save()
            canvas.clipPath(shellPath)
            canvas.clipPath(clearSmokeTapeClip)
            drawSpools(canvas, progress, style.tapeIndex, 235)
            canvas.restore()
        }

        when (model) {
            CassetteShellStyle.CLEAR_SMOKE -> drawClearSmoke(canvas, style, body)
            CassetteShellStyle.GOLD_REEL -> drawGoldShell(canvas, style, body)
            CassetteShellStyle.SVEMA_VINTAGE -> drawSvema(canvas, style, body)
            CassetteShellStyle.TRICOLOR_C60 -> drawTricolor(canvas, style, body)
            CassetteShellStyle.CHROME_CHEVRON -> drawChrome(canvas, style, body)
            CassetteShellStyle.OVAL_WINDOW -> drawOval(canvas, style, body)
            CassetteShellStyle.METAL_SUNBURST -> drawMetal(canvas, style, body)
            CassetteShellStyle.CLASSIC -> {}
        }
        sharedHardware(canvas, model, shell, body)
        canvas.restore() // end of the openings clip-out

        // Tape visible through the model's window (never inside the reel holes).
        if (model == CassetteShellStyle.GOLD_REEL) {
            // Magnetic tape packs BEHIND the gold flanges.
            canvas.save()
            canvas.clipOutPath(reelHolesPath)
            canvas.clipPath(goldWindowClip)
            drawGoldTape(canvas, progress)
            canvas.restore()
        } else {
            canvas.save()
            canvas.clipOutPath(reelHolesPath)
            canvas.save()
            canvas.clipPath(window)
            drawSpools(canvas, progress, style.tapeIndex, 255)
            canvas.restore()
            canvas.restore()
        }

        // Gold open-reel spools rotate with the reels, drawn under the hollow hub.
        if (model == CassetteShellStyle.GOLD_REEL) {
            canvas.save()
            canvas.clipOutPath(reelHolesPath)
            canvas.clipPath(goldWindowClip)
            drawGoldSpool(canvas, LX, LY, angleDeg.left)
            drawGoldSpool(canvas, RX, RY, angleDeg.right)
            canvas.restore()
        }

        CassetteVector.currentHubRgb = CassetteVector.hubRgb(style.hash)
        CassetteVector.drawReelForStyle(canvas, CassetteModel.REEL_LEFT, angleDeg.left)
        CassetteVector.drawReelForStyle(canvas, CassetteModel.REEL_RIGHT, angleDeg.right)

        // Soft cast drop shadow under the bottom edge of the top label, painted over tape and reels.
        drawLabelCastShadow(canvas, model)

        // CLASSIC-style 3D molded rim, adapted to each shell's palette (Windows model rim rules).
        val tri = model == CassetteShellStyle.TRICOLOR_C60
        canvas.save()
        canvas.clipPath(shellPath)
        stroke.shader = null
        stroke.color = if (tri) argb(intArrayOf(236, 230, 214), 224) else argb(CassetteVector.tint(body, 0.22f), 224)
        stroke.strokeWidth = 6.0f
        canvas.drawPath(CassetteVector.topBevelPath, stroke)
        stroke.color = if (tri) argb(intArrayOf(92, 82, 68), 140) else argb(CassetteVector.shade(body, 0.28f), 140)
        stroke.strokeWidth = 4.4f
        canvas.drawPath(bottomRightBevelPath, stroke)
        canvas.restore()
        stroke.shader = null
        stroke.color = if (tri) argb(intArrayOf(78, 70, 58)) else argb(CassetteVector.shade(body, 0.42f))
        stroke.strokeWidth = CassetteVector.SHELL_BORDER
        canvas.drawPath(shellPath, stroke)
    }

    /** Windows shared_hardware: subtle trapezoid ribs, trapezoid border, holes, screws. */
    private fun sharedHardware(canvas: Canvas, model: CassetteShellStyle, shell: IntArray, body: IntArray) {
        val lightShell = model == CassetteShellStyle.TRICOLOR_C60
        val border = if (lightShell) intArrayOf(110, 106, 96) else shade(shell, 0.30f).let { intArrayOf(minOf(it[0], 40), minOf(it[1], 40), minOf(it[2], 40)) }

        canvas.save()
        canvas.clipPath(CassetteVector.trapezoidPath)
        fill.shader = null
        fill.color = if (lightShell) Color.argb(26, 0, 0, 0) else Color.argb(26, 255, 255, 255)
        var k = 0
        while (k <= 12) {
            val ry = 467f + k * 12.6f
            canvas.drawRect(150f, ry - 2.6f, 830f, ry + 2.8f, fill)
            k++
        }
        canvas.restore()

        // Same inner top & left trapezoid catchlight as Classic.
        canvas.save()
        canvas.clipPath(CassetteVector.trapezoidPath)
        stroke.shader = null
        stroke.color = if (lightShell) argb(intArrayOf(236, 230, 214), 148) else argb(tint(body, 0.36f), 148)
        stroke.strokeWidth = 9.5f
        canvas.drawPath(CassetteVector.trapezoidInnerHighlightPath, stroke)
        canvas.restore()

        stroke.shader = null
        stroke.color = argb(if (model == CassetteShellStyle.METAL_SUNBURST) intArrayOf(70, 60, 34) else border)
        stroke.strokeWidth = 10f
        canvas.drawPath(CassetteVector.trapezoidPath, stroke)

        val holeFill = if (lightShell) intArrayOf(150, 146, 136) else intArrayOf(18, 18, 22)
        for ((hx, hy) in CassetteVector.CAPSTAN_HOLES) hole(canvas, hx, hy, CassetteVector.CAPSTAN_R, 6.5f, holeFill, border)
        for ((hx, hy) in CassetteVector.GUIDE_HOLES) hole(canvas, hx, hy, CassetteVector.GUIDE_R, 6.2f, holeFill, border)

        for ((sx, sy) in CassetteVector.SCREWS) {
            if (model == CassetteShellStyle.CLEAR_SMOKE || model == CassetteShellStyle.GOLD_REEL /* screw boss rings */) {
                stroke.color = Color.argb(140, 170, 174, 182)
                stroke.strokeWidth = 3.2f
                canvas.drawCircle(sx, sy, 24f, stroke)
            }
            CassetteVector.drawScrewForStyle(canvas, sx, sy, border)
        }
    }

    private fun hole(canvas: Canvas, cx: Float, cy: Float, r: Float, borderW: Float, fillRgb: IntArray, border: IntArray) {
        fill.shader = null
        fill.color = argb(fillRgb)
        canvas.drawCircle(cx, cy, r, fill)
        stroke.shader = null
        stroke.color = argb(border)
        stroke.strokeWidth = borderW
        canvas.drawCircle(cx, cy, r, stroke)
    }

    /** Bottom edge (source y) of the top label for the cast shadow (Windows overlay label_bottom). */
    private fun labelShadowTop(model: CassetteShellStyle): Float = when (model) {
        CassetteShellStyle.GOLD_REEL -> 194f
        CassetteShellStyle.CHROME_CHEVRON -> 186f
        CassetteShellStyle.SVEMA_VINTAGE -> 214f
        else -> 196f
    }

    private fun drawLabelCastShadow(canvas: Canvas, model: CassetteShellStyle) {
        val bottom = labelShadowTop(model)
        canvas.save()
        canvas.clipPath(shellPath)
        canvas.clipOutPath(reelHolesPath)
        fill.shader = LinearGradient(
            0f, bottom, 0f, bottom + 14f,
            Color.argb(115, 8, 9, 12), Color.argb(0, 8, 9, 12), Shader.TileMode.CLAMP,
        )
        canvas.drawRect(68f, bottom, 910f, bottom + 14f, fill)
        fill.shader = null
        canvas.restore()
    }

    // ---- shared pieces ----

    private fun drawGoldTape(canvas: Canvas, progress: Float) {
        val (rl, rr) = goldTapeRadii(progress)
        spoolPaint.shader = goldTapeShader
        spoolPaint.alpha = 250
        canvas.save(); canvas.translate(LX, LY); canvas.drawCircle(0f, 0f, rl, spoolPaint); canvas.restore()
        canvas.save(); canvas.translate(RX, RY); canvas.drawCircle(0f, 0f, rr, spoolPaint); canvas.restore()
        spoolPaint.alpha = 255
    }

    private fun drawSpools(canvas: Canvas, progress: Float, tapeIndex: Int, alpha: Int) {
        val (rl, rr) = CassetteModel.spoolRadii(progress)
        spoolPaint.shader = spoolShaders[tapeIndex.coerceIn(0, CassettePalette.TAPE_COUNT - 1)]
        spoolPaint.alpha = alpha
        canvas.save(); canvas.translate(LX, LY); canvas.drawCircle(0f, 0f, rl, spoolPaint); canvas.restore()
        canvas.save(); canvas.translate(RX, RY); canvas.drawCircle(0f, 0f, rr, spoolPaint); canvas.restore()
        spoolPaint.alpha = 255
    }

    /** Body gradient helper: vertical gradient from y=0 to y=LH between two colours. */
    private fun bodyGradient(canvas: Canvas, top: IntArray, bottom: IntArray, alpha: Int) {
        fill.shader = vGrad(0f, LH, intArrayOf(argb(top, alpha), argb(bottom, alpha)))
        canvas.drawPath(shellPath, fill)
        fill.shader = null
    }

    /** Fill a horizontal band of the shared label outline. */
    private fun labelBand(canvas: Canvas, y0: Float, y1: Float, rgb: IntArray, alpha: Int = 255) {
        canvas.save()
        canvas.clipPath(labelPath)
        if (y0 > 0f || y1 < LH) canvas.clipRect(0f, y0, 978f, y1)
        fill.shader = null
        fill.color = argb(rgb, alpha)
        canvas.drawPath(labelPath, fill)
        canvas.restore()
    }

    private fun labelBorder(canvas: Canvas, rgb: IntArray, width: Float) {
        stroke.shader = null
        stroke.color = argb(rgb)
        stroke.strokeWidth = width
        canvas.drawPath(labelPath, stroke)
    }

    // ---- 1. CLEAR_SMOKE (TDK D-60) ----

    private fun drawClearSmoke(canvas: Canvas, style: CassetteStyle, body: IntArray) {
        bodyGradient(canvas, tint(body, 0.10f), shade(body, 0.75f), 189)

        canvas.save()
        canvas.clipPath(shellPath)
        // Subtle inner structural ribs.
        stroke.shader = null
        stroke.color = Color.argb(41, 200, 202, 210)
        stroke.strokeWidth = 2.8f
        for (rx in floatArrayOf(118f, 150f, 828f, 860f)) canvas.drawLine(rx, 20f, rx, 620f, stroke)
        stroke.strokeWidth = 2.4f
        for (ry in floatArrayOf(446f, 470f, 494f)) {
            canvas.drawLine(20f, ry, 170f, ry, stroke)
            canvas.drawLine(808f, ry, 958f, ry, stroke)
        }
        canvas.restore()

        // Light top label strip for the track text.
        labelBand(canvas, 0f, 196f, labelBackgroundRgb(style), 242)
        // Gold accent ring on the lower label band (the bitmap lettering is omitted on Windows too).
        canvas.save()
        canvas.clipPath(labelPath)
        stroke.shader = null
        stroke.color = argb(mix(GOLD, GOLD_LIGHT, 0.25f))
        stroke.strokeWidth = 3.6f
        canvas.drawCircle(872f, 392f, 17f, stroke)
        canvas.restore()
        labelBorder(canvas, intArrayOf(36, 38, 44), 3f)
    }

    // ---- 2. GOLD_REEL (Studio 52) ----

    private fun drawGoldShell(canvas: Canvas, style: CassetteStyle, body: IntArray) {
        bodyGradient(canvas, tint(body, 0.08f), shade(body, 0.72f), 194)
        // Slim ivory top label strip.
        labelBand(canvas, 0f, 194f, labelBackgroundRgb(style))
        labelBorder(canvas, intArrayOf(36, 38, 44), 3f)
        // Gold square badge with a diamond at the right end of the top strip.
        fill.shader = null
        fill.color = argb(GOLD)
        canvas.drawRoundRect(RectF(838f, 94f, 890f, 146f), 5f, 5f, fill)
        stroke.shader = null
        stroke.color = argb(GOLD_DARK)
        stroke.strokeWidth = 3f
        canvas.drawRoundRect(RectF(838f, 94f, 890f, 146f), 5f, 5f, stroke)
        fill.color = Color.rgb(72, 48, 16)
        canvas.drawPath(goldDiamond, fill)
        stroke.color = argb(GOLD_LIGHT)
        stroke.strokeWidth = 2.8f
        canvas.drawPath(goldDiamond, stroke)
    }

    private fun drawGoldSpool(canvas: Canvas, cx: Float, cy: Float, angleDeg: Float) {
        canvas.save()
        canvas.translate(cx, cy)
        canvas.rotate(angleDeg)
        // Brushed gold flange IN FRONT of the tape pack; the 3 sector cutouts are open.
        fill.shader = goldSpoolShader
        canvas.drawPath(goldFlangePath, fill)
        fill.shader = null
        // Metallic rim sheen.
        stroke.shader = null
        stroke.color = argb(GOLD_LIGHT, 180)
        stroke.strokeWidth = 6f
        canvas.drawCircle(0f, 0f, 104f, stroke)
        canvas.restore()
    }

    // ---- 3. SVEMA_VINTAGE ----

    private fun drawSvema(canvas: Canvas, style: CassetteStyle, body: IntArray) {
        bodyGradient(canvas, tint(body, 0.05f), shade(body, 0.8f), 255)
        // Moulded cross-grid texture along the outer frame border (outside the label).
        canvas.save()
        canvas.clipPath(shellPath)
        canvas.clipOutPath(labelPath)
        stroke.shader = null
        stroke.strokeWidth = 2f
        stroke.color = Color.argb(71, 0, 0, 0)
        var y = 4.5f
        while (y < 636f) { canvas.drawLine(0f, y, 978f, y, stroke); y += 9f }
        var x = 4.5f
        while (x < 978f) { canvas.drawLine(x, 0f, x, 636f, stroke); x += 9f }
        canvas.restore()

        val h = style.hash
        val terra = if (h == null) intArrayOf(176, 78, 50) else mix(intArrayOf(176, 78, 50), hsv(CassettePalette.labelHue(h), 0.70f, 0.76f), 0.82f)
        labelBand(canvas, 214f, 640f, CREAM)
        labelBand(canvas, 0f, 214f, terra)
        // Cream writing panel behind the track title / artist lines.
        canvas.save()
        canvas.clipPath(labelPath)
        fill.shader = null
        fill.color = argb(CREAM)
        canvas.drawPath(svemaPanel, fill)
        fill.color = Color.rgb(250, 248, 240)
        canvas.drawRect(60f, 216f, 920f, 221f, fill)
        canvas.drawRect(60f, 226f, 920f, 229f, fill)
        // Scale ticks under the narrow window.
        fill.color = Color.rgb(60, 50, 44)
        for (tx in floatArrayOf(404f, 446f, 489f, 532f, 574f)) canvas.drawRect(tx - 1f, 342f, tx + 1f, 349f, fill)
        // Circled side badge on the right.
        stroke.shader = null
        stroke.color = Color.rgb(50, 70, 150)
        stroke.strokeWidth = 4f
        canvas.drawCircle(856f, 330f, 20f, stroke)
        // Tilted white corner date sticker.
        canvas.save()
        canvas.rotate(-8.02f, 846f, 404f)
        fill.color = Color.rgb(252, 250, 244)
        canvas.drawPath(svemaSticker, fill)
        stroke.color = Color.rgb(170, 160, 140)
        stroke.strokeWidth = 2f
        canvas.drawPath(svemaSticker, stroke)
        canvas.restore()
        canvas.restore()
        labelBorder(canvas, intArrayOf(20, 20, 22), 4f)
        // Dark rim around the narrow window.
        stroke.shader = null
        stroke.color = Color.rgb(16, 16, 18)
        stroke.strokeWidth = 8f
        canvas.drawRoundRect(RectF(392f - 5f, 236f - 5f, 586f + 5f, 338f + 5f), 11f, 11f, stroke)
    }

    // ---- 4. TRICOLOR_C60 ----

    private fun drawTricolor(canvas: Canvas, style: CassetteStyle, body: IntArray) {
        bodyGradient(canvas, tint(body, 0.06f), shade(body, 0.9f), 255)
        canvas.save()
        canvas.clipPath(shellPath)
        stroke.shader = null
        stroke.color = Color.argb(153, 255, 255, 255)
        stroke.strokeWidth = 6f
        canvas.drawPath(CassetteVector.topBevelPath, stroke)
        canvas.restore()

        val h = style.hash
        val yellow = if (h == null) intArrayOf(240, 200, 40) else mix(intArrayOf(240, 200, 40), hsv(CassettePalette.labelHue(h), 0.78f, 0.94f), 0.74f)
        val red = if (h == null) intArrayOf(196, 36, 44) else mix(intArrayOf(196, 36, 44), hsv(CassettePalette.labelHue(h) + 28f, 0.80f, 0.76f), 0.74f)
        labelBand(canvas, 0f, 640f, intArrayOf(246, 243, 232))
        labelBand(canvas, 190f, 199f, yellow)
        labelBand(canvas, 199f, 208f, red)
        labelBand(canvas, 208f, 215f, intArrayOf(252, 252, 250))
        labelBand(canvas, 215f, 216.5f, intArrayOf(90, 86, 80), 153)
        // Thick rings around both reel openings, same accent as the upper stripe under the label.
        canvas.save()
        canvas.clipPath(labelPath)
        stroke.shader = null
        stroke.color = argb(yellow)
        stroke.strokeWidth = TRICOLOR_REEL_RING_W
        canvas.drawCircle(LX, LY, TRICOLOR_REEL_RING_R, stroke)
        canvas.drawCircle(RX, RY, TRICOLOR_REEL_RING_R, stroke)
        // Concentric red-ring target square badge, lower-left of the label.
        fill.shader = null
        fill.color = Color.rgb(250, 248, 240)
        canvas.drawRoundRect(RectF(92f, 372f, 146f, 424f), 3f, 3f, fill)
        stroke.color = argb(red)
        stroke.strokeWidth = 4f
        canvas.drawRoundRect(RectF(92f, 372f, 146f, 424f), 3f, 3f, stroke)
        stroke.strokeWidth = 5.2f
        canvas.drawCircle(119f, 398f, 19f, stroke)
        stroke.strokeWidth = 4.4f
        canvas.drawCircle(119f, 398f, 11f, stroke)
        fill.color = argb(red)
        canvas.drawCircle(119f, 398f, 4.5f, fill)
        canvas.restore()
        labelBorder(canvas, intArrayOf(120, 116, 106), 3.5f)
    }

    // ---- 5. CHROME_CHEVRON ----

    private fun drawChrome(canvas: Canvas, style: CassetteStyle, body: IntArray) {
        // Anodized metallic body with a vertical metallic sheen.
        val top = tint(body, 0.08f)
        val bot = shade(body, 0.62f)
        val cols = IntArray(9)
        val stops = FloatArray(9)
        for (i in 0..8) {
            val t = i / 8f
            val sheen = 0.92f + 0.28f * max(0f, 1f - abs((t - 0.22f) / 0.28f))
            cols[i] = argb(shade(mix(top, bot, t), sheen))
            stops[i] = t
        }
        fill.shader = vGrad(0f, LH, cols, stops)
        canvas.drawPath(shellPath, fill)
        fill.shader = null
        canvas.save()
        canvas.clipPath(shellPath)
        stroke.shader = null
        stroke.strokeWidth = 1.2f
        stroke.color = Color.argb(8, 220, 224, 232)
        var y = 8f
        while (y < 630f) { canvas.drawLine(10f, y, 968f, y, stroke); y += 2.73f }
        canvas.restore()

        // Slim light top label strip only, above the reels.
        labelBand(canvas, 64f, 186f, labelBackgroundRgb(style))
        canvas.save()
        canvas.clipPath(labelPath)
        fill.color = argb(GOLD, 217)
        canvas.drawRect(60f, 184.4f, 920f, 187.6f, fill)
        canvas.restore()

        // Recessed dark central window between the reels.
        fill.color = Color.argb(235, 16, 17, 20)
        canvas.drawPath(chromeWindow, fill)
        stroke.shader = null
        stroke.color = Color.argb(230, 78, 80, 88)
        stroke.strokeWidth = 4.8f
        canvas.drawPath(chromeWindow, stroke)

        // Thick brushed-gold rings around both reels, on the dark gunmetal.
        for ((cx, cy) in listOf(CassetteModel.REEL_LEFT, CassetteModel.REEL_RIGHT)) {
            stroke.shader = SweepGradient(cx, cy, intArrayOf(argb(GOLD_DARK), argb(GOLD_LIGHT), argb(GOLD), argb(GOLD_LIGHT), argb(GOLD_DARK)), null)
            stroke.strokeWidth = 13f
            canvas.drawCircle(cx, cy, 68f, stroke)
            stroke.shader = null
            stroke.color = argb(GOLD_DARK, 180)
            stroke.strokeWidth = 2.2f
            canvas.drawCircle(cx, cy, 60f, stroke)
        }

        // Recessed molded groove under the reels: dark shadow lip, then a lighter catchlight.
        fill.shader = null
        fill.color = argb(shade(body, 0.42f))
        canvas.drawRect(118f, 404.25f, 860f, 406.55f, fill)
        fill.color = argb(tint(body, 0.22f))
        canvas.drawRect(118f, 406.8f, 860f, 408.8f, fill)
    }

    // ---- 6. OVAL_WINDOW ----

    private fun drawOval(canvas: Canvas, style: CassetteStyle, body: IntArray) {
        bodyGradient(canvas, tint(body, 0.08f), shade(body, 0.78f), 255)
        canvas.save()
        canvas.clipPath(shellPath)
        stroke.shader = null
        stroke.color = Color.argb(89, 220, 226, 234)
        stroke.strokeWidth = 6f
        canvas.drawPath(CassetteVector.topBevelPath, stroke)
        canvas.restore()

        labelBand(canvas, 0f, 640f, mix(intArrayOf(40, 46, 56), body, 0.5f))
        // Crisp white top label strip.
        labelBand(canvas, 0f, 196f, labelBackgroundRgb(style))
        // Light lower band.
        labelBand(canvas, 376f, 640f, intArrayOf(222, 224, 226))
        labelBorder(canvas, intArrayOf(16, 18, 22), 3.5f)

        // Silver metallic capsule window frame spanning both reels.
        fill.shader = LinearGradient(
            0f, capsuleCy - CAPSULE_R - 24f, 0f, capsuleCy + CAPSULE_R + 24f,
            intArrayOf(
                Color.rgb(120, 124, 130), Color.rgb(226, 230, 234), Color.rgb(176, 180, 186),
                Color.rgb(236, 238, 242), Color.rgb(140, 144, 150),
            ),
            floatArrayOf(0f, 0.25f, 0.55f, 0.8f, 1f), Shader.TileMode.CLAMP,
        )
        canvas.drawPath(ovalSilverRim, fill)
        fill.shader = null
        // Dark inner recessed rim.
        stroke.shader = null
        stroke.color = Color.rgb(22, 24, 28)
        stroke.strokeWidth = 4.4f
        canvas.drawPath(ovalWindow, stroke)
        // Central tape gauge ticks.
        fill.color = Color.argb(230, 230, 232, 236)
        var k = 0
        while (k <= 6) {
            val tx = 472f + k * 6f
            val y0 = if (k % 3 == 0) 346f else 350f
            canvas.drawRect(tx - 0.9f, y0, tx + 0.9f, 358f, fill)
            k++
        }
    }

    // ---- 7. METAL_SUNBURST ----

    private fun drawMetal(canvas: Canvas, style: CassetteStyle, body: IntArray) {
        fill.shader = null
        fill.color = argb(body)
        canvas.drawPath(shellPath, fill)
        val h = style.hash
        var ray = mix(GOLD, tint(body, 0.28f), 0.32f)
        if (h != null) ray = mix(ray, hsv(CassettePalette.labelHue(h), 0.55f, 0.78f), 0.18f)

        canvas.save()
        canvas.clipPath(shellPath)
        sunburst(canvas, ray, 140)
        canvas.restore()

        labelBand(canvas, 0f, 640f, intArrayOf(26, 26, 28))
        labelBand(canvas, 0f, 196f, labelBackgroundRgb(style))
        labelBand(canvas, 376f, 640f, intArrayOf(236, 236, 232))
        labelBorder(canvas, intArrayOf(120, 100, 50), 3f)
        // Sunburst also across the dark middle band of the label, around both reels.
        canvas.save()
        canvas.clipPath(labelPath)
        canvas.clipRect(0f, 200f, 978f, 372f)
        sunburst(canvas, ray, 178)
        canvas.restore()

        stroke.shader = null
        stroke.color = argb(GOLD_DARK)
        stroke.strokeWidth = 4.4f
        canvas.drawRoundRect(RectF(384f - 3f, 240f - 3f, 594f + 3f, 334f + 3f), 13f, 13f, stroke)
    }

    /** 48 fine radial lines around both reels, fading from d=64 to d=150 (Windows sunburst). */
    private fun sunburst(canvas: Canvas, ray: IntArray, alpha: Int) {
        stroke.shader = null
        stroke.strokeWidth = 1.8f
        stroke.color = argb(ray, alpha)
        for ((cx, cy) in listOf(CassetteModel.REEL_LEFT, CassetteModel.REEL_RIGHT)) {
            for (k in 0 until 48) {
                val a = k * 7.5f * PI.toFloat() / 180f
                val c = cos(a); val s = sin(a)
                canvas.drawLine(cx + c * 66f, cy + s * 66f, cx + c * 148f, cy + s * 148f, stroke)
            }
        }
    }
}
