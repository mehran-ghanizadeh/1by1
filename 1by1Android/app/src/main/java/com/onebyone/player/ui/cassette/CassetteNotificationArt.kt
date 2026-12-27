package com.onebyone.player.ui.cassette

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PorterDuff
import android.graphics.PorterDuffXfermode
import android.graphics.RadialGradient
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.text.TextPaint
import android.text.TextUtils
import com.onebyone.player.model.NotificationArtworkMode
import com.onebyone.player.model.TrackItem
import java.io.ByteArrayOutputStream
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * Pure selection logic for MediaSession notification & lockscreen card artwork.
 * Kept free of Android framework types so it can be unit-tested on the JVM.
 */
object NotificationArtworkSelector {
    enum class Source { CASSETTE, ALBUM_ART }

    fun resolveSource(mode: NotificationArtworkMode): Source = when (mode) {
        NotificationArtworkMode.CASSETTE -> Source.CASSETTE
        NotificationArtworkMode.ALBUM_ART -> Source.ALBUM_ART
    }

    /**
     * Picks the artwork bytes to attach to MediaMetadata:
     * - [NotificationArtworkMode.ALBUM_ART]: returns ONLY the embedded cover art (never calls [renderCassette]).
     * - [NotificationArtworkMode.CASSETTE]: returns the rendered cassette bitmap bytes, falling back to
     *   [embeddedCover] only if rendering fails.
     */
    fun selectArtworkBytes(
        mode: NotificationArtworkMode,
        embeddedCover: ByteArray?,
        renderCassette: () -> ByteArray?,
    ): ByteArray? {
        val cleanCover = embeddedCover?.takeIf { it.isNotEmpty() }
        return when (mode) {
            NotificationArtworkMode.ALBUM_ART -> cleanCover
            NotificationArtworkMode.CASSETTE -> renderCassette()?.takeIf { it.isNotEmpty() } ?: cleanCover
        }
    }
}

/**
 * Renders a crisp 512x512 static bitmap of the current track's cassette (tinted shell + borders,
 * soft drop shadow, progress-accurate tape spools, reels, cover art thumbnail, and 2-line label)
 * for Media3 notification & lockscreen media cards.
 *
 * Always call off the main thread (e.g. Dispatchers.Default).
 */
object CassetteNotificationArt {
    private const val OUT_SIZE = 512
    private const val MARGIN_PX = 20f
    private const val JPEG_QUALITY = 92

    fun renderCassetteArtworkBytes(
        context: Context,
        track: TrackItem,
        embeddedCover: ByteArray?,
        hue: Float?,
        shellColor: CassetteShellColor,
        progress: Float = 0f,
        bgColorArgb: Int = 0xFF1A1926.toInt(),
        titleOverride: String? = null,
        artistOverride: String? = null,
    ): ByteArray? {
        val art = CassetteArt.getOrLoad(context) ?: return null
        val tintedShell = art.tintedShell(hue, shellColor)
        val shadowBmp = art.shadowBitmap()

        val out = Bitmap.createBitmap(OUT_SIZE, OUT_SIZE, Bitmap.Config.ARGB_8888)
        var coverBmp: Bitmap? = null
        try {
            val canvas = Canvas(out)
            val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)

            // Subtle themed background with soft center lift so the cassette reads cleanly in SystemUI cards.
            canvas.drawColor(bgColorArgb)
            val r = Color.red(bgColorArgb)
            val g = Color.green(bgColorArgb)
            val b = Color.blue(bgColorArgb)
            val isDarkBg = (0.299f * r + 0.587f * g + 0.114f * b) < 128f
            val centerGlow = if (isDarkBg) {
                Color.argb(255, min(r + 24, 255), min(g + 24, 255), min(b + 30, 255))
            } else {
                Color.argb(255, max(r - 12, 0), max(g - 12, 0), max(b - 10, 0))
            }
            val bgPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                shader = RadialGradient(
                    OUT_SIZE / 2f,
                    OUT_SIZE / 2f,
                    OUT_SIZE * 0.65f,
                    centerGlow,
                    bgColorArgb,
                    Shader.TileMode.CLAMP,
                )
            }
            canvas.drawRect(0f, 0f, OUT_SIZE.toFloat(), OUT_SIZE.toFloat(), bgPaint)

            val availW = OUT_SIZE - MARGIN_PX * 2f
            val availH = OUT_SIZE - MARGIN_PX * 2f
            val rawFitted = CassetteModel.fittedCassetteRect(availW, availH)
            val fitted = CRect(
                rawFitted.x + MARGIN_PX,
                rawFitted.y + MARGIN_PX,
                rawFitted.w,
                rawFitted.h,
            )
            val sx = fitted.w / CassetteModel.SRC_W
            val sy = fitted.h / CassetteModel.SRC_H

            // 1. Soft drop shadow
            val padX = CassetteArt.SHADOW_PAD * sx
            val padY = CassetteArt.SHADOW_PAD * sy
            val shadowDst = RectF(
                fitted.x - padX,
                fitted.y - padY,
                fitted.right + padX,
                fitted.bottom + padY,
            )
            canvas.drawBitmap(shadowBmp, null, shadowDst, paint)

            // 2. Static tinted shell
            val shellDst = RectF(fitted.x, fitted.y, fitted.right, fitted.bottom)
            canvas.drawBitmap(tintedShell, null, shellDst, paint)

            // 3. Tape spools + window shade + reels in cassette source coordinate space
            canvas.save()
            canvas.translate(fitted.x, fitted.y)
            canvas.scale(sx, sy)

            val win = CassetteModel.WIN
            val (rl, rr) = CassetteModel.spoolRadii(progress)
            val winRect = RectF(win[0], win[1], win[2], win[3])
            val winPath = Path().apply {
                addRoundRect(winRect, CassetteModel.WIN_RADIUS, CassetteModel.WIN_RADIUS, Path.Direction.CW)
            }

            // Draw spools into an offscreen layer so window shade applies with SrcAtop cleanly.
            val layerId = canvas.saveLayer(winRect, null)
            canvas.clipPath(winPath)
            val (lx, ly) = CassetteModel.REEL_LEFT
            val (rx, ry) = CassetteModel.REEL_RIGHT
            val tapePaint = Paint(Paint.ANTI_ALIAS_FLAG)
            tapePaint.shader = buildTapeShader(lx, ly)
            canvas.drawCircle(lx, ly, rl, tapePaint)
            tapePaint.shader = buildTapeShader(rx, ry)
            canvas.drawCircle(rx, ry, rr, tapePaint)

            val shadePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                shader = buildWindowShadeShader(win[1], win[3])
                xfermode = PorterDuffXfermode(PorterDuff.Mode.SRC_ATOP)
            }
            canvas.drawRect(winRect, shadePaint)
            canvas.restoreToCount(layerId)

            // Reels
            canvas.drawBitmap(art.reelLeft, CassetteArt.REEL_LEFT_ORIGIN.first, CassetteArt.REEL_LEFT_ORIGIN.second, paint)
            canvas.drawBitmap(art.reelRight, CassetteArt.REEL_RIGHT_ORIGIN.first, CassetteArt.REEL_RIGHT_ORIGIN.second, paint)
            canvas.restore()

            // 4. Label cover art thumbnail + 2-line track text
            coverBmp = decodeSampledCover(embeddedCover, 128)
            val hasCover = coverBmp != null
            if (coverBmp != null) {
                val cr = CassetteModel.labelCoverRect(fitted)
                val coverDst = RectF(cr.x, cr.y, cr.right, cr.bottom)
                val radius = CassetteModel.labelCoverRadiusPx(fitted.h)
                val clipPath = Path().apply {
                    addRoundRect(coverDst, radius, radius, Path.Direction.CW)
                }
                canvas.save()
                canvas.clipPath(clipPath)
                val srcRect = centerCropSrcRect(coverBmp.width, coverBmp.height, cr.w / cr.h)
                canvas.drawBitmap(coverBmp, srcRect, coverDst, paint)
                canvas.restore()

                val borderPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                    style = Paint.Style.STROKE
                    strokeWidth = 1.25f
                    color = Color.argb(115, 0x70, 0x43, 0x59)
                }
                canvas.drawRoundRect(coverDst, radius, radius, borderPaint)
            }

            val lines = CassetteModel.labelLines(
                track.displayName,
                titleOverride,
                artistOverride?.takeIf { it.isNotBlank() } ?: track.artist,
            )
            if (lines != null) {
                val textLines = listOf(lines.first, lines.second)
                textLines.forEachIndexed { ix, rawText ->
                    if (rawText.isBlank()) return@forEachIndexed
                    val rBox = CassetteModel.labelLineRectFor(fitted, ix, hasCover)
                    val fontPx = CassetteModel.labelFontPx(fitted.h, ix)
                    val tp = TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
                        color = Color.argb(if (ix == 0) 230 else 199, 0x1E, 0x1B, 0x2E)
                        textSize = fontPx
                        typeface = if (ix == 0) Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD) else Typeface.SANS_SERIF
                        textAlign = if (hasCover) Paint.Align.LEFT else Paint.Align.CENTER
                    }
                    val ellipsized = TextUtils.ellipsize(rawText, tp, rBox.w.coerceAtLeast(1f), TextUtils.TruncateAt.END).toString()
                    val x = if (hasCover) rBox.x else (rBox.x + rBox.w / 2f)
                    val baseline = rBox.bottom - tp.fontMetrics.descent
                    canvas.drawText(ellipsized, x, baseline, tp)
                }
            }

            val baos = ByteArrayOutputStream(48 * 1024)
            out.compress(Bitmap.CompressFormat.JPEG, JPEG_QUALITY, baos)
            return baos.toByteArray()
        } catch (_: Throwable) {
            return null
        } finally {
            coverBmp?.recycle()
            out.recycle()
        }
    }

    private fun buildTapeShader(cx: Float, cy: Float): RadialGradient {
        val rMax = CassetteModel.SPOOL_R_MAX
        val n = 120
        val colors = IntArray(n + 1)
        val stops = FloatArray(n + 1)
        for (i in 0..n) {
            val d = rMax * i / n
            val s = 0.5f + 0.5f * cos(d / 8.4f * 2f * PI.toFloat())
            val r = (120f + (180f - 120f) * s).roundToInt().coerceIn(0, 255)
            val g = (78f + (125f - 78f) * s).roundToInt().coerceIn(0, 255)
            val b = (30f + (65f - 30f) * s).roundToInt().coerceIn(0, 255)
            colors[i] = Color.rgb(r, g, b)
            stops[i] = d / rMax
        }
        return RadialGradient(cx, cy, rMax, colors, stops, Shader.TileMode.CLAMP)
    }

    private fun buildWindowShadeShader(y0: Float, y1: Float): LinearGradient {
        val n = 24
        val colors = IntArray(n + 1)
        val stops = FloatArray(n + 1)
        for (i in 0..n) {
            val t = i / n.toFloat()
            val shade = 1f - 0.38f * ((0.18f - t) / 0.18f).coerceIn(0f, 1f) - 0.42f * ((t - 0.82f) / 0.18f).coerceIn(0f, 1f)
            val alpha = ((1f - shade).coerceIn(0f, 1f) * 255f).roundToInt()
            colors[i] = Color.argb(alpha, 0, 0, 0)
            stops[i] = t
        }
        return LinearGradient(0f, y0, 0f, y1, colors, stops, Shader.TileMode.CLAMP)
    }

    private fun decodeSampledCover(bytes: ByteArray?, targetSize: Int): Bitmap? {
        if (bytes == null || bytes.isEmpty()) return null
        return try {
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
            val maxDim = max(bounds.outWidth, bounds.outHeight)
            var sample = 1
            while (maxDim / (sample * 2) >= targetSize) sample *= 2
            val opts = BitmapFactory.Options().apply {
                inSampleSize = sample
                inPreferredConfig = Bitmap.Config.ARGB_8888
            }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts)
        } catch (_: Throwable) {
            null
        }
    }

    private fun centerCropSrcRect(srcW: Int, srcH: Int, targetAspect: Float): Rect {
        if (srcW <= 0 || srcH <= 0) return Rect(0, 0, srcW, srcH)
        val srcAspect = srcW.toFloat() / srcH.toFloat()
        return if (srcAspect > targetAspect) {
            val cropW = (srcH * targetAspect).roundToInt().coerceAtMost(srcW)
            val left = (srcW - cropW) / 2
            Rect(left, 0, left + cropW, srcH)
        } else {
            val cropH = (srcW / targetAspect).roundToInt().coerceAtMost(srcH)
            val top = (srcH - cropH) / 2
            Rect(0, top, srcW, top + cropH)
        }
    }
}
