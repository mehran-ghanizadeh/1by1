package com.onebyone.player

import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontListFontFamily
import androidx.compose.ui.text.font.ResourceFont
import com.onebyone.player.model.ListItemHeight
import com.onebyone.player.model.PlayerSettings
import com.onebyone.player.ui.theme.OneByOneFonts
import com.onebyone.player.ui.theme.ScriptFont
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.security.MessageDigest

class FontSelectionAndItemHeightTest {

    private fun resFontDir(): File {
        val candidates = listOf(
            File("src/main/res/font"),
            File("app/src/main/res/font"),
            File("../app/src/main/res/font"),
        )
        return candidates.firstOrNull { it.isDirectory }
            ?: throw AssertionError("res/font dir not found from " + File(".").absolutePath)
    }

    private fun javaRootDir(): File {
        val candidates = listOf(
            File("src/main/java/com/onebyone/player"),
            File("app/src/main/java/com/onebyone/player"),
            File("../app/src/main/java/com/onebyone/player"),
        )
        return candidates.firstOrNull { it.isDirectory }
            ?: throw AssertionError("java root dir not found from " + File(".").absolutePath)
    }

    private fun sha(f: File): String =
        MessageDigest.getInstance("SHA-256").digest(f.readBytes()).joinToString("") { "%02x".format(it) }

    private fun isTrueType(f: File): Boolean {
        val h = f.readBytes().take(4).map { it.toInt() and 0xFF }
        // 0x00010000 (TrueType outlines) or 'OTTO'
        return (h[0] == 0 && h[1] == 1 && h[2] == 0 && h[3] == 0) ||
            (h[0] == 'O'.code && h[1] == 'T'.code && h[2] == 'T'.code && h[3] == 'O'.code)
    }

    @Test
    fun everySelectableFontHasItsOwnRealBundledResourceFile() {
        val dir = resFontDir()
        val hashes = mutableMapOf<String, String>()
        val selectable = (OneByOneFonts.ENGLISH_OPTIONS + OneByOneFonts.PERSIAN_OPTIONS).filter { it != OneByOneFonts.SYSTEM }.distinct()
        assertEquals(10, selectable.size)
        for (name in selectable) {
            val spec = OneByOneFonts.resourceSpecFor(name)
            assertNotNull("no resource mapping for $name", spec)
            for (fileName in listOf(spec!!.regularFile, spec.boldFile)) {
                val f = File(dir, fileName)
                assertTrue("missing font resource $fileName for $name", f.isFile)
                assertTrue("font resource $fileName too small", f.length() > 10_000)
                assertTrue("font resource $fileName is not a TTF/OTF", isTrueType(f))
                hashes[fileName] = sha(f)
            }
        }
        // Regular faces of different families must be distinct files (no name mapped to the same font).
        val regularHashes = selectable.map { sha(File(dir, OneByOneFonts.resourceSpecFor(it)!!.regularFile)) }
        assertEquals("two selectable fonts share the same file", regularHashes.size, regularHashes.toSet().size)
    }

    @Test
    fun everySelectableFontResolvesToDistinctResourceFontFamily() {
        val selectable = (OneByOneFonts.ENGLISH_OPTIONS + OneByOneFonts.PERSIAN_OPTIONS)
            .filter { it != OneByOneFonts.SYSTEM }
            .distinct()
        val families = selectable.map { name ->
            val family = OneByOneFonts.fontFamilyFor(name)
            assertNotEquals("$name must not fall back to SansSerif", FontFamily.SansSerif, family)
            assertTrue("$name must be a FontListFontFamily", family is FontListFontFamily)
            val fonts = (family as FontListFontFamily).fonts
            assertTrue("$name must provide at least Regular and Bold", fonts.size >= 2)
            assertTrue(
                "$name must use ResourceFont (res/font/) rather than AndroidAssetFont",
                fonts.all { it is ResourceFont },
            )
            family
        }
        assertEquals("all 10 selectable fonts must produce distinct FontFamily instances", selectable.size, families.toSet().size)
        assertEquals(FontFamily.SansSerif, OneByOneFonts.fontFamilyFor(OneByOneFonts.SYSTEM))
    }

    @Test
    fun uiFilesNeverImportMaterial3TextDirectly() {
        val uiRoot = File(javaRootDir(), "ui")
        val offenders = uiRoot.walkTopDown()
            .filter { it.isFile && it.extension == "kt" }
            .filter { it.readText().contains("import androidx.compose.material3.Text") }
            .map { it.name }
            .toList()
        assertTrue("UI files must use com.onebyone.player.ui.theme.Text, found material3.Text in: $offenders", offenders.isEmpty())
    }

    @Test
    fun oneByOneFontsDoesNotUseBrokenAssetFontLoader() {
        val src = File(javaRootDir(), "ui/theme/OneByOneFonts.kt").readText()
        assertFalse("OneByOneFonts must not use context.assets / AndroidAssetFont", src.contains("context.assets"))
        assertTrue("OneByOneFonts must load fonts via R.font resources", src.contains("R.font.open_sans_regular"))
        assertTrue("OneByOneFonts must load Persian fonts via R.font resources", src.contains("R.font.vazirmatn_regular"))
    }

    @Test
    fun systemOptionIsTheOnlyOneWithoutBundledFile() {
        assertTrue(OneByOneFonts.ENGLISH_OPTIONS.contains(OneByOneFonts.SYSTEM))
        assertTrue(OneByOneFonts.PERSIAN_OPTIONS.contains(OneByOneFonts.SYSTEM))
        assertEquals(null, OneByOneFonts.resourceSpecFor(OneByOneFonts.SYSTEM))
    }

    @Test
    fun latinTextUsesEnglishFont() {
        val runs = OneByOneFonts.scriptRuns("Haydeh - 01 Song.mp3")
        assertEquals(1, runs.size)
        assertEquals(ScriptFont.ENGLISH, runs[0].font)
    }

    @Test
    fun persianTextUsesPersianFont() {
        val text = "شب‌های تهران"
        val runs = OneByOneFonts.scriptRuns(text)
        assertEquals(1, runs.size)
        assertEquals(ScriptFont.PERSIAN, runs[0].font)
        assertEquals(0, runs[0].start)
        assertEquals(text.length, runs[0].end)
    }

    @Test
    fun mixedTextSplitsLatinAndPersianRuns() {
        val text = "1by1 Player — صدای موسیقی فارسی 123"
        val runs = OneByOneFonts.scriptRuns(text)
        assertTrue("expected several runs, got $runs", runs.size >= 2)
        val latin = runs.first { text.substring(it.start, it.end).contains("Player") }
        val persian = runs.first { text.substring(it.start, it.end).contains("فارسی") }
        assertEquals(ScriptFont.ENGLISH, latin.font)
        assertEquals(ScriptFont.PERSIAN, persian.font)
        // Runs cover the whole string without gaps or overlaps.
        assertEquals(0, runs.first().start)
        assertEquals(text.length, runs.last().end)
        for (i in 1 until runs.size) assertEquals(runs[i - 1].end, runs[i].start)
    }

    @Test
    fun persianDigitsAndPunctuationStayWithPersianRun() {
        val text = "آهنگ ۱۲"
        val runs = OneByOneFonts.scriptRuns(text)
        assertEquals(1, runs.size)
        assertEquals(ScriptFont.PERSIAN, runs[0].font)
    }

    @Test
    fun emptyTextHasNoRuns() {
        assertTrue(OneByOneFonts.scriptRuns("").isEmpty())
    }

    @Test
    fun itemHeightDefaultsTo100() {
        assertEquals(100, PlayerSettings().listItemHeightPct)
        assertEquals(29f, ListItemHeight.rowHeightDp(100), 0.001f)
    }

    @Test
    fun itemHeightIsClampedTo50Through200() {
        assertEquals(50, ListItemHeight.sanitize(10))
        assertEquals(50, ListItemHeight.sanitize(50))
        assertEquals(200, ListItemHeight.sanitize(200))
        assertEquals(200, ListItemHeight.sanitize(999))
        assertEquals(14.5f, ListItemHeight.rowHeightDp(50), 0.001f)
        assertEquals(58f, ListItemHeight.rowHeightDp(200), 0.001f)
    }

    @Test
    fun itemHeightSnapsToFivePercentSteps() {
        assertEquals(105, ListItemHeight.sanitize(103f))
        assertEquals(100, ListItemHeight.sanitize(102f))
        assertEquals(75, ListItemHeight.sanitize(76.2f))
        assertEquals(100, ListItemHeight.sanitize(Float.NaN))
    }

    @Test
    fun itemHeightSurvivesSaveLoadRoundTrip() {
        // Mirrors SettingsRepository: sanitize on save, store as int, sanitize on load.
        val stored = mutableMapOf<String, Int>()
        fun save(s: PlayerSettings) { stored["list_item_height_pct"] = ListItemHeight.sanitize(s.listItemHeightPct) }
        fun load(): Int = ListItemHeight.sanitize(stored["list_item_height_pct"] ?: ListItemHeight.DEFAULT)

        assertEquals(100, load())
        save(PlayerSettings().copy(listItemHeightPct = 135))
        assertEquals(135, load())
        save(PlayerSettings().copy(listItemHeightPct = 240))
        assertEquals(200, load())
        save(PlayerSettings().copy(listItemHeightPct = 20))
        assertEquals(50, load())
        assertNotEquals(100, load())
    }

    @Test
    fun repositoryPersistsItemHeight() {
        val repo = File("src/main/java/com/onebyone/player/data/SettingsRepository.kt").takeIf { it.isFile }
            ?: File("app/src/main/java/com/onebyone/player/data/SettingsRepository.kt")
        val src = repo.readText()
        assertTrue(src.contains("putInt(KEY_LIST_ITEM_HEIGHT"))
        assertTrue(src.contains("prefs.getInt(KEY_LIST_ITEM_HEIGHT"))
    }
}
