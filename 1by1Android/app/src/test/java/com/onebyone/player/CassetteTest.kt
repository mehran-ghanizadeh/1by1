package com.onebyone.player

import com.onebyone.player.ui.cassette.CassetteHueTracker
import com.onebyone.player.ui.cassette.CassetteModel
import com.onebyone.player.ui.cassette.CassetteShellColor
import com.onebyone.player.ui.cassette.CassetteShellRecolor
import com.onebyone.player.ui.cassette.CassetteShellTracker
import com.onebyone.player.ui.cassette.CRect
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.abs
import kotlin.random.Random

class CassetteTest {

    @Test
    fun spoolRadiiEndpointsAndMiddle() {
        val (l0, r0) = CassetteModel.spoolRadii(0f)
        assertEquals(CassetteModel.SPOOL_R_MIN, l0, 1e-3f)
        assertEquals(CassetteModel.SPOOL_R_MAX, r0, 1e-3f)
        val (lm, rm) = CassetteModel.spoolRadii(0.5f)
        assertEquals(lm, rm, 1e-3f)
        val (l1, r1) = CassetteModel.spoolRadii(1f)
        assertEquals(CassetteModel.SPOOL_R_MAX, l1, 1e-3f)
        assertEquals(CassetteModel.SPOOL_R_MIN, r1, 1e-3f)
    }

    @Test
    fun spoolRadiiClampOutOfRangeAndNaN() {
        assertEquals(CassetteModel.spoolRadii(0f), CassetteModel.spoolRadii(-3f))
        assertEquals(CassetteModel.spoolRadii(1f), CassetteModel.spoolRadii(7f))
        assertEquals(CassetteModel.spoolRadii(0f), CassetteModel.spoolRadii(Float.NaN))
    }

    @Test
    fun spoolRadiiMonotonicAndConstantArea() {
        var prevL = -1f
        var prevR = Float.MAX_VALUE
        val area0 = CassetteModel.spoolRadii(0f).let { it.first * it.first + it.second * it.second }
        for (i in 0..100) {
            val (l, r) = CassetteModel.spoolRadii(i / 100f)
            assertTrue("left grows", l >= prevL - 1e-3f)
            assertTrue("right shrinks", r <= prevR + 1e-3f)
            assertEquals(area0, l * l + r * r, 1f)
            prevL = l
            prevR = r
        }
    }

    @Test
    fun progressUsesSeekPreviewAndResetsWhenStopped() {
        assertEquals(0.25f, CassetteModel.progress(10_000, 40_000, null, false), 1e-4f)
        assertEquals(0.8f, CassetteModel.progress(10_000, 40_000, 0.8f, false), 1e-4f)
        assertEquals(0f, CassetteModel.progress(10_000, 40_000, null, true), 1e-4f)
        assertEquals(0f, CassetteModel.progress(10_000, 0, null, false), 1e-4f)
        assertEquals(1f, CassetteModel.progress(0, 0, 1.5f, false), 1e-4f)
    }

    @Test
    fun reelAngleCompletesTurnPerGifLoop() {
        assertEquals(0f, CassetteModel.reelAngleDeg(0.0), 1e-3f)
        assertEquals(180f, CassetteModel.reelAngleDeg(960.0), 1e-2f)
        assertEquals(0f, CassetteModel.reelAngleDeg(1920.0), 1e-2f)
        assertEquals(90f, CassetteModel.reelAngleDeg(1920.0 * 4 + 480.0), 1e-2f)
    }

    @Test
    fun huesAreValidAndAtLeast40DegreesApart() {
        val rnd = Random(1234)
        var prev: Float? = null
        repeat(2000) {
            val h = CassetteModel.randomHueForTrack(prev, rnd)
            assertTrue(h >= 0f && h < 360f)
            prev?.let { assertTrue("hue $h too close to $it", CassetteModel.hueDistance(h, it) >= 40f - 1e-3f) }
            prev = h
        }
    }

    @Test
    fun hueTrackerChangesPerLoadedFileAndKeepsColourWhenStopped() {
        val t = CassetteHueTracker()
        assertTrue(t.syncTrack("a.mp3", Random(1)))
        val h1 = t.hue
        assertNotNull(h1)
        assertFalse(t.syncTrack("a.mp3", Random(2)))
        assertEquals(h1, t.hue)
        assertFalse(t.syncTrack(null))
        assertEquals(h1, t.hue)
        assertTrue(t.syncTrack("a.mp3", Random(3)))
        assertTrue(CassetteModel.hueDistance(h1!!, t.hue!!) >= 40f - 1e-3f)
    }

    @Test
    fun labelLinesShowTitleAndFilename() {
        assertEquals("Artist — Title" to "song.mp3", CassetteModel.labelLines("song.mp3", "Title", "Artist"))
        assertEquals("Title" to "song.mp3", CassetteModel.labelLines("song.mp3", "Title", " "))
        assertEquals("Artist — song" to "song.mp3", CassetteModel.labelLines("song.mp3", null, "Artist"))
        assertEquals("song" to "song.mp3", CassetteModel.labelLines("song.mp3", "", ""))
        assertNull(CassetteModel.labelLines(null, "Title", "Artist"))
    }

    private val fitted = CassetteModel.fittedCassetteRect(978f, 636f)

    @Test
    fun labelLayoutWithoutCoverIsCentredAndUnchanged() {
        for (line in 0..1) {
            val a = CassetteModel.labelLineRect(fitted, line)
            val b = CassetteModel.labelLineRectFor(fitted, line, false)
            assertEquals(a, b)
            assertEquals(165f, a.x, 1e-3f)
            assertEquals(813f, a.right, 1e-3f)
        }
        assertEquals(114f, CassetteModel.labelLineRect(fitted, 0).bottom, 1e-3f)
        assertEquals(161f, CassetteModel.labelLineRect(fitted, 1).bottom, 1e-3f)
    }

    @Test
    fun labelCoverSitsLeftOfBothTextLines() {
        val cover = CassetteModel.labelCoverRect(fitted)
        assertEquals(92f, cover.x, 1e-3f)
        assertEquals(87.5f, cover.y, 1e-3f)
        assertEquals(100f, cover.w, 1e-3f)
        assertEquals(100f, cover.h, 1e-3f)
        for (line in 0..1) {
            val r = CassetteModel.labelLineRectFor(fitted, line, true)
            assertEquals(208f, r.x, 1e-3f)
            assertEquals(813f, r.right, 1e-3f)
            assertEquals(CassetteModel.labelLineRect(fitted, line).y, r.y, 1e-3f)
            assertTrue(r.x >= cover.right)
        }
        // Vertically centred between the ruled lines (114 and 161 -> midpoint 137.5).
        assertEquals(137.5f, cover.y + cover.h / 2f, 1e-3f)
    }

    @Test
    fun labelCoverScalesProportionallyWithTheCassette() {
        val half = CassetteModel.fittedCassetteRect(489f, 1000f)
        assertEquals(489f, half.w, 1e-3f)
        val cover = CassetteModel.labelCoverRect(half)
        assertEquals(half.x + 46f, cover.x, 1e-3f)
        assertEquals(50f, cover.w, 1e-3f)
        assertEquals(4f, CassetteModel.labelCoverRadiusPx(half.h), 1e-3f)
        assertTrue(abs(CassetteModel.labelFontPx(636f, 0) - 30f) < 1e-3f)
    }

    @Test
    fun fittedRectKeepsAspectAndCentres() {
        val r: CRect = CassetteModel.fittedCassetteRect(1000f, 1000f)
        assertEquals(1000f, r.w, 1e-3f)
        assertEquals(1000f / CassetteModel.ASPECT, r.h, 1e-3f)
        assertEquals(0f, r.x, 1e-3f)
        assertEquals((1000f - r.h) / 2f, r.y, 1e-3f)
    }

    // ---------------- cassette shell colours ----------------

    @Test
    fun shellSettingNamesParseAndUnknownFallsBackToRandom() {
        assertEquals(CassetteShellColor.Random, CassetteShellColor.fromSetting("Random"))
        for (c in CassetteShellColor.OPTIONS) {
            assertEquals(c, CassetteShellColor.fromSetting(c.settingName))
            assertEquals(c, CassetteShellColor.fromSetting(c.settingName.lowercase()))
        }
        assertEquals(CassetteShellColor.Random, CassetteShellColor.fromSetting("purple"))
        assertEquals(CassetteShellColor.Random, CassetteShellColor.fromSetting(""))
        assertEquals(CassetteShellColor.Random, CassetteShellColor.fromSetting(null))
        assertEquals("Random", CassetteShellColor.sanitizeSetting("legacy"))
        assertEquals("Ivory", CassetteShellColor.sanitizeSetting(" ivory "))
        assertEquals(9, CassetteShellColor.OPTIONS.size)
        assertEquals(8, CassetteShellColor.FIXED.size)
        assertFalse(CassetteShellColor.FIXED.contains(CassetteShellColor.Random))
        assertEquals(listOf(76, 68, 100), CassetteShellColor.Slate.swatchRgb.toList())
        assertEquals(listOf(226, 216, 190), CassetteShellColor.Ivory.swatchRgb.toList())
        assertNull(CassetteShellColor.Slate.baseRgb)
    }

    @Test
    fun randomShellNeverRepeatsPrevious() {
        val rnd = Random(7)
        var prev: CassetteShellColor? = null
        repeat(500) {
            val next = CassetteShellColor.randomForTrack(prev, rnd)
            assertTrue(CassetteShellColor.FIXED.contains(next))
            if (prev != null) assertTrue(next != prev)
            prev = next
        }
    }

    @Test
    fun shellTrackerFollowsRandomPerTrackAndFixedPreference() {
        val t = CassetteShellTracker()
        val rnd = Random(3)
        assertEquals(CassetteShellColor.Slate, t.shell)
        assertTrue(t.syncTrack("a.mp3", rnd))
        val first = t.shell
        assertTrue(first != CassetteShellColor.Slate)
        assertFalse(t.syncTrack("a.mp3", rnd))
        assertEquals(first, t.shell)
        t.syncTrack("b.mp3", rnd)
        assertTrue(t.shell != first)
        // Fixed colour applies immediately.
        assertTrue(t.setPreference("Ivory"))
        assertEquals(CassetteShellColor.Ivory, t.shell)
        t.syncTrack("c.mp3", rnd)
        assertEquals(CassetteShellColor.Ivory, t.shell)
        // Switching to Random keeps the current colour until the next track.
        assertFalse(t.setPreference("Random"))
        assertEquals(CassetteShellColor.Ivory, t.shell)
        t.syncTrack(null, rnd)
        t.syncTrack("c.mp3", rnd)
        assertTrue(t.shell != CassetteShellColor.Ivory)
    }

    @Test
    fun shellRecolourKeepsShadingAndOutlinesAreDarker() {
        val base = CassetteShellColor.Ivory.baseRgb!!
        val ref = 70f
        val body = CassetteShellRecolor.recolorShell(76, 68, 100, 1f, base, ref)
        val outline = CassetteShellRecolor.recolorShell(30, 24, 44, 1f, base, ref)
        assertTrue(CassetteShellRecolor.luminance(outline[0], outline[1], outline[2]) < CassetteShellRecolor.luminance(body[0], body[1], body[2]))
        // Coverage 0 leaves the pixel unchanged.
        assertEquals(listOf(76, 68, 100), CassetteShellRecolor.recolorShell(76, 68, 100, 0f, base, ref).toList())
        // Silver screw (light neutral) and orange band are protected; dark purple outline is not.
        assertTrue(CassetteShellRecolor.isShellProtectedPixel(200, 200, 205))
        assertTrue(CassetteShellRecolor.isShellProtectedPixel(230, 120, 30))
        assertFalse(CassetteShellRecolor.isShellProtectedPixel(30, 24, 44))
        // Purple body is shell plastic; transparent pixel is not.
        assertTrue(CassetteShellRecolor.isShellPlasticPixel(255, 76, 68, 100))
        assertFalse(CassetteShellRecolor.isShellPlasticPixel(0, 76, 68, 100))
    }
}
