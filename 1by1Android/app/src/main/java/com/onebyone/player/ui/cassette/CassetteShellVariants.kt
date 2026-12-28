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
import android.graphics.Typeface
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.roundToInt
import kotlin.math.sin

/**
 * Pure-vector renderers for the seven additional cassette shell models (see [CassetteShellStyle]).
 *
 * All models share the classic cassette's outer silhouette ([CassetteVector.outerShellPath]), reel
 * centres, hollow reel spindle holes, hub (reel) geometry and bottom trapezoid, so every model has
 * exactly the same size and outline. Everything is drawn in the 978x636 source coordinate space with
 * cached [Path] / [Shader] objects: no allocations happen per animation frame.
 */
internal object CassetteShellVariants {
    private val LX = CassetteModel.REEL_LEFT.first; private val LY = CassetteModel.REEL_LEFT.second
    private val RX = CassetteModel.REEL_RIGHT.first; private val RY = CassetteModel.REEL_RIGHT.second

    private val GOLD = intArrayOf(214, 176, 92)
    private val GOLD_LIGHT = intArrayOf(246, 224, 160)
    private val GOLD_DARK = intArrayOf(150, 112, 44)
    private val DARK_INK = intArrayOf(30, 27, 46)
    private val LIGHT_INK = intArrayOf(244, 241, 230)

    // ---- paints (reused; all cassette drawing is serialised on the UI thread / one notification worker) ----
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeJoin = Paint.Join.ROUND
        strokeCap = Paint.Cap.ROUND
    }
    private val text = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textAlign = Paint.Align.CENTER
        typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
    }
    private val spoolPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val tapeShadePaint = Paint(Paint.ANTI_ALIAS_FLAG)

    private fun argb(rgb: IntArray, alpha: Int = 255) = CassetteVector.argb(rgb, alpha)
    private fun shade(rgb: IntArray, k: Float) = CassetteVector.shade(rgb, k)
    private fun tint(rgb: IntArray, t: Float) = CassetteVector.tint(rgb, t)
    private fun mix(a: IntArray, b: IntArray, t: Float) = IntArray(3) { (a[it] + (b[it] - a[it]) * t).roundToInt().coerceIn(0, 255) }

    private fun vGrad(y0: Float, y1: Float, colors: IntArray, stops: FloatArray? = null) =
        LinearGradient(0f, y0, 0f, y1, colors, stops, Shader.TileMode.CLAMP)

    // ---- cached geometry ----

    private fun roundRect(l: Float, t: Float, r: Float, b: Float, rad: Float) = Path().apply {
        addRoundRect(RectF(l, t, r, b), rad, rad, Path.Direction.CW)
    }

    private fun circle(cx: Float, cy: Float, r: Float) = Path().apply { addCircle(cx, cy, r, Path.Direction.CW) }

    private val shellPath: Path get() = CassetteVector.outerShellPath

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

    /** Classic central cavity (CLEAR_SMOKE, TRICOLOR_C60, CHROME_CHEVRON). */
    private val classicWindow: Path get() = CassetteVector.cavityPath
    private val classicOpenings: Path by lazy { openings(classicWindow) }

    /** SVEMA: narrow central tape window with rounded ends. */

    private val svemaWindow: Path by lazy { roundRect(392f, 240f, 586f, 334f, 22f) }
    private val svemaOpenings: Path by lazy { openings(svemaWindow) }

    /** Accent ring around each TricolorC60 reel opening: 12 units thick, just outside the dark reel rim (~58). */
    private const val TRICOLOR_REEL_RING_W = 12f
    private const val TRICOLOR_REEL_RING_R = 64.5f

    /** METAL_SUNBURST: minimal narrow centre window. */
    private val metalWindow: Path by lazy { roundRect(404f, 262f, 574f, 312f, 6f) }
    private val metalOpenings: Path by lazy { openings(metalWindow) }

    /** OVAL_WINDOW: smooth capsule / stadium (sausage) spanning both reels (v1.0.23): straight top and
     *  bottom edges joined by full semicircular ends centred on the two reels. */
    private val ovalWindow: Path by lazy {
        Path().apply {
            addRoundRect(RectF(197.5f, 197f, 780.5f, 377f), 90f, 90f, Path.Direction.CW)
        }
    }
    private val ovalOpenings: Path by lazy { openings(ovalWindow) }

    /** GOLD_REEL: the reels sit in open circular windows (gold spool outer radius). */
    const val GOLD_SPOOL_R = 118f
    private val goldWindows: Path by lazy {
        Path().apply {
            addCircle(LX, LY, GOLD_SPOOL_R + 4f, Path.Direction.CW)
            addCircle(RX, RY, GOLD_SPOOL_R + 4f, Path.Direction.CW)
        }
    }
    /**
     * GOLD_REEL punches only the reel spindle holes: the gold flanges are opaque and sit on the shell,
     * and the tape pack is drawn inside them (never a punched circular window or a centre window).
     */
    private val goldOpenings: Path by lazy { Path(reelHolesPath) }

    /** Inner edge of the GOLD_REEL tape pack (just outside the hub), matching Windows. */
    const val GOLD_TAPE_R_MIN = 56f
    /** Full natural winding radius cap so a full pack stays inside the smoky window (Windows: 170). */
    const val GOLD_TAPE_R_MAX = 170f

    /** Smoky window area of GOLD_REEL that the tape and gold flanges may occupy: strictly below the
     *  top label strip and above the bottom trapezoid, inside the outer frame (same as Windows). */
    const val GOLD_WINDOW_TOP = 172f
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
            val groove = 0.5f + 0.5f * kotlin.math.sin(d * 0.62f)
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

    /** Brushed-gold flange with its 3 trapezoidal sector cutouts subtracted, so the cutouts are open. */
    private val goldFlangePath: Path by lazy {
        val disk = Path().apply { addCircle(0f, 0f, GOLD_SPOOL_R, Path.Direction.CW) }
        val cuts = Path()
        val m = Matrix()
        for (k in 0 until 3) {
            m.setRotate(k * 120f + 30f)
            cuts.addPath(goldSector, m)
        }
        Path().apply {
            if (!op(disk, cuts, Path.Op.DIFFERENCE)) set(disk)
        }
    }

    // Top label plates (kept inside the classic label area so the title / artist overlay stays aligned).
    private val topStripSlim: Path by lazy { roundRect(70f, 62f, 908f, 172f, 10f) }
    private val topStripClear: Path by lazy { roundRect(70f, 60f, 908f, 176f, 12f) }
    private val svemaLabel: Path by lazy { roundRect(92f, 62f, 886f, 206f, 8f) }
    private val tricolorLabel: Path by lazy { roundRect(72f, 60f, 906f, 204f, 12f) }
    private val ovalLabel: Path by lazy { roundRect(70f, 60f, 908f, 176f, 8f) }
    private val chromeLabel: Path by lazy { roundRect(64f, 50f, 914f, 180f, 8f) }
    private val metalBottomStrip: Path by lazy { roundRect(64f, 470f, 914f, 592f, 6f) }

    /** CHROME_CHEVRON: angled gold trapezoid chevron framing the bottom. */
    private val chevronOuter: Path by lazy {
        Path().apply {
            moveTo(118f, 438f); lineTo(214f, 438f); lineTo(160f, 612f); lineTo(64f, 612f); close()
            moveTo(860f, 438f); lineTo(764f, 438f); lineTo(818f, 612f); lineTo(914f, 612f); close()
            addRect(64f, 596f, 914f, 614f, Path.Direction.CW)
        }
    }

    /** SVEMA tilted 1987 corner sticker. */
    private val svemaSticker: Path by lazy { roundRect(792f, 150f, 884f, 200f, 4f) }

    /** One dark trapezoidal sector cutout of the gold open-reel spool (pointing +x). */
    private val goldSector: Path by lazy {
        Path().apply {
            moveTo(66f, -15f)
            lineTo(104f, -31f)
            lineTo(104f, 31f)
            lineTo(66f, 15f)
            close()
        }
    }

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

    /**
     * Outer shell border colour per model (v1.0.17): deep dark edges instead of bright light-gray rims,
     * matching the Windows build. Light TRICOLOR_C60 keeps a refined darker warm-gray edge.
     */
    fun outerBorderRgb(model: CassetteShellStyle): IntArray = when (model) {
        CassetteShellStyle.TRICOLOR_C60 -> intArrayOf(92, 88, 80)
        CassetteShellStyle.CHROME_CHEVRON, CassetteShellStyle.CLEAR_SMOKE, CassetteShellStyle.GOLD_REEL -> intArrayOf(34, 37, 44)
        else -> intArrayOf(8, 8, 10)
    }

    // ---- label ink (for the Compose / notification title overlay) ----

    /** Body colour of a non-classic model: strongly driven by the track's hash-derived shell colour (v1.0.22). */
    fun bodyRgb(style: CassetteShellStyle, shellIndex: Int): IntArray {
        val shell = CassetteVector.shellBaseRgb(shellIndex)
        return when (style) {
            CassetteShellStyle.CLEAR_SMOKE -> mix(shade(shell, 0.72f), shell, 0.85f)
            CassetteShellStyle.GOLD_REEL -> mix(shade(shell, 0.62f), shell, 0.85f)
            CassetteShellStyle.SVEMA_VINTAGE -> mix(shade(shell, 0.55f), shell, 0.85f)
            CassetteShellStyle.TRICOLOR_C60 -> mix(tint(shell, 0.45f), shell, 0.80f)
            CassetteShellStyle.CHROME_CHEVRON -> mix(shade(shell, 0.70f), shell, 0.85f)
            CassetteShellStyle.OVAL_WINDOW -> mix(shade(shell, 0.72f), shell, 0.85f)
            CassetteShellStyle.METAL_SUNBURST -> mix(shade(shell, 0.32f), shell, 0.70f)
            CassetteShellStyle.CLASSIC -> shell
        }
    }

    /** Svema rust band / accents, hue-shifted towards the track's label accent. */
    private fun svemaRust(style: CassetteStyle): IntArray = mix(intArrayOf(166, 70, 52), CassetteVector.lowerLabelRgb(style.hash), 0.75f)

    /** Background colour behind the track title text for [style] (used to pick a contrasting ink). */
    fun labelBackgroundRgb(style: CassetteStyle): IntArray = when (style.shellStyle) {
        CassetteShellStyle.CLASSIC -> CassetteVector.upperLabelRgb(style.hash)
        CassetteShellStyle.CLEAR_SMOKE -> mix(intArrayOf(232, 230, 222), CassetteVector.upperLabelRgb(style.hash), 0.60f)
        CassetteShellStyle.GOLD_REEL -> mix(intArrayOf(244, 240, 226), CassetteVector.upperLabelRgb(style.hash), 0.55f)
        CassetteShellStyle.SVEMA_VINTAGE -> svemaRust(style)
        CassetteShellStyle.TRICOLOR_C60 -> mix(intArrayOf(236, 232, 220), CassetteVector.upperLabelRgb(style.hash), 0.55f)
        CassetteShellStyle.CHROME_CHEVRON -> mix(intArrayOf(238, 234, 222), CassetteVector.upperLabelRgb(style.hash), 0.50f)
        CassetteShellStyle.OVAL_WINDOW -> mix(intArrayOf(246, 245, 240), CassetteVector.upperLabelRgb(style.hash), 0.50f)
        CassetteShellStyle.METAL_SUNBURST -> mix(intArrayOf(246, 245, 240), CassetteVector.upperLabelRgb(style.hash), 0.40f)
    }

    /** Title / artist ink with guaranteed contrast against the model's label background. */
    fun labelInkRgb(style: CassetteStyle): IntArray {
        val bg = labelBackgroundRgb(style)
        val lum = CassetteVector.luminance(bg)
        return if (style.shellStyle == CassetteShellStyle.SVEMA_VINTAGE || lum < 140f) LIGHT_INK else DARK_INK
    }

    // ---- entry point ----

    fun draw(canvas: Canvas, style: CassetteStyle, progress: Float, angleDeg: Float, shadow: Boolean) {
        val model = style.shellStyle
        val window: Path
        val openings: Path
        when (model) {
            CassetteShellStyle.SVEMA_VINTAGE -> { window = svemaWindow; openings = svemaOpenings }
            CassetteShellStyle.METAL_SUNBURST -> { window = metalWindow; openings = metalOpenings }
            CassetteShellStyle.OVAL_WINDOW -> { window = ovalWindow; openings = ovalOpenings }
            CassetteShellStyle.GOLD_REEL -> { window = goldWindows; openings = goldOpenings }
            else -> { window = classicWindow; openings = classicOpenings }
        }
        val body = bodyRgb(model, style.shellIndex)
        val border = shade(body, 0.40f)

        // Punch the reel spindle holes (and the model's window) out of the shell and its shadow, so the
        // spindle centres stay fully transparent on every model.
        canvas.save()
        canvas.clipOutPath(openings)
        if (shadow) CassetteVector.drawShadow(canvas)

        // Translucent shells: the wound magnetic tape glows through the body.
        // Only CLEAR_SMOKE lets the large tape packs glow through the translucent body. On GOLD_REEL the
        // tape lives inside the gold flanges only.
        if (model == CassetteShellStyle.CLEAR_SMOKE) {
            canvas.save()
            canvas.clipPath(shellPath)
            drawSpools(canvas, progress, style.tapeIndex, 235)
            canvas.restore()
        }

        when (model) {
            CassetteShellStyle.CLEAR_SMOKE -> drawClearSmoke(canvas, style, body, border)
            CassetteShellStyle.GOLD_REEL -> drawGoldShell(canvas, style, body, border)
            CassetteShellStyle.SVEMA_VINTAGE -> drawSvema(canvas, style, body, border)
            CassetteShellStyle.TRICOLOR_C60 -> drawTricolor(canvas, style, body, border)
            CassetteShellStyle.CHROME_CHEVRON -> drawChrome(canvas, style, body, border)
            CassetteShellStyle.OVAL_WINDOW -> drawOval(canvas, style, body, border)
            CassetteShellStyle.METAL_SUNBURST -> drawMetal(canvas, style, body, border)
            CassetteShellStyle.CLASSIC -> {}
        }
        canvas.restore() // end of the openings clip-out

        // Tape visible through the model's window (never inside the reel holes).
        if (model == CassetteShellStyle.GOLD_REEL) {
            // Magnetic tape packs BEHIND the gold flanges, clamped inside the flange radius.
            canvas.save()
            canvas.clipOutPath(reelHolesPath)
            canvas.clipPath(goldWindowClip)
            drawGoldTape(canvas, progress)
            canvas.restore()
        } else run {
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
            // Gold flanges never overlap the top label strip.
            canvas.clipPath(goldWindowClip)
            drawGoldSpool(canvas, LX, LY, angleDeg)
            drawGoldSpool(canvas, RX, RY, angleDeg)
            canvas.restore()
        }

        CassetteVector.currentHubRgb = CassetteVector.hubRgb(style.hash)
        CassetteVector.drawReelForStyle(canvas, CassetteModel.REEL_LEFT, angleDeg)
        CassetteVector.drawReelForStyle(canvas, CassetteModel.REEL_RIGHT, angleDeg)

        // Soft cast drop shadow under the top label strip, falling on the tape and reels tucked below it.
        drawLabelCastShadow(canvas, model)

        // Reel rims + window outline + outer border, drawn after the clip-out so they stay intact.
        stroke.shader = null
        stroke.color = argb(if (model == CassetteShellStyle.GOLD_REEL) GOLD_DARK else border)
        stroke.strokeWidth = 7f
        canvas.drawCircle(LX, LY, CassetteVector.REEL_HOLE_R + 2f, stroke)
        canvas.drawCircle(RX, RY, CassetteVector.REEL_HOLE_R + 2f, stroke)
        stroke.strokeWidth = 6f
        when (model) {
            CassetteShellStyle.SVEMA_VINTAGE -> canvas.drawRoundRect(RectF(390f, 238f, 588f, 336f), 23f, 23f, stroke)
            CassetteShellStyle.METAL_SUNBURST -> {
                stroke.color = argb(GOLD_DARK)
                canvas.drawRoundRect(RectF(402f, 260f, 576f, 314f), 7f, 7f, stroke)
            }
            CassetteShellStyle.OVAL_WINDOW -> {
                stroke.color = Color.rgb(214, 216, 222)
                stroke.strokeWidth = 9f
                canvas.drawPath(ovalWindow, stroke)
            }
            CassetteShellStyle.GOLD_REEL -> {}
            else -> canvas.drawRoundRect(
                RectF(CassetteVector.CAVITY[0] - 2f, CassetteVector.CAVITY[1] - 2f, CassetteVector.CAVITY[2] + 2f, CassetteVector.CAVITY[3] + 2f),
                5f, 5f, stroke,
            )
        }
        // CLASSIC-style 3D molded rim (v1.0.18), adapted to each shell's palette:
        // dark-tinted outer stroke + tactile inner top-left catchlight + bottom-right shadow bevel step.
        canvas.save()
        canvas.clipPath(shellPath)
        stroke.shader = null
        stroke.color = argb(CassetteVector.tint(body, 0.22f), 224)
        stroke.strokeWidth = 6.0f
        canvas.drawPath(CassetteVector.topBevelPath, stroke)
        stroke.color = argb(CassetteVector.shade(body, 0.55f), 190)
        stroke.strokeWidth = 5.0f
        canvas.drawPath(bottomRightBevelPath, stroke)
        canvas.restore()
        stroke.shader = null
        stroke.color = argb(CassetteVector.shade(body, 0.42f))
        stroke.strokeWidth = CassetteVector.SHELL_BORDER
        canvas.drawPath(shellPath, stroke)

        // Same 3D molded top-left catchlight on the raised bottom trapezoid (v1.0.19).
        drawTrapezoidCatchlight(canvas, model, body)
    }

    /** Bottom edge (source y) and horizontal span of the top label strip for models that have one. */
    private fun topLabelStripBounds(model: CassetteShellStyle): Triple<Float, Float, Float>? = when (model) {
        CassetteShellStyle.GOLD_REEL -> Triple(172f, 70f, 908f)
        CassetteShellStyle.CLEAR_SMOKE -> Triple(176f, 70f, 908f)
        CassetteShellStyle.OVAL_WINDOW -> Triple(176f, 70f, 908f)
        CassetteShellStyle.CHROME_CHEVRON -> Triple(180f, 64f, 914f)
        else -> null
    }

    private const val LABEL_SHADOW_H = 15f

    private fun drawLabelCastShadow(canvas: Canvas, model: CassetteShellStyle) {
        val (bottom, left, right) = topLabelStripBounds(model) ?: return
        canvas.save()
        canvas.clipPath(shellPath)
        canvas.clipOutPath(reelHolesPath)
        fill.shader = LinearGradient(
            0f, bottom, 0f, bottom + LABEL_SHADOW_H,
            Color.argb(115, 0, 0, 0), Color.argb(0, 0, 0, 0), Shader.TileMode.CLAMP,
        )
        canvas.drawRect(left - 4f, bottom, right + 4f, bottom + LABEL_SHADOW_H, fill)
        fill.shader = null
        // Subtle contact shadow right at the label's lower border.
        fill.color = Color.argb(70, 0, 0, 0)
        canvas.drawRect(left - 2f, bottom, right + 2f, bottom + 1.6f, fill)
        canvas.restore()
    }

    /** Crisp lighter top & left specular edge inside the bottom trapezoid, tinted from the shell colour. */
    private fun drawTrapezoidCatchlight(canvas: Canvas, model: CassetteShellStyle, body: IntArray) {
        canvas.save()
        canvas.clipPath(CassetteVector.trapezoidPath)
        // METAL_SUNBURST: its bottom label strip covers the trapezoid top; keep the catchlight off the label.
        if (model == CassetteShellStyle.METAL_SUNBURST) canvas.clipOutPath(metalBottomStrip)
        stroke.shader = null
        // Same shell-tinted top-left catchlight on every model, CHROME_CHEVRON included (no gold).
        stroke.color = argb(CassetteVector.tint(body, 0.34f), 225)
        stroke.strokeWidth = 4.5f
        canvas.drawPath(CassetteVector.trapezoidInnerHighlightPath, stroke)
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

    private fun screws(canvas: Canvas, border: IntArray) {
        for ((sx, sy) in CassetteVector.SCREWS) CassetteVector.drawScrewForStyle(canvas, sx, sy, border)
    }

    private fun trapezoid(canvas: Canvas, base: IntArray, border: IntArray) = CassetteVector.drawTrapezoidForStyle(canvas, base, border)

    private fun drawText(canvas: Canvas, s: String, x: Float, y: Float, size: Float, color: Int, align: Paint.Align = Paint.Align.CENTER) {
        text.shader = null
        text.style = Paint.Style.FILL
        text.color = color
        text.textSize = size
        text.textAlign = align
        canvas.drawText(s, x, y, text)
    }

    private fun circledLetter(canvas: Canvas, s: String, cx: Float, cy: Float, r: Float, color: Int) {
        stroke.shader = null
        stroke.color = color
        stroke.strokeWidth = 3f
        canvas.drawCircle(cx, cy, r, stroke)
        drawText(canvas, s, cx, cy + r * 0.42f, r * 1.25f, color)
    }

    private fun plate(canvas: Canvas, path: Path, top: IntArray, bottom: IntArray, y0: Float, y1: Float, alpha: Int = 255) {
        fill.shader = vGrad(y0, y1, intArrayOf(argb(top, alpha), argb(bottom, alpha)))
        canvas.drawPath(path, fill)
        fill.shader = null
    }

    // ---- 1. CLEAR_SMOKE (TDK D-60) ----

    private fun drawClearSmoke(canvas: Canvas, style: CassetteStyle, body: IntArray, border: IntArray) {
        // Smoky translucent polycarbonate.
        fill.shader = vGrad(
            CassetteVector.SHELL_T, CassetteVector.SHELL_B,
            intArrayOf(argb(tint(body, 0.18f), 150), argb(body, 138), argb(shade(body, 0.78f), 165)),
        )
        canvas.drawPath(shellPath, fill)
        fill.shader = null

        canvas.save()
        canvas.clipPath(shellPath)
        // Inner structural ribs.
        stroke.shader = null
        stroke.color = argb(tint(body, 0.55f), 90)
        stroke.strokeWidth = 3f
        for (i in 0 until 5) {
            val x = 120f + i * 26f
            canvas.drawLine(x, 440f, x - 14f, 604f, stroke)
            canvas.drawLine(978f - x, 440f, 978f - x + 14f, 604f, stroke)
        }
        stroke.color = argb(shade(body, 0.55f), 80)
        canvas.drawRoundRect(RectF(30f, 28f, 948f, 606f), 26f, 26f, stroke)
        canvas.drawLine(40f, 190f, 938f, 190f, stroke)
        // Edge specular bevels.
        stroke.color = Color.argb(150, 255, 255, 255)
        stroke.strokeWidth = 4f
        canvas.drawPath(CassetteVector.topBevelPath, stroke)
        canvas.restore()

        // Clean top label strip (slightly translucent).
        val lab = labelBackgroundRgb(style)
        plate(canvas, topStripClear, tint(lab, 0.10f), lab, 60f, 176f, 232)
        stroke.color = argb(border, 200)
        stroke.strokeWidth = 4f
        canvas.drawPath(topStripClear, stroke)

        // Gold accents: D-60 and circled A.
        val gold = argb(GOLD_LIGHT)
        drawText(canvas, "D-60", 846f, 200f, 24f, gold)
        circledLetter(canvas, "A", 124f, 196f, 15f, gold)

        // Central window housing (smoky, translucent).
        fill.color = argb(shade(body, 0.85f), 120)
        canvas.drawPath(CassetteVector.windowFramePath, fill)
        stroke.color = argb(border, 210)
        stroke.strokeWidth = 6f
        canvas.drawPath(CassetteVector.windowFramePath, stroke)

        trapezoid(canvas, shade(body, 0.9f), border)
        screws(canvas, border)
    }

    // ---- 2. GOLD_REEL (Studio 52) ----

    private fun drawGoldShell(canvas: Canvas, style: CassetteStyle, body: IntArray, border: IntArray) {
        fill.shader = vGrad(
            CassetteVector.SHELL_T, CassetteVector.SHELL_B,
            intArrayOf(argb(tint(body, 0.12f), 200), argb(body, 196), argb(shade(body, 0.75f), 215)),
        )
        canvas.drawPath(shellPath, fill)
        fill.shader = null
        canvas.save()
        canvas.clipPath(shellPath)
        stroke.shader = null
        stroke.color = Color.argb(90, 255, 255, 255)
        stroke.strokeWidth = 4f
        canvas.drawPath(CassetteVector.topBevelPath, stroke)
        // Moulded corner gussets.
        stroke.color = argb(tint(body, 0.35f), 110)
        stroke.strokeWidth = 3f
        canvas.drawLine(30f, 470f, 120f, 440f, stroke)
        canvas.drawLine(948f, 470f, 858f, 440f, stroke)
        canvas.restore()

        // Slim ivory top label strip with gold A badge.
        val lab = labelBackgroundRgb(style)
        plate(canvas, topStripSlim, tint(lab, 0.08f), lab, 62f, 172f)
        stroke.color = argb(GOLD_DARK)
        stroke.strokeWidth = 3.5f
        canvas.drawPath(topStripSlim, stroke)
        fill.color = argb(GOLD)
        canvas.drawRoundRect(RectF(84f, 76f, 124f, 116f), 4f, 4f, fill)
        drawText(canvas, "A", 104f, 107f, 30f, Color.rgb(40, 32, 20))
        drawText(canvas, "NR", 866f, 104f, 20f, argb(GOLD_DARK))

        trapezoid(canvas, shade(body, 0.92f), border)
        screws(canvas, border)
    }

    private fun drawGoldSpool(canvas: Canvas, cx: Float, cy: Float, angleDeg: Float) {
        canvas.save()
        canvas.translate(cx, cy)
        canvas.rotate(angleDeg)
        // Brushed gold flange IN FRONT of the tape pack; the 3 sector cutouts are open, so the tape
        // wound behind the flange shows (and grows / shrinks) through them.
        fill.shader = goldSpoolShader
        canvas.drawPath(goldFlangePath, fill)
        fill.shader = null
        // Thin dark edge around each open cutout for depth.
        stroke.shader = null
        stroke.color = Color.argb(150, 40, 30, 12)
        stroke.strokeWidth = 2f
        for (k in 0 until 3) {
            canvas.save()
            canvas.rotate(k * 120f + 30f)
            canvas.drawPath(goldSector, stroke)
            canvas.restore()
        }
        // Concentric brushed rings.
        stroke.shader = null
        stroke.strokeWidth = 1.6f
        stroke.color = Color.argb(46, 255, 244, 210)
        var r = 62f
        while (r < GOLD_SPOOL_R - 6f) {
            canvas.drawCircle(0f, 0f, r, stroke)
            r += 5f
        }
        // Metallic rim sheen and inner hub ring.
        stroke.color = argb(GOLD_LIGHT, 220)
        stroke.strokeWidth = 4f
        canvas.drawCircle(0f, 0f, GOLD_SPOOL_R - 3f, stroke)
        stroke.color = argb(GOLD_DARK)
        stroke.strokeWidth = 3f
        canvas.drawCircle(0f, 0f, GOLD_SPOOL_R, stroke)
        stroke.color = argb(shade(GOLD, 0.8f), 200)
        stroke.strokeWidth = 3f
        canvas.drawCircle(0f, 0f, 60f, stroke)
        canvas.restore()
    }

    // ---- 3. SVEMA_VINTAGE ----

    private fun drawSvema(canvas: Canvas, style: CassetteStyle, body: IntArray, border: IntArray) {
        fill.shader = vGrad(CassetteVector.SHELL_T, CassetteVector.SHELL_B, intArrayOf(argb(tint(body, 0.08f)), argb(body), argb(shade(body, 0.82f))))
        canvas.drawPath(shellPath, fill)
        fill.shader = null
        // Molded grid border texture.
        canvas.save()
        canvas.clipPath(shellPath)
        stroke.shader = null
        stroke.strokeWidth = 2f
        stroke.color = argb(tint(body, 0.22f), 70)
        var y = 14f
        while (y < 630f) { canvas.drawLine(8f, y, 970f, y, stroke); y += 9f }
        stroke.color = argb(shade(body, 0.6f), 90)
        var x = 12f
        while (x < 970f) { canvas.drawLine(x, 8f, x, 628f, stroke); x += 9f }
        canvas.restore()

        // Vintage label: rust top band (title area) + cream lower part, crisp white accent lines.
        val rust = svemaRust(style)
        val cream = intArrayOf(236, 228, 206)
        canvas.save()
        canvas.clipPath(svemaLabel)
        fill.color = argb(cream)
        canvas.drawPath(svemaLabel, fill)
        fill.shader = vGrad(62f, 170f, intArrayOf(argb(tint(rust, 0.08f)), argb(rust)))
        canvas.drawRect(80f, 56f, 900f, 170f, fill)
        fill.shader = null
        fill.color = Color.argb(235, 255, 255, 255)
        canvas.drawRect(92f, 66f, 886f, 70f, fill)
        canvas.drawRect(92f, 160f, 886f, 164f, fill)
        fill.color = argb(rust)
        canvas.drawRect(150f, 184f, 830f, 187f, fill)
        canvas.drawRect(150f, 196f, 830f, 199f, fill)
        canvas.restore()
        stroke.color = argb(border)
        stroke.strokeWidth = 4f
        canvas.drawPath(svemaLabel, stroke)

        // Narrow window housing.
        fill.color = Color.rgb(26, 24, 26)
        canvas.drawRoundRect(RectF(372f, 222f, 606f, 352f), 40f, 40f, fill)
        // Meter ticks 100 50 0.
        drawText(canvas, "100", 420f, 236f, 15f, Color.rgb(230, 226, 214))
        drawText(canvas, "50", 489f, 236f, 15f, Color.rgb(230, 226, 214))
        drawText(canvas, "0", 558f, 236f, 15f, Color.rgb(230, 226, 214))

        // Circled 1 side badge.
        fill.color = argb(cream)
        canvas.drawCircle(846f, 287f, 24f, fill)
        circledLetter(canvas, "1", 846f, 287f, 20f, argb(rust))

        // Tilted 1987 corner sticker.
        canvas.save()
        canvas.rotate(-8f, 838f, 175f)
        fill.color = Color.rgb(240, 236, 222)
        canvas.drawPath(svemaSticker, fill)
        stroke.color = argb(rust, 180)
        stroke.strokeWidth = 2f
        canvas.drawPath(svemaSticker, stroke)
        drawText(canvas, "1987", 838f, 184f, 24f, Color.rgb(120, 110, 100))
        canvas.restore()

        trapezoid(canvas, body, border)
        screws(canvas, border)
    }

    // ---- 4. TRICOLOR_C60 ----

    private fun drawTricolor(canvas: Canvas, style: CassetteStyle, body: IntArray, border: IntArray) {
        fill.shader = vGrad(CassetteVector.SHELL_T, CassetteVector.SHELL_B, intArrayOf(argb(tint(body, 0.10f)), argb(body), argb(shade(body, 0.90f))))
        canvas.drawPath(shellPath, fill)
        fill.shader = null

        val lab = labelBackgroundRgb(style)
        plate(canvas, tricolorLabel, tint(lab, 0.06f), lab, 60f, 204f)
        // Bold horizontal yellow-red-white tricolor band under the title area.
        canvas.save()
        canvas.clipPath(tricolorLabel)
        val stripe = mix(intArrayOf(240, 196, 40), CassetteVector.lowerLabelRgb(style.hash), 0.45f)
        fill.color = argb(stripe)
        canvas.drawRect(60f, 172f, 918f, 182f, fill)
        fill.color = argb(mix(intArrayOf(206, 44, 40), CassetteVector.lowerLabelRgb(style.hash), 0.35f))
        canvas.drawRect(60f, 182f, 918f, 193f, fill)
        fill.color = Color.rgb(250, 249, 244)
        canvas.drawRect(60f, 193f, 918f, 203f, fill)
        canvas.restore()
        stroke.color = argb(shade(body, 0.55f))
        stroke.strokeWidth = 4f
        canvas.drawPath(tricolorLabel, stroke)

        // Concentric red-ring target square badge, top-left.
        fill.color = Color.rgb(250, 248, 240)
        canvas.drawRect(84f, 70f, 122f, 108f, fill)
        stroke.color = Color.rgb(206, 44, 40)
        stroke.strokeWidth = 3f
        canvas.drawRect(84f, 70f, 122f, 108f, stroke)
        canvas.drawCircle(103f, 89f, 13f, stroke)
        fill.color = Color.rgb(206, 44, 40)
        canvas.drawCircle(103f, 89f, 6f, fill)

        // Bold C60 mark, top-right.
        drawText(canvas, "C60", 862f, 104f, 34f, Color.rgb(40, 36, 34))

        fill.color = argb(shade(body, 0.80f))
        canvas.drawPath(CassetteVector.windowFramePath, fill)

        // Thick rings around both reel openings, in the exact colour of the upper stripe under the label (v1.0.25).
        stroke.shader = null
        stroke.color = argb(stripe)
        stroke.strokeWidth = TRICOLOR_REEL_RING_W
        canvas.drawCircle(LX, LY, TRICOLOR_REEL_RING_R, stroke)
        canvas.drawCircle(RX, RY, TRICOLOR_REEL_RING_R, stroke)
        stroke.color = argb(shade(body, 0.55f))
        stroke.strokeWidth = 6f
        canvas.drawPath(CassetteVector.windowFramePath, stroke)

        trapezoid(canvas, shade(body, 0.92f), shade(body, 0.55f))
        screws(canvas, border)
    }

    // ---- 5. CHROME_CHEVRON (Chrome Maxima II) ----

    private fun drawChrome(canvas: Canvas, style: CassetteStyle, body: IntArray, border: IntArray) {
        // Brushed gunmetal.
        fill.shader = LinearGradient(
            CassetteVector.SHELL_L, 0f, CassetteVector.SHELL_R, 0f,
            intArrayOf(argb(shade(body, 0.85f)), argb(tint(body, 0.16f)), argb(body), argb(tint(body, 0.10f)), argb(shade(body, 0.80f))),
            floatArrayOf(0f, 0.25f, 0.5f, 0.75f, 1f), Shader.TileMode.CLAMP,
        )
        canvas.drawPath(shellPath, fill)
        fill.shader = null
        canvas.save()
        canvas.clipPath(shellPath)
        stroke.shader = null
        stroke.strokeWidth = 1.4f
        stroke.color = Color.argb(26, 255, 255, 255)
        var x = 16f
        while (x < 966f) { canvas.drawLine(x, 10f, x, 626f, stroke); x += 6f }
        canvas.restore()
        // Sleek slim ivory top label strip (title / artist / cover), entirely above the reels; the
        // reel / middle body stays brushed dark gunmetal.
        val chromeLab = labelBackgroundRgb(style)
        plate(canvas, chromeLabel, tint(chromeLab, 0.06f), shade(chromeLab, 0.95f), 50f, 180f)
        stroke.color = argb(GOLD_DARK)
        stroke.strokeWidth = 3.5f
        canvas.drawPath(chromeLabel, stroke)

        // 3D recessed molded groove below the reels (v1.0.22): dark recessed top line in the shell's
        // border tone immediately above a subtle lighter catchlight line, a concave channel in the shell.
        fill.shader = null
        fill.color = argb(shade(body, 0.42f))
        canvas.drawRect(64f, 404.0f, 914f, 407.0f, fill)
        fill.color = argb(tint(body, 0.22f), 224)
        canvas.drawRect(64f, 407.0f, 914f, 409.6f, fill)

        // Gold circular rings around both reels.
        stroke.shader = null
        for ((cx, cy) in listOf(CassetteModel.REEL_LEFT, CassetteModel.REEL_RIGHT)) {
            stroke.color = argb(GOLD)
            stroke.strokeWidth = 12f
            canvas.drawCircle(cx, cy, 82f, stroke)
            stroke.color = argb(GOLD_LIGHT, 200)
            stroke.strokeWidth = 2.5f
            canvas.drawCircle(cx, cy, 90f, stroke)
            stroke.color = argb(GOLD_DARK)
            canvas.drawCircle(cx, cy, 77f, stroke)
        }

        fill.color = argb(shade(body, 0.88f))
        canvas.drawPath(CassetteVector.windowFramePath, fill)
        stroke.color = argb(GOLD_DARK)
        stroke.strokeWidth = 5f
        canvas.drawPath(CassetteVector.windowFramePath, stroke)

        drawText(canvas, "CHROME II", 489f, 42f, 20f, argb(GOLD_LIGHT))

        // Bottom trapezoid stays dark brushed gunmetal like the body.
        trapezoid(canvas, shade(body, 0.95f), shade(body, 0.42f))
        // v1.0.21: no gold outline on the trapezoid. Its border is the same shell-matched dark molded
        // border as the cassette body (drawn by trapezoid above), and the shared 3D top-left catchlight
        // bevel is drawn later in drawTrapezoidCatchlight, exactly like the outer body rim.
        screws(canvas, border)
    }

    // ---- 6. OVAL_WINDOW (USI Silver Oval) ----

    private fun drawOval(canvas: Canvas, style: CassetteStyle, body: IntArray, border: IntArray) {
        fill.shader = vGrad(CassetteVector.SHELL_T, CassetteVector.SHELL_B, intArrayOf(argb(tint(body, 0.10f)), argb(body), argb(shade(body, 0.78f))))
        canvas.drawPath(shellPath, fill)
        fill.shader = null
        canvas.save()
        canvas.clipPath(shellPath)
        stroke.shader = null
        stroke.color = Color.argb(70, 255, 255, 255)
        stroke.strokeWidth = 4f
        canvas.drawPath(CassetteVector.topBevelPath, stroke)
        canvas.restore()

        // Crisp white top label strip.
        val lab = labelBackgroundRgb(style)
        plate(canvas, ovalLabel, tint(lab, 0.04f), shade(lab, 0.96f), 60f, 176f)
        stroke.color = argb(shade(body, 0.5f))
        stroke.strokeWidth = 3.5f
        canvas.drawPath(ovalLabel, stroke)

        // Silver metallic capsule rim behind the window outline.
        stroke.shader = LinearGradient(
            168f, 200f, 812f, 380f,
            intArrayOf(Color.rgb(150, 152, 160), Color.rgb(236, 238, 242), Color.rgb(170, 172, 180), Color.rgb(226, 228, 234), Color.rgb(140, 142, 150)),
            null, Shader.TileMode.CLAMP,
        )
        stroke.strokeWidth = 22f
        canvas.drawPath(ovalWindow, stroke)
        stroke.shader = null

        trapezoid(canvas, shade(body, 0.94f), border)
        screws(canvas, border)
    }

    // ---- 7. METAL_SUNBURST (Metal ES 90) ----

    private fun drawMetal(canvas: Canvas, style: CassetteStyle, body: IntArray, border: IntArray) {
        fill.shader = vGrad(CassetteVector.SHELL_T, CassetteVector.SHELL_B, intArrayOf(argb(tint(body, 0.08f)), argb(body), argb(shade(body, 0.8f))))
        canvas.drawPath(shellPath, fill)
        fill.shader = null

        // Fine metallic-gold radial sunburst rays around both reels.
        canvas.save()
        canvas.clipPath(shellPath)
        canvas.clipOutPath(reelHolesPath)
        stroke.shader = null
        stroke.strokeCap = Paint.Cap.BUTT
        for ((cx, cy) in listOf(CassetteModel.REEL_LEFT, CassetteModel.REEL_RIGHT)) {
            for (k in 0 until 72) {
                val a = k * 5f * PI.toFloat() / 180f
                val c = cos(a); val s = sin(a)
                stroke.color = if (k % 2 == 0) argb(GOLD, 200) else argb(GOLD_DARK, 150)
                stroke.strokeWidth = if (k % 2 == 0) 2.2f else 1.4f
                canvas.drawLine(cx + c * 66f, cy + s * 66f, cx + c * 150f, cy + s * 150f, stroke)
            }
            stroke.color = argb(GOLD_LIGHT, 210)
            stroke.strokeWidth = 2.5f
            canvas.drawCircle(cx, cy, 152f, stroke)
        }
        stroke.strokeCap = Paint.Cap.ROUND
        canvas.restore()

        // Gold 90 corner mark.
        drawText(canvas, "90", 884f, 62f, 30f, argb(GOLD_LIGHT))
        drawText(canvas, "METAL", 92f, 60f, 20f, argb(GOLD), Paint.Align.LEFT)

        trapezoid(canvas, shade(body, 1.1f), border)
        screws(canvas, border)

        // Clean white bottom label strip carrying the track title (above the trapezoid).
        fill.color = argb(labelBackgroundRgb(style))
        canvas.drawPath(metalBottomStrip, fill)
        stroke.color = argb(GOLD_DARK)
        stroke.strokeWidth = 3f
        canvas.drawPath(metalBottomStrip, stroke)
        fill.color = argb(GOLD)
        canvas.drawRect(64f, 470f, 914f, 475f, fill)
    }
}
