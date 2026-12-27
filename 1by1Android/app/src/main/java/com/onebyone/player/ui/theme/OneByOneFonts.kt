package com.onebyone.player.ui.theme

import android.content.Context
import android.graphics.Typeface
import android.graphics.fonts.Font
import android.graphics.fonts.FontFamily as AndroidFontFamily
import android.graphics.fonts.FontStyle
import android.os.Build
import androidx.compose.ui.text.font.FontFamily
import java.util.concurrent.ConcurrentHashMap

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

    private val cache = ConcurrentHashMap<String, FontFamily>()

    /**
     * Builds a combined FontFamily that renders Latin characters using [englishFont]
     * and falls back to [persianFont] for Persian/Arabic script (API 29+ CustomFallbackBuilder).
     */
    fun buildCombinedFontFamily(
        context: Context,
        englishFont: String,
        persianFont: String,
    ): FontFamily {
        val key = "$englishFont|$persianFont"
        cache[key]?.let { return it }

        val enSpec = ASSET_MAP[englishFont]
        val faSpec = ASSET_MAP[persianFont]

        if (enSpec == null && faSpec == null) {
            return FontFamily.Default
        }

        val resolved: FontFamily = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            try {
                val assets = context.assets
                val primarySpec = enSpec ?: faSpec!!
                val primaryFamily = AndroidFontFamily.Builder(
                    Font.Builder(assets, primarySpec.regular)
                        .setWeight(FontStyle.FONT_WEIGHT_NORMAL)
                        .setSlant(FontStyle.FONT_SLANT_UPRIGHT)
                        .build()
                ).addFont(
                    Font.Builder(assets, primarySpec.bold)
                        .setWeight(FontStyle.FONT_WEIGHT_BOLD)
                        .setSlant(FontStyle.FONT_SLANT_UPRIGHT)
                        .build()
                ).build()

                val builder = Typeface.CustomFallbackBuilder(primaryFamily)
                if (enSpec != null && faSpec != null) {
                    val fallbackFamily = AndroidFontFamily.Builder(
                        Font.Builder(assets, faSpec.regular)
                            .setWeight(FontStyle.FONT_WEIGHT_NORMAL)
                            .setSlant(FontStyle.FONT_SLANT_UPRIGHT)
                            .build()
                    ).addFont(
                        Font.Builder(assets, faSpec.bold)
                            .setWeight(FontStyle.FONT_WEIGHT_BOLD)
                            .setSlant(FontStyle.FONT_SLANT_UPRIGHT)
                            .build()
                    ).build()
                    builder.addCustomFallback(fallbackFamily)
                }
                builder.setSystemFallback("sans-serif")
                FontFamily(builder.build())
            } catch (_: Throwable) {
                buildLegacyFontFamily(context, enSpec ?: faSpec!!)
            }
        } else {
            buildLegacyFontFamily(context, enSpec ?: faSpec!!)
        }

        cache[key] = resolved
        return resolved
    }

    private fun buildLegacyFontFamily(context: Context, spec: FontAssetSpec): FontFamily {
        return try {
            FontFamily(Typeface.createFromAsset(context.assets, spec.regular))
        } catch (_: Throwable) {
            FontFamily.Default
        }
    }
}
