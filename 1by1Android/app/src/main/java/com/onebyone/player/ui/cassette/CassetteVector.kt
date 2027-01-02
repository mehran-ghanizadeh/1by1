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
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.roundToInt

/**
 * Pure vector cassette renderer in the logical 978 x 636 source coordinate space.
 *
 * Every contour (arched top edge, subtly tapered sides, protruding wide bottom trapezoid chin,
 * curved paper label, central window housing, 13 moulded trapezoid ribs, 4 recessed circular holes,
 * 4 delicate 45-degree corner screws, and delicate 6-tooth white reel with inner dark contour)
 * is traced directly via cubic Beziers from the original 1by1 cassette artwork (cassette_shell.png
 * and cassette_reel_left/right.png).
 *
 * Used both by the Compose cassette views (through the Compose canvas' native Canvas) and by
 * [CassetteNotificationArt] for the 512x512 notification / lockscreen artwork.
 */
object CassetteVector {
    /** Padding (source px) around the cassette that the soft shadow may extend into. */
    const val SHADOW_PAD = 56f
    private const val SHADOW_OFFSET_Y = 14f

    // ---- geometry (source px, traced directly from the original 978x636 artwork) ----
    const val SHELL_L = 6f; const val SHELL_T = 6f; const val SHELL_R = 972f; const val SHELL_B = 630f
    const val SHELL_RADIUS = 36f
    const val SHELL_BORDER = 9.5f

    val SCREWS = arrayOf(51f to 56.5f, 923f to 52.5f, 63f to 571f, 918.5f to 565.5f)
    const val SCREW_R = 12.0f
    private const val SCREW_BORDER = 6.2f

    const val LABEL_L = 68f; const val LABEL_T = 66f; const val LABEL_R = 912f; const val LABEL_B = 432f
    const val LABEL_RADIUS = 36f
    /** y where the cream writing strip ends and the coloured accent band begins. */
    const val LABEL_SPLIT_Y = 206f
    private const val LABEL_SPLIT_Y_LEFT = 208f
    private const val LABEL_SPLIT_Y_RIGHT = 204f

    const val WINFRAME_L = 205f; const val WINFRAME_T = 204f; const val WINFRAME_R = 774f; const val WINFRAME_B = 369f
    const val WINFRAME_RADIUS = 8f

    /**
     * Openings punched completely transparent through the shell (exactly like the Windows
     * `punch_dynamic`): two reel holes + the central cavity. The app background shows through
     * the reel spindle centres and through the empty part of the central window.
     */
    const val REEL_HOLE_R = 52.5f
    val CAVITY = floatArrayOf(366.5f, 234f, 611.5f, 340f)

    const val TRAP_TOP_Y = 452f
    const val TRAP_TOP_L = 214f; const val TRAP_TOP_R = 764f
    const val TRAP_BOT_Y = 626f
    const val TRAP_BOT_L = 166f; const val TRAP_BOT_R = 816f

    val CAPSTAN_HOLES = arrayOf(265.2f to 577.3f, 720.0f to 574.8f)
    const val CAPSTAN_R = 19.0f
    val GUIDE_HOLES = arrayOf(361.2f to 545.8f, 622.1f to 544.6f)
    const val GUIDE_R = 14.0f

    const val REEL_OUTER_R = 51.5f
    const val REEL_RING_INNER_R = 44.5f
    const val REEL_TOOTH_TIP_R = 31.5f
    private const val REEL_DARK_INNER_R = 37.5f
    private const val REEL_DARK_TOOTH_TIP_R = 24.5f
    const val REEL_TEETH = 6

    // ---- colours ----

    fun argb(rgb: IntArray, alpha: Int = 255): Int =
        Color.argb(alpha.coerceIn(0, 255), rgb[0].coerceIn(0, 255), rgb[1].coerceIn(0, 255), rgb[2].coerceIn(0, 255))

    /** Multiplies each channel by [k] (k < 1 darkens, k > 1 lightens, clamped). */
    fun shade(rgb: IntArray, k: Float): IntArray = IntArray(3) { (rgb[it] * k).roundToInt().coerceIn(0, 255) }

    /** Mixes [rgb] towards white by [t] (0..1). */
    fun tint(rgb: IntArray, t: Float): IntArray = IntArray(3) { (rgb[it] + (255 - rgb[it]) * t).roundToInt().coerceIn(0, 255) }

    fun luminance(rgb: IntArray): Float = 0.2126f * rgb[0] + 0.7152f * rgb[1] + 0.0722f * rgb[2]

    /** Base plastic colour of a hash-derived shell palette index (default 0 = Slate). */
    fun shellBaseRgb(shellIndex: Int): IntArray = CassettePalette.shellRgb(shellIndex)

    /** Dark-tinted outline colour of the shell (a deep shade of the shell colour). */
    fun shellBorderRgb(shellIndex: Int): IntArray = shade(shellBaseRgb(shellIndex), 0.42f)

    /** Darker moulded frame of the central tape window. */
    fun windowFrameRgb(shellIndex: Int): IntArray = shade(shellBaseRgb(shellIndex), 0.92f)

    /** Soft pastel of the upper label strip for a track hash (null = original cream). */
    fun upperLabelRgb(hash: ULong?): IntArray = CassettePalette.upperLabelRgb(hash)

    /** Rich accent colour of the lower label band for a track hash (null = original orange). */
    fun lowerLabelRgb(hash: ULong?): IntArray = CassettePalette.lowerLabelRgb(hash)

    /** x of the trapezoid's left / right edge at height [y]. */
    fun trapezoidEdges(y: Float): Pair<Float, Float> {
        val t = ((y - TRAP_TOP_Y) / (TRAP_BOT_Y - TRAP_TOP_Y)).coerceIn(0f, 1f)
        return (TRAP_TOP_L + (TRAP_BOT_L - TRAP_TOP_L) * t) to (TRAP_TOP_R + (TRAP_BOT_R - TRAP_TOP_R) * t)
    }

    /** Angles (degrees) of the 6 reel teeth centres. */
    fun reelToothAngles(): FloatArray = FloatArray(REEL_TEETH) { 15f + it * 360f / REEL_TEETH }

    // ---- paints (reused; drawing happens on the main thread for Compose and on one worker for notifications) ----
    private val fill by lazy { Paint(Paint.ANTI_ALIAS_FLAG) }
    private val stroke by lazy {
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeJoin = Paint.Join.ROUND
            strokeCap = Paint.Cap.ROUND
        }
    }

    private fun verticalGradient(y0: Float, y1: Float, colors: IntArray, stops: FloatArray? = null) =
        LinearGradient(0f, y0, 0f, y1, colors, stops, Shader.TileMode.CLAMP)

    // ---- Traced cubic-Bezier paths (cached once; zero per-frame allocations) ----

    /** Outer shell silhouette (border midline) with arched top, gentle inward taper, and protruding chin. */
    internal val outerShellPath: Path by lazy {
        Path().apply {
            moveTo(55f, 17.5f)
            cubicTo(250f, 11.5f, 680f, 9.0f, 924f, 15.0f)
            cubicTo(952f, 16.0f, 966f, 29.5f, 967.0f, 58.0f)
            cubicTo(968.5f, 220.0f, 966.5f, 420.0f, 961.5f, 572.0f)
            cubicTo(960.0f, 597.5f, 946.5f, 609.0f, 918.0f, 610.5f)
            cubicTo(880.0f, 611.0f, 840.0f, 611.5f, 818.0f, 612.0f)
            cubicTo(808.0f, 612.5f, 801.0f, 623.5f, 786.0f, 624.0f)
            cubicTo(640.0f, 625.0f, 340.0f, 626.0f, 194.0f, 625.0f)
            cubicTo(180.0f, 624.5f, 174.0f, 615.0f, 162.0f, 614.5f)
            cubicTo(132.0f, 614.5f, 96.0f, 614.0f, 63.0f, 613.0f)
            cubicTo(36.0f, 611.5f, 22.5f, 597.5f, 20.0f, 570.0f)
            cubicTo(15.5f, 450.0f, 9.5f, 250.0f, 11.0f, 60.0f)
            cubicTo(12.0f, 31.5f, 26.5f, 18.5f, 55.0f, 17.5f)
            close()
        }
    }

    /** Full-length left-wall & arched top-edge inner bevel highlight ribbon (top-left light). */
    internal val topBevelPath: Path by lazy {
        Path().apply {
            moveTo(31.5f, 584.0f)
            cubicTo(27.0f, 495.0f, 17.5f, 300.0f, 18.5f, 62.0f)
            cubicTo(19.0f, 34.0f, 31.0f, 24.5f, 58.0f, 23.5f)
            cubicTo(250.0f, 17.5f, 680.0f, 15.0f, 922.0f, 21.0f)
            cubicTo(940.0f, 22.0f, 950.0f, 28.0f, 954.0f, 42.0f)
        }
    }

    /** Inset paper label with arched top and subtle inward taper. */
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

    private val upperLabelClipPath: Path by lazy {
        Path().apply {
            moveTo(60f, 60f)
            lineTo(920f, 60f)
            lineTo(920f, LABEL_SPLIT_Y_RIGHT)
            lineTo(60f, LABEL_SPLIT_Y_LEFT)
            close()
        }
    }

    private val lowerLabelClipPath: Path by lazy {
        Path().apply {
            moveTo(60f, LABEL_SPLIT_Y_LEFT)
            lineTo(920f, LABEL_SPLIT_Y_RIGHT)
            lineTo(920f, 440f)
            lineTo(60f, 440f)
            close()
        }
    }

    /** Central tape window housing. */
    internal val windowFramePath: Path by lazy {
        Path().apply {
            moveTo(214f, 207.0f)
            cubicTo(380f, 205.0f, 600f, 204.0f, 764f, 205.0f)
            cubicTo(771f, 205.0f, 774f, 208.0f, 774f, 215.0f)
            cubicTo(774.5f, 265.0f, 774.0f, 315.0f, 772.5f, 359.0f)
            cubicTo(772.0f, 365.5f, 769.0f, 367.5f, 762.0f, 367.5f)
            cubicTo(590.0f, 368.5f, 380.0f, 369.0f, 215.0f, 368.5f)
            cubicTo(208.5f, 368.5f, 206.5f, 366.0f, 206.0f, 359.0f)
            cubicTo(205.0f, 315.0f, 204.5f, 265.0f, 205.0f, 215.0f)
            cubicTo(205.0f, 209.0f, 208.0f, 207.0f, 214.0f, 207.0f)
            close()
        }
    }

    /** Wide raised bottom trapezoid (head bridge). */
    internal val trapezoidPath: Path by lazy {
        Path().apply {
            moveTo(232f, 453.0f)
            cubicTo(380f, 451.0f, 600f, 451.0f, 750f, 452.0f)
            cubicTo(774f, 452.5f, 785f, 463.0f, 792f, 486.0f)
            cubicTo(802f, 518.0f, 811f, 558.0f, 816f, 598.0f)
            cubicTo(818f, 616.0f, 807f, 624.0f, 786f, 624.5f)
            cubicTo(640f, 625.5f, 340f, 626.5f, 194f, 625.5f)
            cubicTo(174f, 625.0f, 165f, 616.0f, 167f, 598.0f)
            cubicTo(172f, 558.0f, 181f, 518.0f, 192f, 486.0f)
            cubicTo(199f, 464.0f, 210f, 453.5f, 232f, 453.0f)
            close()
        }
    }

    /** Bold cast shadow wedge hugging the right outer flank of the trapezoid (widens 8px -> 20px). */
    private val trapezoidRightShadowPath: Path by lazy {
        Path().apply {
            moveTo(772.0f, 453.0f)
            cubicTo(786.0f, 456.0f, 796.0f, 466.0f, 804.0f, 486.0f)
            cubicTo(815.0f, 514.0f, 830.0f, 560.0f, 847.0f, 613.0f)
            lineTo(816.0f, 614.0f)
            cubicTo(808.0f, 560.0f, 796.0f, 506.0f, 782.0f, 468.0f)
            close()
        }
    }

    /** Inner top & left bevel highlight ribbon inside the raised trapezoid (top-left light). */
    internal val trapezoidInnerHighlightPath: Path by lazy {
        Path().apply {
            moveTo(174.0f, 614.0f)
            cubicTo(177.0f, 562.0f, 187.0f, 518.0f, 198.0f, 486.0f)
            cubicTo(204.0f, 468.0f, 214.0f, 460.0f, 234.0f, 459.5f)
            cubicTo(380.0f, 457.5f, 600.0f, 457.5f, 748.0f, 458.5f)
            cubicTo(764.0f, 459.0f, 773.0f, 463.0f, 778.0f, 470.0f)
        }
    }

    /** Only the central viewing cavity: the wound tape is visible there, never inside the reel holes. */
    internal val cavityPath: Path by lazy {
        Path().apply {
            addRoundRect(RectF(CAVITY[0], CAVITY[1], CAVITY[2], CAVITY[3]), CassetteModel.WIN_RADIUS, CassetteModel.WIN_RADIUS, Path.Direction.CW)
        }
    }

    private val openingsPath: Path by lazy {
        Path().apply {
            val (lx, ly) = CassetteModel.REEL_LEFT
            val (rx, ry) = CassetteModel.REEL_RIGHT
            addCircle(lx, ly, REEL_HOLE_R, Path.Direction.CW)
            addCircle(rx, ry, REEL_HOLE_R, Path.Direction.CW)
            addRoundRect(RectF(CAVITY[0], CAVITY[1], CAVITY[2], CAVITY[3]), 5f, 5f, Path.Direction.CW)
        }
    }

    /** Soft neutral drop shadow following the exact traced shell silhouette, offset downwards. */
    fun drawShadow(canvas: Canvas) {
        val steps = 12
        val p = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.FILL_AND_STROKE
            strokeJoin = Paint.Join.ROUND
        }
        canvas.save()
        canvas.translate(0f, SHADOW_OFFSET_Y)
        for (i in steps downTo 1) {
            val spread = SHADOW_PAD * 0.68f * i / steps
            p.color = Color.argb(10, 0, 0, 0)
            p.strokeWidth = spread * 2f
            canvas.drawPath(outerShellPath, p)
        }
        canvas.restore()
    }

    /**
     * Draws the whole cassette in source coordinates (the caller sets up translation / scale).
     * [angleDeg] rotates the reels clockwise.
     */
    fun draw(canvas: Canvas, style: CassetteStyle, progress: Float, angleDeg: ReelAngles, shadow: Boolean) {
        if (style.shellStyle != CassetteShellStyle.CLASSIC) {
            CassetteShellVariants.draw(canvas, style, progress, angleDeg, shadow)
            return
        }
        // Punch the two reel holes + central cavity out of everything drawn for the shell (including
        // the soft shadow), so they stay fully transparent on every GPU and on the Compose canvas.
        // clipOutPath is used instead of PorterDuff CLEAR, which is unreliable on hardware canvases.
        canvas.save()
        canvas.clipOutPath(openingsPath)

        if (shadow) drawShadow(canvas)
        val shellIndex = style.shellIndex
        val base = shellBaseRgb(shellIndex)
        val border = shellBorderRgb(shellIndex)

        // 1. Outer plastic shell with subtle vertical moulded shading + lower step band.
        fill.shader = verticalGradient(
            SHELL_T, SHELL_B,
            intArrayOf(
                argb(tint(base, 0.04f)),
                argb(base),
                argb(shade(base, 0.90f)),
                argb(shade(base, 0.80f)),
                argb(shade(base, 0.76f)),
            ),
            floatArrayOf(0f, 0.65f, 0.86f, 0.875f, 1f),
        )
        canvas.drawPath(outerShellPath, fill)
        fill.shader = null

        canvas.save()
        canvas.clipPath(outerShellPath)

        // Full-length inner left-wall & arched top bevel highlight ribbon.
        stroke.shader = null
        stroke.color = argb(tint(base, 0.22f), 224)
        stroke.strokeWidth = 6.0f
        canvas.drawPath(topBevelPath, stroke)

        // 2. Inset paper label: cream upper strip + coloured lower band (no horizontal ruled lines).
        val upper = upperLabelRgb(style.hash)
        val lower = lowerLabelRgb(style.hash)
        canvas.save()
        canvas.clipPath(labelPath)
        fill.shader = verticalGradient(
            LABEL_T, LABEL_SPLIT_Y,
            intArrayOf(argb(tint(upper, 0.10f)), argb(upper)),
        )
        canvas.drawPath(upperLabelClipPath, fill)
        fill.shader = verticalGradient(
            LABEL_SPLIT_Y, LABEL_B,
            intArrayOf(argb(tint(lower, 0.03f)), argb(lower), argb(shade(lower, 0.96f))),
            floatArrayOf(0f, 0.6f, 1f),
        )
        canvas.drawPath(lowerLabelClipPath, fill)
        fill.shader = null
        canvas.restore()

        stroke.color = argb(border)
        stroke.strokeWidth = 6.5f
        canvas.drawPath(labelPath, stroke)

        // 3. Central recessed tape window housing.
        val frameRgb = windowFrameRgb(shellIndex)
        fill.shader = verticalGradient(
            WINFRAME_T, WINFRAME_B,
            intArrayOf(argb(tint(frameRgb, 0.05f)), argb(frameRgb), argb(shade(frameRgb, 0.92f))),
            floatArrayOf(0f, 0.5f, 1f),
        )
        canvas.drawPath(windowFramePath, fill)
        fill.shader = null
        stroke.color = argb(border)
        stroke.strokeWidth = 7.5f
        canvas.drawPath(windowFramePath, stroke)


        // 4. Wide bottom raised trapezoid (head bridge) with 13 ribs & 4 circular holes.
        drawTrapezoid(canvas, base, border)

        // 5. Four delicate corner screws (always neutral silver with 45-degree Phillips cross).
        for ((sx, sy) in SCREWS) drawScrew(canvas, sx, sy, border)

        canvas.restore()
        canvas.restore() // end of the openings clip-out

        // Progress-driven magnetic tape spools, visible only through the central cavity.
        drawTape(canvas, cavityPath, progress, style.tapeIndex)

        // Delicate 6-tooth white reels with dark inner contour. Both layers are hollow
        // (ring + 6 teeth), so the spindle centre (r < 24.5) stays transparent.
        currentHubRgb = hubRgb(style.hash)
        drawReel(canvas, CassetteModel.REEL_LEFT, angleDeg.left)
        drawReel(canvas, CassetteModel.REEL_RIGHT, angleDeg.right)

        // Crisp dark-tinted outlines framing the reel cutouts and central viewing cavity.
        val (lx, ly) = CassetteModel.REEL_LEFT
        val (rx, ry) = CassetteModel.REEL_RIGHT
        stroke.shader = null
        stroke.color = argb(border)
        stroke.strokeWidth = 7.0f
        canvas.drawCircle(lx, ly, REEL_HOLE_R + 2.0f, stroke)
        canvas.drawCircle(rx, ry, REEL_HOLE_R + 2.0f, stroke)
        stroke.strokeWidth = 6.5f
        canvas.drawRoundRect(
            RectF(CAVITY[0] - 2f, CAVITY[1] - 2f, CAVITY[2] + 2f, CAVITY[3] + 2f),
            5f, 5f, stroke,
        )

        // Authentic dark-tinted outer shell border (CLASSIC 3D molded rim).
        stroke.shader = null
        stroke.color = argb(border)
        stroke.strokeWidth = SHELL_BORDER
        canvas.drawPath(outerShellPath, stroke)
    }

    /**
     * Concentric tape-pack shading for each of the 10 classic tape colours: the same ring pattern as
     * before, interpolating between the tape colour's dark and light RGB.
     */
    private val tapeShaders: Array<RadialGradient> by lazy {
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

    /** Tape-pack colour (dark, light) used for a tape palette index. */
    fun tapeColors(tapeIndex: Int): Pair<IntArray, IntArray> = CassettePalette.tapeColors(tapeIndex)

    private fun drawTape(canvas: Canvas, openings: Path, progress: Float, tapeIndex: Int) {
        val (rl, rr) = CassetteModel.spoolRadii(progress)
        val (lx, ly) = CassetteModel.REEL_LEFT
        val (rx, ry) = CassetteModel.REEL_RIGHT
        canvas.save()
        canvas.clipPath(openings)
        val p = Paint(Paint.ANTI_ALIAS_FLAG)
        p.shader = tapeShaders[tapeIndex.coerceIn(0, CassettePalette.TAPE_COUNT - 1)]
        canvas.save(); canvas.translate(lx, ly); canvas.drawCircle(0f, 0f, rl, p); canvas.restore()
        canvas.save(); canvas.translate(rx, ry); canvas.drawCircle(0f, 0f, rr, p); canvas.restore()
        // Vertical shading: darker at the top and bottom of the window.
        val y0 = CAVITY[1] - 4f
        val y1 = CAVITY[3] + 4f
        val n = 24
        val colors = IntArray(n + 1)
        val stops = FloatArray(n + 1)
        for (i in 0..n) {
            val t = i / n.toFloat()
            val shade = 1f - 0.38f * ((0.18f - t) / 0.18f).coerceIn(0f, 1f) - 0.42f * ((t - 0.82f) / 0.18f).coerceIn(0f, 1f)
            colors[i] = Color.argb(((1f - shade).coerceIn(0f, 1f) * 255f).roundToInt(), 0, 0, 0)
            stops[i] = t
        }
        val shadePaint = Paint().apply { shader = LinearGradient(0f, y0, 0f, y1, colors, stops, Shader.TileMode.CLAMP) }
        canvas.drawRect(WINFRAME_L, y0, WINFRAME_R, y1, shadePaint)
        canvas.restore()
    }

    /** Dark inner contour of the reel (ring + 6 rounded-tip teeth), drawn underneath the cream-white layer. */
    private val reelDarkOutlinePath: Path by lazy {
        val ring = Path().apply {
            fillType = Path.FillType.EVEN_ODD
            addCircle(0f, 0f, REEL_OUTER_R - 0.5f, Path.Direction.CW)
            addCircle(0f, 0f, REEL_DARK_INNER_R, Path.Direction.CW)
        }
        val teeth = Path()
        val halfW = 11.2f
        val m = Matrix()
        for (a in reelToothAngles()) {
            val tooth = Path().apply {
                addRoundRect(
                    RectF(REEL_DARK_TOOTH_TIP_R, -halfW, REEL_OUTER_R - 1.5f, halfW),
                    6.5f, 6.5f, Path.Direction.CW,
                )
            }
            m.setRotate(a)
            tooth.transform(m)
            teeth.addPath(tooth)
        }
        Path(ring).apply { op(teeth, Path.Op.UNION) }
    }

    /** Delicate cream-white outer ring and 6 slender inward-pointing teeth. */
    private val reelWhitePath: Path by lazy {
        val ring = Path().apply {
            fillType = Path.FillType.EVEN_ODD
            addCircle(0f, 0f, REEL_OUTER_R, Path.Direction.CW)
            addCircle(0f, 0f, REEL_RING_INNER_R, Path.Direction.CW)
        }
        val teeth = Path()
        val halfW = 4.2f
        val m = Matrix()
        for (a in reelToothAngles()) {
            val tooth = Path().apply {
                addRoundRect(
                    RectF(REEL_TOOTH_TIP_R, -halfW, REEL_OUTER_R - 0.5f, halfW),
                    2.8f, 2.8f, Path.Direction.CW,
                )
            }
            m.setRotate(a)
            tooth.transform(m)
            teeth.addPath(tooth)
        }
        Path(ring).apply { op(teeth, Path.Op.UNION) }
    }

    /** Hub colour for the reel currently being drawn (set per track from the content hash). */
    internal var currentHubRgb: IntArray = intArrayOf(242, 244, 248)

    internal fun drawReelForStyle(canvas: Canvas, center: Pair<Float, Float>, angleDeg: Float) = drawReel(canvas, center, angleDeg)

    /** 8 retro hub colours: White, Cream, Sky Blue, Yellow, Orange, Bright Red, Bright Green, Lilac. */
    val HUB_PALETTE: Array<IntArray> = arrayOf(
        intArrayOf(242, 241, 229),
        intArrayOf(245, 233, 200),
        intArrayOf(124, 203, 255),
        intArrayOf(255, 216, 77),
        intArrayOf(255, 148, 66),
        intArrayOf(255, 92, 92),
        intArrayOf(102, 224, 122),
        intArrayOf(199, 155, 255),
    )

    /** Deterministic hub colour, same as Windows `hub_for_hash`: bits 40.. of
     *  `splitmix64_finalize(h xor 0xA5C391E74B206D11)`; White when there is no track hash. */
    fun hubIndex(hash: ULong): Int =
        ((TrackColorHash.splitMix64(hash xor 0xA5C391E74B206D11uL) shr 40) % 8uL).toInt()

    fun hubRgb(hash: ULong?): IntArray =
        if (hash == null) HUB_PALETTE[0] else HUB_PALETTE[hubIndex(hash)]
    internal fun drawTrapezoidForStyle(canvas: Canvas, base: IntArray, border: IntArray) = drawTrapezoid(canvas, base, border)
    internal fun drawScrewForStyle(canvas: Canvas, cx: Float, cy: Float, border: IntArray) = drawScrew(canvas, cx, cy, border)
    private fun drawReel(canvas: Canvas, center: Pair<Float, Float>, angleDeg: Float) {
        canvas.save()
        canvas.translate(center.first, center.second)
        canvas.rotate(angleDeg)
        fill.shader = null
        // Bold dark inner contour wrapping the ring interior and all 6 teeth.
        fill.color = Color.rgb(36, 29, 56)
        canvas.drawPath(reelDarkOutlinePath, fill)
        // Sleek cream-white outer ring + 6 slender teeth on top.
        fill.color = argb(currentHubRgb)
        canvas.drawPath(reelWhitePath, fill)
        canvas.restore()
    }

    private fun drawTrapezoid(canvas: Canvas, base: IntArray, border: IntArray) {
        // Bold cast shadow wedge along the right outer flank (matches original contrast & tints with shell).
        fill.shader = null
        fill.color = argb(shade(base, 0.58f), 242)
        canvas.drawPath(trapezoidRightShadowPath, fill)

        // Trapezoid fill (slightly lighter blue-slate moulded face).
        fill.shader = verticalGradient(
            TRAP_TOP_Y, TRAP_BOT_Y,
            intArrayOf(argb(tint(base, 0.08f)), argb(shade(base, 0.94f))),
        )
        canvas.drawPath(trapezoidPath, fill)
        fill.shader = null

        // 13 crisp horizontal moulded ribs + inner top/left bevel highlight clipped inside the trapezoid.
        canvas.save()
        canvas.clipPath(trapezoidPath)
        val grooveColor = argb(shade(base, 0.72f), 225)
        val highlightColor = argb(tint(base, 0.16f), 150)
        var y = 467.0f
        while (y <= 618.0f) {
            fill.color = grooveColor
            canvas.drawRect(155f, y - 2.6f, 825f, y + 2.8f, fill)
            fill.color = highlightColor
            canvas.drawRect(155f, y + 2.8f, 825f, y + 6.0f, fill)
            y += 12.6f
        }
        stroke.shader = null
        stroke.color = argb(tint(base, 0.36f), 148)
        stroke.strokeWidth = 9.5f
        canvas.drawPath(trapezoidInnerHighlightPath, stroke)
        canvas.restore()

        // Bold dark-tinted trapezoid border.
        stroke.shader = null
        stroke.color = argb(border)
        stroke.strokeWidth = 10.0f
        canvas.drawPath(trapezoidPath, stroke)

        // 4 circular recessed alignment & capstan holes.
        for ((hx, hy) in CAPSTAN_HOLES) drawHole(canvas, hx, hy, CAPSTAN_R, 6.5f, base, border)
        for ((hx, hy) in GUIDE_HOLES) drawHole(canvas, hx, hy, GUIDE_R, 6.2f, base, border)
    }

    private fun drawHole(
        canvas: Canvas,
        cx: Float,
        cy: Float,
        r: Float,
        borderW: Float,
        base: IntArray,
        border: IntArray,
    ) {
        fill.shader = null
        fill.color = argb(shade(base, 0.56f))
        canvas.drawCircle(cx, cy, r, fill)
        // Subtle inner top recess shadow.
        canvas.save()
        canvas.clipPath(Path().apply { addCircle(cx, cy, r, Path.Direction.CW) })
        fill.shader = LinearGradient(
            0f, cy - r, 0f, cy + r,
            Color.argb(110, 0, 0, 0), Color.argb(0, 0, 0, 0),
            Shader.TileMode.CLAMP,
        )
        canvas.drawCircle(cx, cy, r, fill)
        fill.shader = null
        canvas.restore()
        // Thick dark-tinted rim around the hole.
        stroke.shader = null
        stroke.color = argb(border)
        stroke.strokeWidth = borderW
        canvas.drawCircle(cx, cy, r, stroke)
    }

    private fun drawScrew(canvas: Canvas, cx: Float, cy: Float, border: IntArray) {
        // Cream-silver inner disc framed by a dark-tinted recessed pocket ring.
        fill.shader = RadialGradient(
            cx - SCREW_R * 0.3f, cy - SCREW_R * 0.3f, SCREW_R * 1.45f,
            intArrayOf(Color.rgb(242, 241, 236), Color.rgb(225, 224, 218), Color.rgb(190, 188, 186)),
            floatArrayOf(0f, 0.65f, 1f),
            Shader.TileMode.CLAMP,
        )
        canvas.drawCircle(cx, cy, SCREW_R + SCREW_BORDER * 0.5f, fill)
        fill.shader = null

        stroke.shader = null
        stroke.color = argb(border)
        stroke.strokeWidth = SCREW_BORDER
        canvas.drawCircle(cx, cy, SCREW_R + SCREW_BORDER * 0.5f, stroke)

        // Delicate 45-degree Phillips cross.
        canvas.save()
        canvas.translate(cx, cy)
        canvas.rotate(45f)
        stroke.color = Color.rgb(40, 34, 62)
        stroke.strokeWidth = 3.8f
        val arm = SCREW_R * 0.56f
        canvas.drawLine(-arm, 0f, arm, 0f, stroke)
        canvas.drawLine(0f, -arm, 0f, arm, stroke)
        canvas.restore()
    }
}
