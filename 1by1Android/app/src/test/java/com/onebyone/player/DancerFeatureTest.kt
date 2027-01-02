package com.onebyone.player

import com.onebyone.player.model.PlayerSettings
import com.onebyone.player.ui.dancer.DancerCatalog
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** v1.0.12: 9 normalized 30-frame animated dancers, popup dropdown + preview, speed-scaled animation, mini cassette preserved. */
class DancerFeatureTest {

    private fun mainRoot(): File {
        val candidates = listOf(File("src/main"), File("app/src/main"), File("../app/src/main"))
        return candidates.firstOrNull { it.isDirectory }
            ?: throw AssertionError("src/main not found from " + File(".").absolutePath)
    }

    private fun src(rel: String): String = File(mainRoot(), rel).readText()

    // ---------------- 1. Catalog & sanitization ----------------

    @Test
    fun catalogHasCassetteAndAllNineDancersInOrder() {
        val expectedIds = listOf(
            "cassette",
            "tyris_flare",
            "anna_williams",
            "nina_williams",
            "julia_chang",
            "lara_croft",
            "christie_monteiro",
            "catalina",
            "katarina_alves",
            "nina_bikini",
        )
        val expectedNames = listOf(
            "Cassette",
            "Tyris Flare",
            "Anna Williams",
            "Nina Williams",
            "Julia Chang",
            "Lara Croft",
            "Christie Monteiro",
            "Catalina",
            "Katarina Alves",
            "Nina Bikini",
        )
        // v1.0.26: the dropdown offers only Cassette and Dancer; the 9 characters live in DANCERS.
        assertEquals(listOf("cassette", "dancer"), DancerCatalog.OPTIONS.map { it.id })
        assertEquals(listOf("Cassette", "Dancer"), DancerCatalog.OPTIONS.map { it.displayName })
        assertEquals(expectedIds.filter { it != "cassette" }, DancerCatalog.DANCERS.map { it.id })
        assertEquals(expectedNames.filter { it != "Cassette" }, DancerCatalog.DANCERS.map { it.displayName })

        assertEquals(9, DancerCatalog.DANCERS.size)
        assertFalse(DancerCatalog.isDancer("cassette"))
        assertFalse(DancerCatalog.isDancer(null))
        assertFalse(DancerCatalog.isDancer("unknown_id"))
        assertEquals("cassette", DancerCatalog.sanitize("unknown_id"))
        assertTrue(DancerCatalog.isDancer("tyris_flare"))
        assertEquals("Dancer", DancerCatalog.optionFor("lara_croft").displayName)
        assertEquals("Lara Croft", DancerCatalog.dancerName("lara_croft"))
    }

    // ---------------- 2. Asset paths & on-disk verification ----------------

    @Test
    fun assetPathsFormatCleanlyAndAll279AssetsExistOnDisk() {
        assertEquals("dancers/tyris_flare/frame_00.png", DancerCatalog.frameAssetPath("tyris_flare", 0))
        assertEquals("dancers/tyris_flare/frame_29.png", DancerCatalog.frameAssetPath("tyris_flare", 29))
        assertEquals("dancers/nina_bikini/preview.png", DancerCatalog.previewAssetPath("nina_bikini"))

        val assetsDir = File(mainRoot(), "assets")
        val manifest = File(assetsDir, "dancers/manifest.json")
        assertTrue("manifest.json missing: ${manifest.absolutePath}", manifest.isFile && manifest.length() > 100)

        for (dancer in DancerCatalog.DANCERS) {
            val previewFile = File(assetsDir, DancerCatalog.previewAssetPath(dancer.id))
            assertTrue("Missing preview for ${dancer.id}", previewFile.isFile && previewFile.length() > 100)
            for (i in 0 until DancerCatalog.FRAME_COUNT) {
                val frameFile = File(assetsDir, DancerCatalog.frameAssetPath(dancer.id, i))
                assertTrue("Missing frame $i for ${dancer.id}", frameFile.isFile && frameFile.length() > 100)
            }
        }
    }

    // ---------------- 3. Speed-scaled frame phase advancement ----------------

    @Test
    fun framePhaseScalesLinearlyWithPlaybackSpeedAndWrapsModulo30() {
        // At 1.0x speed, 0.2s * 15 fps = 3.0 frames
        val p1 = DancerCatalog.advanceFramePhase(0.0, 0.2, playbackSpeed = 1.0f, isPlaying = true, isStopped = false)
        assertEquals(3.0, p1, 1e-6)
        assertEquals(3, DancerCatalog.frameIndexForPhase(p1))

        // At 0.5x speed, 0.2s * 15 fps * 0.5 = 1.5 frames
        val pHalf = DancerCatalog.advanceFramePhase(0.0, 0.2, playbackSpeed = 0.5f, isPlaying = true, isStopped = false)
        assertEquals(1.5, pHalf, 1e-6)
        assertEquals(1, DancerCatalog.frameIndexForPhase(pHalf))

        // At 1.5x speed, 0.2s * 15 fps * 1.5 = 4.5 frames
        val pFast = DancerCatalog.advanceFramePhase(0.0, 0.2, playbackSpeed = 1.5f, isPlaying = true, isStopped = false)
        assertEquals(4.5, pFast, 1e-6)
        assertEquals(4, DancerCatalog.frameIndexForPhase(pFast))

        // Wrapping past frame 30
        val pWrap = DancerCatalog.advanceFramePhase(28.5, 0.2, playbackSpeed = 1.0f, isPlaying = true, isStopped = false)
        assertEquals(1.5, pWrap, 1e-6)
        assertEquals(1, DancerCatalog.frameIndexForPhase(pWrap))
    }

    @Test
    fun framePhaseHoldsOnPauseAndResetsOnStop() {
        val paused = DancerCatalog.advanceFramePhase(12.75, 0.2, playbackSpeed = 1.5f, isPlaying = false, isStopped = false)
        assertEquals(12.75, paused, 1e-6)
        assertEquals(12, DancerCatalog.frameIndexForPhase(paused))

        val stopped = DancerCatalog.advanceFramePhase(12.75, 0.2, playbackSpeed = 1.5f, isPlaying = false, isStopped = true)
        assertEquals(0.0, stopped, 1e-6)
        assertEquals(0, DancerCatalog.frameIndexForPhase(stopped))
    }

    // ---------------- 4. Settings persistence & UI wiring ----------------

    @Test
    fun settingsDefaultAndPersistDancerId() {
        assertEquals("cassette", PlayerSettings().dancerId)
        val repo = src("java/com/onebyone/player/data/SettingsRepository.kt")
        assertTrue(repo.contains("KEY_DANCER_ID = \"dancer_id\""))
        assertTrue(repo.contains("dancerId = DancerCatalog.sanitize(prefs.getString(KEY_DANCER_ID"))
        assertTrue(repo.contains(".putString(KEY_DANCER_ID, DancerCatalog.sanitize(settings.dancerId))"))
    }

    @Test
    fun miniCassetteAlwaysStaysCassetteAndExpandedPreservesDoubleTap() {
        val mainScreen = src("java/com/onebyone/player/ui/MainScreen.kt")
        // Expanded view branches on DancerCatalog.isDancer(settings.dancerId) and keeps double-tap exit.
        assertTrue(mainScreen.contains("if (DancerCatalog.isDancer(settings.dancerId))"))
        assertTrue(mainScreen.contains("ExpandedDancer("))
        assertTrue(mainScreen.contains("detectTapGestures(onDoubleTap = { cassetteExpanded = false })"))
        assertTrue(mainScreen.contains("rememberReelAngleState(cassetteMotion, playbackSpeed, cassetteProgressProvider)"))

        // Mini cassette row uses CassetteImage unconditionally (never ExpandedDancer).
        val miniIdx = mainScreen.indexOf("CassetteImage(")
        assertTrue("Mini cassette missing", miniIdx > 0)
        val miniBlock = mainScreen.substring((miniIdx - 300).coerceAtLeast(0), (miniIdx + 500).coerceAtMost(mainScreen.length))
        assertFalse("Mini cassette must never render ExpandedDancer", miniBlock.contains("ExpandedDancer"))
        assertFalse("Mini cassette must not branch on isDancer", miniBlock.contains("isDancer"))
    }

    @Test
    fun lockscreenAndSettingsPopupDropdownAreWired() {
        val lockscreen = src("java/com/onebyone/player/LockscreenCassetteActivity.kt")
        assertTrue(lockscreen.contains("if (DancerCatalog.isDancer(settings.dancerId))"))
        assertTrue(lockscreen.contains("ExpandedDancer("))
        assertTrue(lockscreen.contains("rememberReelAngle(cassetteMotion, playback.speed)"))

        val sheet = src("java/com/onebyone/player/ui/components/SettingsSheet.kt")
        assertTrue(sheet.contains("private fun DancerDropdownRow("))
        assertTrue(sheet.contains("DropdownMenu("))
        assertTrue(sheet.contains("rememberDancerPreview(previewDancerId)"))
    }
}
