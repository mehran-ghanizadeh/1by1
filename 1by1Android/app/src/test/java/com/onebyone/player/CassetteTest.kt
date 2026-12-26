package com.onebyone.player

import com.onebyone.player.ui.cassette.CassetteHueTracker
import com.onebyone.player.ui.cassette.CassetteModel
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
        assertEquals(CassetteModel.SPOOL_R_MAX, l0, 1e-3f)
        assertEquals(CassetteModel.SPOOL_R_MIN, r0, 1e-3f)
        val (lm, rm) = CassetteModel.spoolRadii(0.5f)
        assertEquals(lm, rm, 1e-3f)
        val (l1, r1) = CassetteModel.spoolRadii(1f)
        assertEquals(CassetteModel.SPOOL_R_MIN, l1, 1e-3f)
        assertEquals(CassetteModel.SPOOL_R_MAX, r1, 1e-3f)
    }

    @Test
    fun spoolRadiiClampOutOfRangeAndNaN() {
        assertEquals(CassetteModel.spoolRadii(0f), CassetteModel.spoolRadii(-3f))
        assertEquals(CassetteModel.spoolRadii(1f), CassetteModel.spoolRadii(7f))
        assertEquals(CassetteModel.spoolRadii(0f), CassetteModel.spoolRadii(Float.NaN))
    }

    @Test
    fun spoolRadiiMonotonicAndConstantArea() {
        var prevL = Float.MAX_VALUE
        var prevR = -1f
        val area0 = CassetteModel.spoolRadii(0f).let { it.first * it.first + it.second * it.second }
        for (i in 0..100) {
            val (l, r) = CassetteModel.spoolRadii(i / 100f)
            assertTrue("left shrinks", l <= prevL + 1e-3f)
            assertTrue("right grows", r >= prevR - 1e-3f)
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
}
