package com.onebyone.player

import com.onebyone.player.ui.cassette.CassetteShellStyle
import com.onebyone.player.ui.dancer.DancerCatalog
import com.onebyone.player.ui.dancer.DancerStageLayout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** v1.0.26: single "Dancer" option picked per track from the content hash, legacy migration, whole-figure fit. */
class DancerHashAndFitTest {

    private fun mainRoot(): File {
        val candidates = listOf(File("src/main"), File("app/src/main"), File("../app/src/main"))
        return candidates.firstOrNull { it.isDirectory }
            ?: throw AssertionError("src/main not found from " + File(".").absolutePath)
    }

    private fun src(rel: String): String = File(mainRoot(), rel).readText()

    private fun hashes(n: Int): List<ULong> {
        var x = 0x123456789ABCDEFUL
        return (0 until n).map {
            x = x * 6364136223846793005UL + 1442695040888963407UL
            com.onebyone.player.ui.cassette.TrackColorHash.splitMix64(x)
        }
    }

    // ---------------- hash -> dancer ----------------

    @Test
    fun dancerForHashIsDeterministicAndAlwaysAKnownDancer() {
        val ids = DancerCatalog.DANCERS.map { it.id }.toSet()
        for (h in hashes(2000)) {
            val a = DancerCatalog.dancerForHash(h)
            val b = DancerCatalog.dancerForHash(h)
            assertEquals(a, b)
            assertTrue(a, ids.contains(a))
        }
        assertEquals(DancerCatalog.DANCERS.first().id, DancerCatalog.dancerForHash(null))
    }

    @Test
    fun allNineDancersAreReachableAndRoughlyBalanced() {
        val counts = HashMap<String, Int>()
        val hs = hashes(9000)
        for (h in hs) counts.merge(DancerCatalog.dancerForHash(h), 1, Int::plus)
        assertEquals(9, counts.size)
        for (d in DancerCatalog.DANCERS) {
            val c = counts[d.id] ?: 0
            assertTrue(d.id + " count " + c, c > hs.size / 9 / 2 && c < hs.size / 9 * 3 / 2)
        }
    }

    @Test
    fun dancerChoiceIsIndependentOfCassetteShellModel() {
        // For every shell model, the tracks with that model still spread over all 9 dancers.
        val byModel = HashMap<CassetteShellStyle, MutableSet<String>>()
        for (h in hashes(9000)) {
            byModel.getOrPut(CassetteShellStyle.fromHash(h)) { HashSet() }.add(DancerCatalog.dancerForHash(h))
        }
        assertEquals(CassetteShellStyle.COUNT, byModel.size)
        for ((model, dancers) in byModel) assertEquals(model.name, 9, dancers.size)
    }

    @Test
    fun resolveAssetIdKeepsConcreteIdsAndResolvesTheDancerOption() {
        val h = hashes(1).first()
        assertEquals("lara_croft", DancerCatalog.resolveAssetId("lara_croft", h))
        assertEquals(DancerCatalog.dancerForHash(h), DancerCatalog.resolveAssetId(DancerCatalog.DANCER_ID, h))
        assertEquals("dancers/lara_croft/frame_03.png", DancerCatalog.frameAssetPath("lara_croft", 3))
    }

    // ---------------- migration ----------------

    @Test
    fun legacyIndividualDancerValuesMigrateToDancer() {
        assertEquals(listOf("cassette", "dancer"), DancerCatalog.OPTIONS.map { it.id })
        assertEquals(listOf("Cassette", "Dancer"), DancerCatalog.OPTIONS.map { it.displayName })
        assertEquals("cassette", DancerCatalog.sanitize("cassette"))
        assertEquals("cassette", DancerCatalog.sanitize(null))
        assertEquals("cassette", DancerCatalog.sanitize("bogus"))
        assertEquals("dancer", DancerCatalog.sanitize("dancer"))
        for (d in DancerCatalog.DANCERS) {
            assertEquals(d.id, "dancer", DancerCatalog.sanitize(d.id))
            assertTrue(DancerCatalog.isDancer(d.id))
            assertEquals("Dancer", DancerCatalog.optionFor(d.id).displayName)
        }
        assertFalse(DancerCatalog.isDancer("cassette"))
        val repo = src("java/com/onebyone/player/data/SettingsRepository.kt")
        assertTrue(repo.contains("dancerId = DancerCatalog.sanitize(prefs.getString(KEY_DANCER_ID"))
    }

    @Test
    fun expandedViewsAndPreviewUseTheTrackHashDancer() {
        val main = src("java/com/onebyone/player/ui/MainScreen.kt")
        val lock = src("java/com/onebyone/player/LockscreenCassetteActivity.kt")
        val sheet = src("java/com/onebyone/player/ui/components/SettingsSheet.kt")
        assertTrue(main.contains("dancerId = DancerCatalog.dancerForHash(cassetteRes?.hash)"))
        assertTrue(lock.contains("dancerId = DancerCatalog.dancerForHash(cassetteRes?.hash)"))
        assertTrue(main.contains("trackHash = cassetteRes?.hash"))
        assertTrue(sheet.contains("DancerCatalog.OPTIONS.forEach { option ->"))
        assertTrue(sheet.contains("val previewDancerId = DancerCatalog.dancerForHash(trackHash)"))
        assertTrue(sheet.contains("Changes with each track"))
        assertFalse(main.contains("dancerId = settings.dancerId"))
        assertFalse(lock.contains("dancerId = settings.dancerId"))
    }

    // ---------------- fit ----------------

    private val boxes = listOf(
        1080f to 1400f,   // portrait phone stage
        1080f to 1900f,   // tall portrait
        2200f to 700f,    // landscape
        2400f to 500f,    // wide, short landscape
        320f to 480f,     // narrow width
        200f to 1200f,    // very narrow
        96f to 80f,       // preview-sized box
        40f to 40f,
        3000f to 3000f,
    )

    @Test
    fun wholeFrameFitsInsideBoxWithAspectPreservedAndBottomAnchored() {
        val ids = DancerCatalog.DANCERS.map { it.id } + listOf<String?>(null)
        for ((w, h) in boxes) {
            for (id in ids) {
                val r = DancerStageLayout.fittedBottomRect(w, h, id)
                val tag = "$id box $w x $h"
                assertTrue(tag, r.w > 0f && r.h > 0f)
                // Whole frame inside the box.
                assertTrue(tag + " left " + r.x, r.x >= -0.01f)
                assertTrue(tag + " top " + r.y, r.y >= -0.01f)
                assertTrue(tag + " right " + r.right, r.right <= w + 0.01f)
                assertTrue(tag + " bottom " + r.bottom, r.bottom <= h + 0.01f)
                // Uniform scale: original 576x532 aspect ratio.
                assertEquals(tag, 576f / 532f, r.w / r.h, 1e-4f)
                // Centred horizontally.
                assertEquals(tag, w / 2f, r.x + r.w / 2f, 0.01f)
                // Feet near the bottom, shadow under the feet and inside the box.
                val feet = DancerStageLayout.feetY(r)
                val shadow = DancerStageLayout.shadowFor(r)
                assertTrue(tag, shadow.cy >= feet)
                assertTrue(tag + " shadow bottom " + shadow.bottom, shadow.bottom <= h + 0.01f)
                assertTrue(tag + " feet gap " + (h - feet), h - feet <= r.h * 0.08f)
                // As large as possible: limited by width or by height (incl. shadow band).
                val widthLimited = r.w >= w - 0.01f
                val heightLimited = shadow.bottom >= h - 0.01f
                assertTrue(tag + " not maximal", widthLimited || heightLimited)
            }
        }
        assertEquals(DancerStageLayout.Rect(0f, 0f, 0f, 0f), DancerStageLayout.fittedBottomRect(0f, 100f))
        assertEquals(DancerStageLayout.Rect(0f, 0f, 0f, 0f), DancerStageLayout.fittedBottomRect(100f, -1f))
    }

    @Test
    fun visibleFigureHeadToFeetStaysInsideBox() {
        // Head top ~137, feet 512 in frame px (manifest: head_top_y 138, baseline_y 512).
        for ((w, h) in boxes) {
            val r = DancerStageLayout.fittedBottomRect(w, h, "tyris_flare")
            val s = r.w / 576f
            val headTop = r.y + 130f * s
            val feet = r.y + 512f * s
            // Tyris sword half width 272 from centre.
            val cx = r.x + r.w / 2f
            assertTrue(headTop >= 0f && feet <= h)
            assertTrue(cx - 272f * s >= -0.01f && cx + 272f * s <= w + 0.01f)
        }
    }

    @Test
    fun dancerImageUsesRequiredSizeSoParentConstraintsCannotSquashIt() {
        val view = src("java/com/onebyone/player/ui/dancer/DancerView.kt")
        assertTrue(view.contains(".requiredSize("))
        assertFalse(view.contains("VISIBLE_SRC_TOP"))
    }
}
