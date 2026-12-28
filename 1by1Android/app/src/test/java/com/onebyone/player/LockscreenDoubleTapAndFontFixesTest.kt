package com.onebyone.player

import androidx.compose.ui.text.font.FontFamily
import com.onebyone.player.ui.theme.OneByOneFonts
import com.onebyone.player.ui.theme.ScriptFont
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** v1.0.11: lockscreen single instance, double-tap exit, font selection propagation, popup font dropdowns. */
class LockscreenDoubleTapAndFontFixesTest {

    private fun mainRoot(): File {
        val candidates = listOf(File("src/main"), File("app/src/main"), File("../app/src/main"))
        return candidates.firstOrNull { it.isDirectory }
            ?: throw AssertionError("src/main not found from " + File(".").absolutePath)
    }

    private fun src(rel: String): String = File(mainRoot(), rel).readText()

    private fun lockscreenManifestBlock(): String {
        val m = src("AndroidManifest.xml")
        val start = m.indexOf(".LockscreenCassetteActivity")
        assertTrue("LockscreenCassetteActivity missing from manifest", start >= 0)
        val end = m.indexOf("/>", start)
        return m.substring(start, end)
    }

    // ---------------- 1. lockscreen single instance ----------------

    @Test
    fun lockscreenActivityIsSingleInstanceInItsOwnTaskAndExcludedFromRecents() {
        val block = lockscreenManifestBlock()
        assertTrue(block.contains("android:launchMode=\"singleInstance\""))
        assertFalse(block.contains("android:launchMode=\"singleTop\""))
        assertTrue(block.contains("android:taskAffinity=\"\${applicationId}.lockscreen\""))
        assertTrue(block.contains("android:excludeFromRecents=\"true\""))
        assertTrue(block.contains("android:showOnLockScreen=\"true\""))
    }

    @Test
    fun everyLockscreenLaunchGoesThroughTheSingleInstanceLauncher() {
        val service = src("java/com/onebyone/player/audio/PlaybackService.kt")
        val main = src("java/com/onebyone/player/MainActivity.kt")
        assertTrue(service.contains("LockscreenCassetteActivity.launch(this@PlaybackService)"))
        assertTrue(main.contains("LockscreenCassetteActivity.launch(this)"))
        val direct = Regex("startActivity\\(\\s*Intent\\([^)]*LockscreenCassetteActivity")
        assertFalse("service must not start the lockscreen activity directly", direct.containsMatchIn(service))
        assertFalse("MainActivity must not start the lockscreen activity directly", direct.containsMatchIn(main))
        assertTrue(service.contains("Intent.ACTION_SCREEN_OFF"))
        assertTrue(service.contains("Intent.ACTION_SCREEN_ON"))
    }

    @Test
    fun launcherFlagsReuseTheExistingInstanceAndSkipWhenAlreadyVisible() {
        val lock = src("java/com/onebyone/player/LockscreenCassetteActivity.kt")
        val flags = lock.substring(lock.indexOf("const val LAUNCH_FLAGS"), lock.indexOf("fun launchIntent"))
        for (f in listOf(
            "FLAG_ACTIVITY_NEW_TASK",
            "FLAG_ACTIVITY_SINGLE_TOP",
            "FLAG_ACTIVITY_CLEAR_TOP",
            "FLAG_ACTIVITY_REORDER_TO_FRONT",
        )) {
            assertTrue("missing $f", flags.contains(f))
        }
        val launch = lock.substring(lock.indexOf("fun launch(context: Context)"))
        assertTrue(launch.contains("if (isInstanceResumed()) return"))
        assertTrue(launch.contains("context.startActivity(launchIntent(context))"))
        assertTrue(lock.contains("override fun onNewIntent(intent: Intent)"))
    }

    @Test
    fun lockscreenClosesWithFinishAndRemoveTaskOnUnlockAndDismiss() {
        val lock = src("java/com/onebyone/player/LockscreenCassetteActivity.kt")
        assertTrue(lock.contains("Intent.ACTION_USER_PRESENT"))
        assertTrue(lock.contains("finishAndRemoveTask()"))
        val receiver = lock.substring(lock.indexOf("private val unlockReceiver"), lock.indexOf("override fun onCreate"))
        assertTrue(receiver.contains("dismissLockscreen()"))
        assertTrue(lock.contains("onDismiss = { dismissLockscreen() }"))
        val plainFinishes = Regex("(?<![A-Za-z])finish\\(\\)").findAll(lock).count()
        assertEquals("unexpected plain finish() calls", 1, plainFinishes)
    }

    // ---------------- 2. double-tap exit ----------------

    @Test
    fun expandedCassetteExitsOnlyOnDoubleTap() {
        val ms = src("java/com/onebyone/player/ui/MainScreen.kt")
        assertFalse(
            "expanded cassette body must not collapse on a single tap",
            ms.contains(".flatClickable { cassetteExpanded = false }"),
        )
        assertTrue(ms.contains("detectTapGestures(onDoubleTap = { cassetteExpanded = false })"))
        val idx = ms.indexOf("detectTapGestures(onDoubleTap = { cassetteExpanded = false })")
        val call = ms.substring(idx, ms.indexOf(")", idx + "detectTapGestures(".length) + 1)
        assertFalse("no single-tap exit handler", call.contains("onTap"))
    }

    @Test
    fun transportControlsAndMiniCassetteStillUseSingleTap() {
        val ms = src("java/com/onebyone/player/ui/MainScreen.kt")
        assertTrue(ms.contains("cassetteExpanded = true"))
        assertTrue(ms.contains("BackPressPolicy.Action.CollapseCassette"))
        val lock = src("java/com/onebyone/player/LockscreenCassetteActivity.kt")
        assertTrue(lock.contains("WinIconButton(WinIcons.Prev, \"Previous\", onPrevious"))
        assertTrue(lock.contains("onTogglePlayPause,"))
    }

    // ---------------- 3. font selection propagation ----------------

    @Test
    fun mainActivityThemeFollowsTheApplicationSettingsFlow() {
        val main = src("java/com/onebyone/player/MainActivity.kt")
        assertTrue(main.contains("val settingsState by app.settingsFlow.collectAsState()"))
        assertTrue(main.contains("remember(settingsState.englishFont)"))
        assertTrue(main.contains("remember(settingsState.persianFont)"))
        assertTrue(main.contains("persianFontFamily = persianFontFamily"))
        assertTrue(main.contains("onSelectEnglishFont = { font -> updateSettings { copy(englishFont = font) } }"))
        assertTrue(main.contains("onSelectPersianFont = { font -> updateSettings { copy(persianFont = font) } }"))
    }

    @Test
    fun fontLocalsNotifyReadersWhenTheSelectedFontChanges() {
        val fonts = src("java/com/onebyone/player/ui/theme/OneByOneFonts.kt")
        assertTrue(fonts.contains("val LocalEnglishFontFamily = compositionLocalOf<FontFamily>"))
        assertTrue(fonts.contains("val LocalPersianFontFamily = compositionLocalOf<FontFamily>"))
        assertFalse(fonts.contains("staticCompositionLocalOf"))
        val theme = src("java/com/onebyone/player/ui/theme/OneByOneTheme.kt")
        assertTrue(theme.contains("LocalEnglishFontFamily provides fontFamily"))
        assertTrue(theme.contains("LocalPersianFontFamily provides persianFontFamily"))
        val appText = src("java/com/onebyone/player/ui/theme/AppText.kt")
        assertTrue(appText.contains("LocalEnglishFontFamily.current"))
        assertTrue(appText.contains("LocalPersianFontFamily.current"))
    }

    @Test
    fun selectingDifferentFontsResolvesToDistinctFamiliesForEachScript() {
        val english = OneByOneFonts.ENGLISH_OPTIONS.map { OneByOneFonts.fontFamilyFor(it) }
        val persian = OneByOneFonts.PERSIAN_OPTIONS.map { OneByOneFonts.fontFamilyFor(it) }
        assertEquals(english.size, english.toSet().size)
        assertEquals(persian.size, persian.toSet().size)

        for (en in OneByOneFonts.ENGLISH_OPTIONS) {
            for (fa in OneByOneFonts.PERSIAN_OPTIONS) {
                val enFamily = OneByOneFonts.fontFamilyFor(en)
                val faFamily = OneByOneFonts.fontFamilyFor(fa)
                val latin = OneByOneFonts.scriptAnnotated("Track 01.mp3", enFamily, faFamily)
                val farsi = OneByOneFonts.scriptAnnotated("\u0634\u0628 \u0647\u0627\u06cc \u062a\u0647\u0631\u0627\u0646", enFamily, faFamily)
                assertEquals("$en/$fa latin", enFamily, latin.spanStyles.first().item.fontFamily)
                assertEquals("$en/$fa persian", faFamily, farsi.spanStyles.first().item.fontFamily)
            }
        }
        assertEquals(ScriptFont.ENGLISH, OneByOneFonts.scriptRuns("Track").single().font)
        assertNotEquals(FontFamily.SansSerif, OneByOneFonts.fontFamilyFor("Verdana"))
        assertNotEquals(OneByOneFonts.fontFamilyFor("Verdana"), OneByOneFonts.fontFamilyFor("Calibri"))
        assertNotEquals(OneByOneFonts.fontFamilyFor("Sahel"), OneByOneFonts.fontFamilyFor("Samim"))
    }

    @Test
    fun fontChoicesArePersistedByTheRepository() {
        val repo = src("java/com/onebyone/player/data/SettingsRepository.kt")
        assertTrue(repo.contains("putString(KEY_ENGLISH_FONT, settings.englishFont)"))
        assertTrue(repo.contains("putString(KEY_PERSIAN_FONT, settings.persianFont)"))
        assertTrue(repo.contains("englishFont = prefs.getString(KEY_ENGLISH_FONT"))
        assertTrue(repo.contains("persianFont = prefs.getString(KEY_PERSIAN_FONT"))
        val app = src("java/com/onebyone/player/OneByOneApplication.kt")
        assertTrue(app.contains("_settingsFlow.value = next"))
    }

    // ---------------- 4. popup font dropdowns ----------------

    @Test
    fun fontDropdownsOpenAsPopupOverlaysLikeTheColourThemeDropdown() {
        val sheet = src("java/com/onebyone/player/ui/components/SettingsSheet.kt")
        val start = sheet.indexOf("private fun FontDropdownRow(")
        assertTrue(start >= 0)
        val end = sheet.indexOf("private fun FolderMidiSection(", start)
        val body = sheet.substring(start, end)
        assertTrue("font dropdown must use DropdownMenu popup", body.contains("DropdownMenu("))
        assertFalse("font dropdown must not expand inline and push content down", body.contains("if (expanded) {"))
        assertTrue(body.contains("onDismissRequest = { expanded = false }"))
        assertTrue(body.contains("onSelect(opt)"))
        assertTrue(sheet.contains("FontDropdownRow(\"English font\", settings.englishFont"))
        assertTrue(sheet.contains("FontDropdownRow(\"Persian / Arabic font\", settings.persianFont"))
        val colourStart = sheet.indexOf("private fun ColourDropdownRow(")
        assertTrue(sheet.substring(colourStart).contains("DropdownMenu("))
    }
}
