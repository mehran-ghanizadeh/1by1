package com.onebyone.player.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.sp

/**
 * Palette tokens identical to 1by1Rust src/ui/theme.rs:
 * bg = background, fg = text, subtle = borders / slider tracks, hover = alternate surface, accent.
 */
data class OneByOnePalette(
    val bgHex: Int,
    val fgHex: Int,
    val subtleHex: Int,
    val hoverHex: Int,
    val accentHex: Int,
    val isDark: Boolean,
) {
    val bg: Color get() = Color(0xFF000000.toInt() or bgHex)
    val fg: Color get() = Color(0xFF000000.toInt() or fgHex)
    val subtle: Color get() = Color(0xFF000000.toInt() or subtleHex)
    val hover: Color get() = Color(0xFF000000.toInt() or hoverHex)
    val accent: Color get() = Color(0xFF000000.toInt() or accentHex)

    val border: Color get() = subtle
    val muted: Color get() = fg.copy(alpha = 0.65f)
    val onAccent: Color get() = if (luminance(accentHex) > 0.52f) Color(0xFF141414) else Color.White

    private fun luminance(hex: Int): Float {
        val r = ((hex shr 16) and 0xFF) / 255f
        val g = ((hex shr 8) and 0xFF) / 255f
        val b = (hex and 0xFF) / 255f
        return 0.299f * r + 0.587f * g + 0.114f * b
    }
}

data class ThemeCatalogEntry(
    val name: String,
    val isDark: Boolean,
    val palette: OneByOnePalette?,
)

object OneByOneThemes {
    val DARK = OneByOnePalette(
        bgHex = 0x2B2B2E,
        fgHex = 0xE6E6E6,
        subtleHex = 0x45454B,
        hoverHex = 0x3A3A40,
        accentHex = 0x8A63D2,
        isDark = true,
    )

    val LIGHT = OneByOnePalette(
        bgHex = 0xFAFAFA,
        fgHex = 0x1F1F1F,
        subtleHex = 0xD0D0D6,
        hoverHex = 0xE9E9EE,
        accentHex = 0x8A63D2,
        isDark = false,
    )

    val CATALOG: List<ThemeCatalogEntry> = listOf(
        ThemeCatalogEntry("System", isDark = true, palette = null),
        ThemeCatalogEntry("Dark", isDark = true, palette = null),
        ThemeCatalogEntry("Light", isDark = false, palette = null),
        ThemeCatalogEntry("VS Dark+", true, OneByOnePalette(0x181818, 0xD4D4D4, 0x333333, 0x282828, 0x007ACC, true)),
        ThemeCatalogEntry("Monokai", true, OneByOnePalette(0x1E1F1C, 0xF8F8F2, 0x414339, 0x34352E, 0xA6E22E, true)),
        ThemeCatalogEntry("One Dark Pro", true, OneByOnePalette(0x21252B, 0xABB2BF, 0x3B4048, 0x313640, 0x61AFEF, true)),
        ThemeCatalogEntry("Dracula", true, OneByOnePalette(0x21222C, 0xF8F8F2, 0x44475A, 0x343746, 0xBD93F9, true)),
        ThemeCatalogEntry("Blazer", true, OneByOnePalette(0x09121C, 0xD9E6F2, 0x20374F, 0x16293D, 0x7A7AB8, true)),
        ThemeCatalogEntry("QB64 Super Dark Blue", true, OneByOnePalette(0x000027, 0xD4D4D4, 0x1C2A52, 0x0D1440, 0x007ACC, true)),
        ThemeCatalogEntry("Nord", true, OneByOnePalette(0x242933, 0xD8DEE9, 0x434C5E, 0x3B4252, 0x88C0D0, true)),
        ThemeCatalogEntry("Ubuntu", true, OneByOnePalette(0x300A24, 0xD4D4D4, 0x632550, 0x4A1438, 0xE95420, true)),
        ThemeCatalogEntry("VS Blue", false, OneByOnePalette(0xCBD6EC, 0x1B1B1B, 0x9AAED4, 0xBCCAE6, 0x3E5896, false)),
        ThemeCatalogEntry("VS Light", false, OneByOnePalette(0xF3F3F3, 0x1E1E1E, 0xD0D0D0, 0xE0E0E0, 0x005FB8, false)),
    )

    fun canonicalName(name: String?): String? {
        val trimmed = name?.trim() ?: return null
        return CATALOG.firstOrNull { it.name.equals(trimmed, ignoreCase = true) }?.name
    }

    fun sanitizeName(name: String?): String = canonicalName(name) ?: "System"

    fun resolve(preference: String?, systemIsDark: Boolean): OneByOnePalette {
        return when (val canonical = sanitizeName(preference)) {
            "Light" -> LIGHT
            "Dark" -> DARK
            "System" -> if (systemIsDark) DARK else LIGHT
            else -> CATALOG.firstOrNull { it.name == canonical }?.palette ?: DARK
        }
    }
}

val LocalOneByOnePalette = staticCompositionLocalOf { OneByOneThemes.DARK }
val LocalUiScale = staticCompositionLocalOf { 1.0f }

/**
 * 1 rem in 1by1Rust is 16 px at 100 % zoom, and the zoom setting scales the rem size.
 * Here the UI scale (80 %..140 %) scales the Compose density, so every dp AND sp dimension
 * scales together exactly like the Windows zoom.
 */
@Composable
fun OneByOneTheme(
    themeName: String,
    fontFamily: FontFamily,
    persianFontFamily: FontFamily = fontFamily,
    uiScale: Float,
    content: @Composable () -> Unit,
) {
    val systemDark = isSystemInDarkTheme()
    val palette = OneByOneThemes.resolve(themeName, systemDark)
    val scale = uiScale.coerceIn(0.8f, 1.4f)
    val baseDensity = LocalDensity.current

    val colorScheme = if (palette.isDark) {
        darkColorScheme(
            primary = palette.accent,
            onPrimary = palette.onAccent,
            background = palette.bg,
            onBackground = palette.fg,
            surface = palette.bg,
            onSurface = palette.fg,
            surfaceVariant = palette.hover,
            onSurfaceVariant = palette.muted,
            outline = palette.border,
        )
    } else {
        lightColorScheme(
            primary = palette.accent,
            onPrimary = palette.onAccent,
            background = palette.bg,
            onBackground = palette.fg,
            surface = palette.bg,
            onSurface = palette.fg,
            surfaceVariant = palette.hover,
            onSurfaceVariant = palette.muted,
            outline = palette.border,
        )
    }

    fun style(size: Float, weight: FontWeight = FontWeight.Normal) = TextStyle(
        fontFamily = fontFamily,
        fontWeight = weight,
        fontSize = size.sp,
    )

    // Sizes follow the rem sizes used by 1by1Rust (0.75 rem = 12, 0.78125 rem = 12.5, 0.8125 rem = 13).
    // Every style carries the selected font, so any Material component that reads the typography
    // (or a Surface/Scaffold providing bodyLarge as LocalTextStyle) uses the chosen font too.
    val typography = Typography(
        displayLarge = style(57f),
        displayMedium = style(45f),
        displaySmall = style(36f),
        headlineLarge = style(32f),
        headlineMedium = style(28f),
        headlineSmall = style(24f),
        titleLarge = style(18f, FontWeight.SemiBold),
        titleMedium = style(15f, FontWeight.SemiBold),
        titleSmall = style(13f, FontWeight.SemiBold),
        bodyLarge = style(13f),
        bodyMedium = style(12.5f),
        bodySmall = style(12f),
        labelLarge = style(13f, FontWeight.Medium),
        labelMedium = style(12f, FontWeight.Medium),
        labelSmall = style(11f),
    )

    CompositionLocalProvider(
        LocalOneByOnePalette provides palette,
        LocalUiScale provides scale,
        LocalDensity provides Density(baseDensity.density * scale, baseDensity.fontScale),
    ) {
        MaterialTheme(
            colorScheme = colorScheme,
            typography = typography,
        ) {
            CompositionLocalProvider(
                LocalEnglishFontFamily provides fontFamily,
                LocalPersianFontFamily provides persianFontFamily,
                LocalTextStyle provides LocalTextStyle.current.copy(fontFamily = fontFamily),
                content = content,
            )
        }
    }
}

