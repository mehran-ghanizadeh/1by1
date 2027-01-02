package com.onebyone.player.ui.cassette

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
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
        cassetteStyle: CassetteStyle,
        progress: Float = 0f,
        bgColorArgb: Int = 0xFF1A1926.toInt(),
        titleOverride: String? = null,
        artistOverride: String? = null,
    ): ByteArray? {
        val out = try {
            Bitmap.createBitmap(OUT_SIZE, OUT_SIZE, Bitmap.Config.ARGB_8888)
        } catch (_: Throwable) {
            return null
        }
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

            // 1-3. Pure vector cassette: soft drop shadow, tinted shell, label, tape window,
            // progress-accurate tape spools and reels (same renderer as the Compose views).
            canvas.save()
            canvas.translate(fitted.x, fitted.y)
            canvas.scale(sx, sy)
            CassetteVector.draw(canvas, cassetteStyle, progress, ReelAngles.ZERO, true)
            canvas.restore()

            // 4. Label cover art thumbnail + 2-line track text
            coverBmp = decodeSampledCover(embeddedCover, 128)
            val hasCover = coverBmp != null
            if (coverBmp != null) {
                val cr = CassetteModel.labelCoverRect(fitted, cassetteStyle.shellStyle)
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
                    val rBox = CassetteModel.labelLineRectFor(fitted, ix, hasCover, cassetteStyle.shellStyle)
                    val fontPx = CassetteModel.labelFontPx(fitted.h, ix)
                    val tp = TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
                        color = CassetteShellVariants.labelInkRgb(cassetteStyle).let { ink -> Color.argb(if (ix == 0) 230 else 199, ink[0], ink[1], ink[2]) }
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
