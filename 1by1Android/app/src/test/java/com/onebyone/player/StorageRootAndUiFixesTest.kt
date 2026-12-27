package com.onebyone.player

import com.onebyone.player.data.StorageRootHelper
import com.onebyone.player.data.StorageVolumeEntry
import com.onebyone.player.ui.TransportLayout
import com.onebyone.player.ui.components.FastScrollerHelpers
import com.onebyone.player.ui.theme.OneByOneFonts
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class StorageRootAndUiFixesTest {

    // ---------- 1. StorageRootHelper ----------

    @Test
    fun storageRoot_deduplicatesAndSortsPrimaryFirst() {
        val candidates = listOf(
            StorageVolumeEntry("USB Drive", "/storage/1234-5678/", isPrimary = false),
            StorageVolumeEntry("SD Card", "/storage/ABCD-EF01", isPrimary = false),
            StorageVolumeEntry("Internal Storage", "/storage/emulated/0", isPrimary = true),
            StorageVolumeEntry("Duplicate Internal", "/storage/emulated/0/", isPrimary = false),
        )
        val sorted = StorageRootHelper.deduplicateAndSortVolumes(candidates)
        assertEquals(3, sorted.size)
        assertEquals("/storage/emulated/0", sorted[0].path)
        assertTrue(sorted[0].isPrimary)
        assertEquals("SD Card", sorted[1].name)
        assertEquals("USB Drive", sorted[2].name)
    }

    @Test
    fun storageRoot_breadcrumbsAndParentNavigation() {
        val volumes = listOf(
            StorageVolumeEntry("Internal Storage", "/storage/emulated/0", isPrimary = true),
            StorageVolumeEntry("SD Card", "/storage/9C33-6BBD", isPrimary = false),
        )

        // Root itself
        val rootCrumbs = StorageRootHelper.buildBreadcrumbsForPath(StorageRootHelper.ROOT_ID, volumes)
        assertEquals(1, rootCrumbs.size)
        assertEquals("Storage", rootCrumbs[0].label)
        assertNull(StorageRootHelper.parentPathFor(StorageRootHelper.ROOT_ID, volumes))

        // Volume root -> parent is ROOT_ID
        val sdRootCrumbs = StorageRootHelper.buildBreadcrumbsForPath("/storage/9C33-6BBD", volumes)
        assertEquals(listOf("Storage", "SD Card"), sdRootCrumbs.map { it.label })
        assertEquals(StorageRootHelper.ROOT_ID, StorageRootHelper.parentPathFor("/storage/9C33-6BBD", volumes))

        // Nested subfolder -> parent is volume root
        val nestedCrumbs = StorageRootHelper.buildBreadcrumbsForPath("/storage/emulated/0/Music/Rock", volumes)
        assertEquals(listOf("Storage", "Internal Storage", "Music", "Rock"), nestedCrumbs.map { it.label })
        assertEquals("/storage/emulated/0/Music", StorageRootHelper.parentPathFor("/storage/emulated/0/Music/Rock", volumes))
        assertEquals("/storage/emulated/0", StorageRootHelper.parentPathFor("/storage/emulated/0/Music", volumes))
        assertEquals(StorageRootHelper.ROOT_ID, StorageRootHelper.parentPathFor("/storage/emulated/0", volumes))
    }

    // ---------- 2. Font registry & bundled TTF asset verification ----------

    @Test
    fun fonts_allConfiguredOptionsMapToExistingBundledAssets() {
        val assetsRoot = listOf(
            File("src/main/res/font"),
            File("app/src/main/res/font"),
        ).firstOrNull { it.isDirectory }
        assertNotNull("Expected app/src/main/res/font directory to exist", assetsRoot)

        val nonSystem = (OneByOneFonts.ENGLISH_OPTIONS + OneByOneFonts.PERSIAN_OPTIONS)
            .filter { it != OneByOneFonts.SYSTEM }
            .distinct()

        assertTrue(nonSystem.isNotEmpty())
        for (fontName in nonSystem) {
            val spec = OneByOneFonts.resourceSpecFor(fontName)
            assertNotNull("Missing asset spec for font: $fontName", spec)
            val regFile = File(assetsRoot!!, spec!!.regularFile)
            val boldFile = File(assetsRoot, spec.boldFile)
            assertTrue("Missing regular TTF for $fontName at ${regFile.path}", regFile.isFile && regFile.length() > 1000L)
            assertTrue("Missing bold TTF for $fontName at ${boldFile.path}", boldFile.isFile && boldFile.length() > 1000L)
        }
    }

    // ---------- 3. FastScroller track-to-thumb vertical alignment math ----------

    @Test
    fun fastScroller_thumbOffsetAlignsExactlyWithTrackBounds() {
        val trackHeight = 600
        val thumbHeight = 120f
        assertEquals(0, FastScrollerHelpers.computeThumbOffsetPx(0f, trackHeight, thumbHeight))
        assertEquals(240, FastScrollerHelpers.computeThumbOffsetPx(0.5f, trackHeight, thumbHeight))
        assertEquals(480, FastScrollerHelpers.computeThumbOffsetPx(1f, trackHeight, thumbHeight))
        // Clamping out-of-range fractions
        assertEquals(0, FastScrollerHelpers.computeThumbOffsetPx(-0.5f, trackHeight, thumbHeight))
        assertEquals(480, FastScrollerHelpers.computeThumbOffsetPx(1.5f, trackHeight, thumbHeight))
    }

    @Test
    fun fastScroller_touchYAndListFractionSnapCleanlyToBounds() {
        val trackHeight = 600
        val thumbHeight = 120f
        assertEquals(0f, FastScrollerHelpers.computeFractionFromTouchY(0f, trackHeight, thumbHeight), 0.001f)
        assertEquals(0f, FastScrollerHelpers.computeFractionFromTouchY(60f, trackHeight, thumbHeight), 0.001f)
        assertEquals(0.5f, FastScrollerHelpers.computeFractionFromTouchY(300f, trackHeight, thumbHeight), 0.001f)
        assertEquals(1f, FastScrollerHelpers.computeFractionFromTouchY(540f, trackHeight, thumbHeight), 0.001f)
        assertEquals(1f, FastScrollerHelpers.computeFractionFromTouchY(600f, trackHeight, thumbHeight), 0.001f)

        assertEquals(0f, FastScrollerHelpers.computeListFraction(0, 15, 100, canScrollForward = true), 0.001f)
        assertEquals(1f, FastScrollerHelpers.computeListFraction(80, 15, 100, canScrollForward = false), 0.001f)
    }

    // ---------- 4. Responsive transport layout threshold ----------

    @Test
    fun transportLayout_movesShuffleAndRepeatOnlyOnNarrowWidths() {
        assertTrue(TransportLayout.shouldMoveShuffleRepeat(320f))
        assertTrue(TransportLayout.shouldMoveShuffleRepeat(360f))
        assertTrue(TransportLayout.shouldMoveShuffleRepeat(409.9f))
        assertFalse(TransportLayout.shouldMoveShuffleRepeat(410f))
        assertFalse(TransportLayout.shouldMoveShuffleRepeat(640f))
    }
}
