package com.onebyone.player

import com.onebyone.player.ui.theme.OneByOneThemes
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class OneByOneThemesTest {

    @Test
    fun catalogHasAllThirteenThemesInExactOrder() {
        val expected = listOf(
            "System",
            "Dark",
            "Light",
            "VS Dark+",
            "Monokai",
            "One Dark Pro",
            "Dracula",
            "Blazer",
            "QB64 Super Dark Blue",
            "Nord",
            "Ubuntu",
            "VS Blue",
            "VS Light",
        )
        assertEquals(13, OneByOneThemes.CATALOG.size)
        assertEquals(expected, OneByOneThemes.CATALOG.map { it.name })
    }

    @Test
    fun systemThemeFollowsOsDarkMode() {
        val darkResolved = OneByOneThemes.resolve("System", systemIsDark = true)
        val lightResolved = OneByOneThemes.resolve("System", systemIsDark = false)
        assertEquals(OneByOneThemes.DARK, darkResolved)
        assertEquals(OneByOneThemes.LIGHT, lightResolved)
        assertTrue(darkResolved.isDark)
        assertFalse(lightResolved.isDark)
    }

    @Test
    fun sanitizeThemeNameIsCaseInsensitiveAndFallsBackToSystem() {
        assertEquals("Dracula", OneByOneThemes.sanitizeName("  dracula "))
        assertEquals("VS Dark+", OneByOneThemes.sanitizeName("vs dark+"))
        assertEquals("System", OneByOneThemes.sanitizeName("UnknownTheme"))
        assertEquals("System", OneByOneThemes.sanitizeName(null))
    }

    @Test
    fun exactHexPalettesMatch1by1Rust() {
        val dracula = OneByOneThemes.resolve("Dracula", systemIsDark = false)
        assertEquals(0x21222C, dracula.bgHex)
        assertEquals(0xF8F8F2, dracula.fgHex)
        assertEquals(0xBD93F9, dracula.accentHex)

        val nord = OneByOneThemes.resolve("Nord", systemIsDark = false)
        assertEquals(0x242933, nord.bgHex)
        assertEquals(0x88C0D0, nord.accentHex)

        val vsLight = OneByOneThemes.resolve("VS Light", systemIsDark = true)
        assertEquals(0xF3F3F3, vsLight.bgHex)
        assertEquals(0x005FB8, vsLight.accentHex)
        assertFalse(vsLight.isDark)
    }
}
