package com.onebyone.player.ui.theme

import android.content.Context
import android.graphics.Typeface
import androidx.annotation.FontRes
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.core.content.res.ResourcesCompat
import com.onebyone.player.R

/** Which of the two user-selected fonts a run of text is drawn with. */
enum class ScriptFont { ENGLISH, PERSIAN }

/** A contiguous run of [text] that uses one script font. [start] inclusive, [end] exclusive. */
data class ScriptRun(val start: Int, val end: Int, val font: ScriptFont)

object OneByOneFonts {
    const val SYSTEM = "System"
    const val DEFAULT_ENGLISH = "Open Sans"
    const val DEFAULT_PERSIAN = "Vazirmatn"

    val ENGLISH_OPTIONS: List<String> = listOf(
        "Open Sans",
        "Google Sans",
        "Calibri",
        "Verdana",
        SYSTEM,
    )

    val PERSIAN_OPTIONS: List<String> = listOf(
        "Vazirmatn",
        "Alibaba",
        "Estedad",
        "Samim",
        "Parastoo",
        "Sahel",
        SYSTEM,
    )

    data class FontResourceSpec(
        @FontRes val regularRes: Int,
        @FontRes val boldRes: Int,
        val regularFile: String,
        val boldFile: String,
        @FontRes val italicRes: Int? = null,
        @FontRes val boldItalicRes: Int? = null,
    )

    private val RESOURCE_MAP: Map<String, FontResourceSpec> = mapOf(
        "Open Sans" to FontResourceSpec(
            regularRes = R.font.open_sans_regular,
            boldRes = R.font.open_sans_bold,
            regularFile = "open_sans_regular.ttf",
            boldFile = "open_sans_bold.ttf",
            italicRes = R.font.open_sans_italic,
            boldItalicRes = R.font.open_sans_bold_italic,
        ),
        "Google Sans" to FontResourceSpec(
            regularRes = R.font.google_sans_regular,
            boldRes = R.font.google_sans_bold,
            regularFile = "google_sans_regular.ttf",
            boldFile = "google_sans_bold.ttf",
            italicRes = R.font.google_sans_italic,
            boldItalicRes = R.font.google_sans_bold_italic,
        ),
        "Calibri" to FontResourceSpec(
            regularRes = R.font.calibri_regular,
            boldRes = R.font.calibri_bold,
            regularFile = "calibri_regular.ttf",
            boldFile = "calibri_bold.ttf",
            italicRes = R.font.calibri_italic,
            boldItalicRes = R.font.calibri_bold_italic,
        ),
        "Verdana" to FontResourceSpec(
            regularRes = R.font.verdana_regular,
            boldRes = R.font.verdana_bold,
            regularFile = "verdana_regular.ttf",
            boldFile = "verdana_bold.ttf",
            italicRes = R.font.verdana_italic,
            boldItalicRes = R.font.verdana_bold_italic,
        ),
        "Vazirmatn" to FontResourceSpec(
            regularRes = R.font.vazirmatn_regular,
            boldRes = R.font.vazirmatn_bold,
            regularFile = "vazirmatn_regular.ttf",
            boldFile = "vazirmatn_bold.ttf",
        ),
        "Alibaba" to FontResourceSpec(
            regularRes = R.font.alibaba_regular,
            boldRes = R.font.alibaba_bold,
            regularFile = "alibaba_regular.ttf",
            boldFile = "alibaba_bold.ttf",
        ),
        "Estedad" to FontResourceSpec(
            regularRes = R.font.estedad_regular,
            boldRes = R.font.estedad_bold,
            regularFile = "estedad_regular.ttf",
            boldFile = "estedad_bold.ttf",
        ),
        "Samim" to FontResourceSpec(
            regularRes = R.font.samim_regular,
            boldRes = R.font.samim_bold,
            regularFile = "samim_regular.ttf",
            boldFile = "samim_bold.ttf",
        ),
        "Parastoo" to FontResourceSpec(
            regularRes = R.font.parastoo_regular,
            boldRes = R.font.parastoo_bold,
            regularFile = "parastoo_regular.ttf",
            boldFile = "parastoo_bold.ttf",
        ),
        "Sahel" to FontResourceSpec(
            regularRes = R.font.sahel_regular,
            boldRes = R.font.sahel_bold,
            regularFile = "sahel_regular.ttf",
            boldFile = "sahel_bold.ttf",
        ),
    )

    private val FAMILY_MAP: Map<String, FontFamily> = RESOURCE_MAP.mapValues { (_, spec) ->
        val fonts = buildList {
            add(Font(resId = spec.regularRes, weight = FontWeight.Normal, style = FontStyle.Normal))
            add(Font(resId = spec.boldRes, weight = FontWeight.Bold, style = FontStyle.Normal))
            spec.italicRes?.let { add(Font(resId = it, weight = FontWeight.Normal, style = FontStyle.Italic)) }
            spec.boldItalicRes?.let { add(Font(resId = it, weight = FontWeight.Bold, style = FontStyle.Italic)) }
        }
        FontFamily(fonts)
    }

    fun resourceSpecFor(fontName: String): FontResourceSpec? = RESOURCE_MAP[fontName]

    fun allBundledResourceFiles(): List<String> =
        RESOURCE_MAP.values.flatMap { listOf(it.regularFile, it.boldFile) }

    /**
     * Compose FontFamily for one selectable font name, backed by standard Android `res/font/`
     * resources (loaded via `ResourcesCompat.getFont`, avoiding `AndroidAssetFont` /
     * `Typeface.Builder.setFontVariationSettings` issues on static TTFs).
     * "System" (or an unknown name) resolves to the platform sans-serif.
     */
    fun fontFamilyFor(fontName: String): FontFamily =
        FAMILY_MAP[fontName] ?: FontFamily.SansSerif

    /** Overload kept for call-site compatibility. */
    fun fontFamilyFor(@Suppress("UNUSED_PARAMETER") context: Context, fontName: String): FontFamily =
        fontFamilyFor(fontName)

    /** Platform Typeface (regular or bold) for canvas / notification drawing. */
    fun typefaceFor(context: Context, fontName: String, bold: Boolean): Typeface {
        val spec = RESOURCE_MAP[fontName]
        if (spec == null) {
            return if (bold) Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD) else Typeface.SANS_SERIF
        }
        val resId = if (bold) spec.boldRes else spec.regularRes
        return try {
            ResourcesCompat.getFont(context, resId) ?: Typeface.SANS_SERIF
        } catch (_: Throwable) {
            Typeface.SANS_SERIF
        }
    }

    /** Kept for source compatibility: returns the English family (script spans pick the Persian one). */
    fun buildCombinedFontFamily(
        context: Context,
        englishFont: String,
        persianFont: String,
    ): FontFamily = fontFamilyFor(context, englishFont)

    private fun isPersianChar(c: Char): Boolean {
        val code = c.code
        return code in 0x0600..0x06FF ||
            code in 0x0750..0x077F ||
            code in 0x0870..0x089F ||
            code in 0x08A0..0x08FF ||
            code in 0xFB50..0xFDFF ||
            code in 0xFE70..0xFEFF
    }

    private fun isLatinChar(c: Char): Boolean {
        if (c in 'A'..'Z' || c in 'a'..'z') return true
        val code = c.code
        return (code in 0x00C0..0x024F && code != 0x00D7 && code != 0x00F7) ||
            code in 0x0250..0x02AF ||
            code in 0x1E00..0x1EFF ||
            code in 0xFF21..0xFF3A ||
            code in 0xFF41..0xFF5A
    }

    /**
     * Splits [text] into runs by script. Persian/Arabic letters use the Persian font, Latin letters
     * the English font. Neutral characters (spaces, digits, punctuation) join the surrounding run
     * when both sides share a script, otherwise they follow the preceding strong character
     * (leading neutrals follow the first strong character).
     */
    fun scriptRuns(text: String): List<ScriptRun> {
        if (text.isEmpty()) return emptyList()
        val n = text.length
        val kinds = arrayOfNulls<ScriptFont>(n)
        for (i in 0 until n) {
            val c = text[i]
            kinds[i] = when {
                isPersianChar(c) -> ScriptFont.PERSIAN
                isLatinChar(c) -> ScriptFont.ENGLISH
                else -> null
            }
        }
        var i = 0
        var prevStrong: ScriptFont? = null
        while (i < n) {
            if (kinds[i] != null) {
                prevStrong = kinds[i]
                i++
                continue
            }
            var j = i
            while (j < n && kinds[j] == null) j++
            val nextStrong = if (j < n) kinds[j] else null
            val chosen = when {
                prevStrong != null && nextStrong != null && prevStrong == nextStrong -> prevStrong
                prevStrong != null -> prevStrong
                nextStrong != null -> nextStrong
                else -> ScriptFont.ENGLISH
            }
            for (k in i until j) kinds[k] = chosen
            i = j
        }
        val runs = mutableListOf<ScriptRun>()
        var start = 0
        for (k in 1..n) {
            if (k == n || kinds[k] != kinds[start]) {
                runs.add(ScriptRun(start, k, kinds[start] ?: ScriptFont.ENGLISH))
                start = k
            }
        }
        return runs
    }

    /** [text] with each Latin run in [english] and each Persian/Arabic run in [persian]. */
    fun scriptAnnotated(text: String, english: FontFamily, persian: FontFamily): AnnotatedString {
        val runs = scriptRuns(text)
        if (runs.size <= 1) {
            val family = if (runs.firstOrNull()?.font == ScriptFont.PERSIAN) persian else english
            return AnnotatedString(text, SpanStyle(fontFamily = family))
        }
        val builder = AnnotatedString.Builder(text.length)
        for (run in runs) {
            val family = if (run.font == ScriptFont.PERSIAN) persian else english
            builder.pushStyle(SpanStyle(fontFamily = family))
            builder.append(text.substring(run.start, run.end))
            builder.pop()
        }
        return builder.toAnnotatedString()
    }
}

/** Font chosen in Settings -> Font -> English font. */
val LocalEnglishFontFamily = staticCompositionLocalOf<FontFamily> { FontFamily.SansSerif }

/** Font chosen in Settings -> Font -> Persian / Arabic font. */
val LocalPersianFontFamily = staticCompositionLocalOf<FontFamily> { FontFamily.SansSerif }
