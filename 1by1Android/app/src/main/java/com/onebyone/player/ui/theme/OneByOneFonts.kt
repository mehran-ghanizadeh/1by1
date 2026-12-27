package com.onebyone.player.ui.theme

import android.content.Context
import android.graphics.Typeface
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import java.util.concurrent.ConcurrentHashMap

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

    data class FontAssetSpec(
        val regular: String,
        val bold: String,
    )

    private val ASSET_MAP: Map<String, FontAssetSpec> = mapOf(
        "Open Sans" to FontAssetSpec("fonts/OpenSans-Regular.ttf", "fonts/OpenSans-Bold.ttf"),
        "Google Sans" to FontAssetSpec("fonts/GoogleSans-Regular.ttf", "fonts/GoogleSans-Bold.ttf"),
        "Calibri" to FontAssetSpec("fonts/Calibri-Regular.ttf", "fonts/Calibri-Bold.ttf"),
        "Verdana" to FontAssetSpec("fonts/Verdana-Regular.ttf", "fonts/Verdana-Bold.ttf"),
        "Vazirmatn" to FontAssetSpec("fonts/Vazirmatn-Regular.ttf", "fonts/Vazirmatn-Bold.ttf"),
        "Alibaba" to FontAssetSpec("fonts/Alibaba-Regular.ttf", "fonts/Alibaba-Bold.ttf"),
        "Estedad" to FontAssetSpec("fonts/Estedad-Regular.ttf", "fonts/Estedad-Bold.ttf"),
        "Samim" to FontAssetSpec("fonts/Samim-Regular.ttf", "fonts/Samim-Bold.ttf"),
        "Parastoo" to FontAssetSpec("fonts/Parastoo-Regular.ttf", "fonts/Parastoo-Bold.ttf"),
        "Sahel" to FontAssetSpec("fonts/Sahel-Regular.ttf", "fonts/Sahel-Bold.ttf"),
    )

    fun assetSpecFor(fontName: String): FontAssetSpec? = ASSET_MAP[fontName]

    fun allBundledAssetPaths(): List<String> =
        ASSET_MAP.values.flatMap { listOf(it.regular, it.bold) }

    private val familyCache = ConcurrentHashMap<String, FontFamily>()
    private val typefaceCache = ConcurrentHashMap<String, Typeface>()

    /**
     * Compose FontFamily for one selectable font name, loaded straight from the bundled asset
     * (regular + bold). "System" (or an unknown name) resolves to the platform sans-serif.
     */
    fun fontFamilyFor(context: Context, fontName: String): FontFamily {
        val spec = ASSET_MAP[fontName] ?: return FontFamily.SansSerif
        familyCache[fontName]?.let { return it }
        val family = try {
            val assets = context.assets
            // Fail fast (and fall back) if an asset is missing instead of failing later during layout.
            assets.open(spec.regular).close()
            assets.open(spec.bold).close()
            FontFamily(
                Font(spec.regular, assets, FontWeight.Normal),
                Font(spec.bold, assets, FontWeight.Bold),
            )
        } catch (_: Throwable) {
            FontFamily.SansSerif
        }
        familyCache[fontName] = family
        return family
    }

    /** Platform Typeface (regular or bold) for canvas / notification drawing. */
    fun typefaceFor(context: Context, fontName: String, bold: Boolean): Typeface {
        val spec = ASSET_MAP[fontName]
        val base: Typeface = if (spec == null) {
            Typeface.SANS_SERIF
        } else {
            val path = if (bold) spec.bold else spec.regular
            typefaceCache[path] ?: try {
                Typeface.createFromAsset(context.assets, path).also { typefaceCache[path] = it }
            } catch (_: Throwable) {
                Typeface.SANS_SERIF
            }
        }
        // Bundled bold files are already bold; only synthesise bold for the system font.
        return if (bold && spec == null) Typeface.create(base, Typeface.BOLD) else base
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
