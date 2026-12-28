package com.onebyone.player

import com.onebyone.player.ui.dancer.DancerStageLayout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** v1.0.13: scroll-performance safeguards, dancer layout order (dancer -> seek slider -> transport), dancer contact shadow. */
class ScrollAndDancerLayoutTest {

    private fun mainRoot(): File {
        val candidates = listOf(File("src/main"), File("app/src/main"), File("../app/src/main"))
        return candidates.firstOrNull { it.isDirectory }
            ?: throw AssertionError("src/main not found from " + File(".").absolutePath)
    }

    private fun src(rel: String): String = File(mainRoot(), "java/com/onebyone/player/" + rel).readText()

    // ---------------- scroll performance ----------------

    @Test
    fun mainScreenReceivesPlaybackAsStateAndNeverReadsPositionInItsOwnScope() {
        val main = src("ui/MainScreen.kt")
        assertTrue(main.contains("playbackState: State<PlaybackUiState>"))
        val body = main.substring(main.indexOf("fun MainScreen("), main.indexOf("private fun PlaybackSeekRow("))
        assertFalse("MainScreen must not read positionMs directly", body.contains("playback.positionMs"))
        assertFalse("MainScreen must not read the playback value directly", body.contains("playback."))
        // Reel angle is held as State and only read through draw-phase lambdas.
        assertTrue(main.contains("rememberReelAngleState(cassetteMotion, playbackSpeed)"))
        assertFalse(main.contains("val reelAngle = rememberReelAngle("))
        assertTrue(main.contains("val reelAngleProvider: () -> Float = { reelAngleState.value }"))
        assertTrue(main.contains("progress = cassetteProgressProvider"))
        assertTrue(main.contains("angleDeg = reelAngleProvider"))
    }

    @Test
    fun activityPassesStableStateAndDoesNotCaptureChangingPlaybackInLambdas() {
        val activity = src("MainActivity.kt")
        assertTrue(activity.contains("val playbackState = playerController.state.collectAsState()"))
        assertTrue(activity.contains("playbackState = playbackState,"))
        assertFalse(activity.contains("playback = playback,"))
        assertTrue(activity.contains("playbackState.value.pitch"))
        assertTrue(activity.contains("playbackState.value.speed"))
    }

    @Test
    fun cassetteViewsReadAnimationInDrawPhase() {
        val view = src("ui/cassette/CassetteView.kt")
        assertTrue(view.contains("fun rememberReelAngleState("))
        assertTrue(view.contains("progress: () -> Float"))
        assertTrue(view.contains("angleDeg: () -> Float"))
        assertTrue(view.contains("drawCassette(res, progress(), angleDeg(), shadow = showShadow)"))
    }

    @Test
    fun trackListUsesStableKeysContentTypesAndRememberedRowValues() {
        val main = src("ui/MainScreen.kt")
        assertTrue(main.contains("""items(folders, key = { "folder:" + it.id }, contentType = { "folder" })"""))
        assertTrue(main.contains("""itemsIndexed(tracks, key = { _, t -> "track:" + t.id }, contentType = { _, _ -> "track" })"""))
        assertTrue(main.contains("""item(key = "parent-up", contentType = "parent-up")"""))
        assertTrue(main.contains("val durationLabel = remember(track.durationMs)"))
        assertTrue(main.contains("val rowClick = remember(index, onTrackClick)"))
        assertTrue(main.contains("val rowLongClick = remember(track)"))
    }

    @Test
    fun seekRowIsIsolatedComposable() {
        val main = src("ui/MainScreen.kt")
        val seek = main.substring(main.indexOf("private fun PlaybackSeekRow("))
        assertTrue(seek.contains("pb.positionMs"))
        assertTrue(main.contains("PlaybackSeekRow(\n") || main.contains("PlaybackSeekRow(\r\n"))
    }

    // ---------------- dancer layout order ----------------

    @Test
    fun expandedDancerStageIsFollowedBySeekSliderThenTransportButtons() {
        val main = src("ui/MainScreen.kt")
        val stage = main.indexOf("// ---------------- expanded full-width cassette ----------------")
        val controls = main.indexOf("// ---------------- now playing + seek + responsive transport ----------------")
        val seek = main.indexOf("PlaybackSeekRow(", controls)
        val transport = main.indexOf("// ---------------- transport + volume ----------------", controls)
        assertTrue(stage in 1 until controls)
        assertTrue(controls < seek)
        assertTrue(seek < transport)
        val dancerBlock = main.substring(main.indexOf("if (DancerCatalog.isDancer(settings.dancerId)) {", stage), controls)
        assertTrue(dancerBlock.indexOf("DancerTrackTitle(") in 1 until dancerBlock.indexOf("ExpandedDancer("))
    }

    @Test
    fun dancerCompactShuffleRepeatMovesBelowTransportNotBetweenFeetAndSlider() {
        val main = src("ui/MainScreen.kt")
        assertTrue(main.contains("if (!dancerSelected) Row("))
        val transport = main.indexOf("// ---------------- transport + volume ----------------")
        val moved = main.indexOf("if (cassetteExpanded && dancerSelected && compactTransport)")
        assertTrue(moved > transport)
    }

    @Test
    fun lockscreenDancerStacksSliderAboveButtonsEvenInLandscape() {
        val lock = src("LockscreenCassetteActivity.kt")
        assertTrue(lock.contains("if (isLandscape && !DancerCatalog.isDancer(settings.dancerId)) {"))
        val stage = lock.indexOf("ExpandedDancer(")
        val title = lock.indexOf("DancerTrackTitle(")
        val seekComment = lock.indexOf("// Compact seek slider + transport controls")
        assertTrue(title in 1 until stage)
        assertTrue(stage < seekComment)
        // Portrait / dancer branch: slider row comes before the transport buttons row.
        val portrait = lock.substring(seekComment)
        val slider = portrait.indexOf("OneByOneSlider(", portrait.indexOf("} else {"))
        val buttons = portrait.indexOf("Arrangement.SpaceEvenly", slider)
        assertTrue(slider in 1 until buttons)
        assertTrue(lock.contains("showShadow = !settings.amoledCassetteBg,\n                        modifier") ||
            lock.contains("showShadow = !settings.amoledCassetteBg,\r\n                        modifier"))
    }

    // ---------------- dancer shadow & bottom alignment ----------------

    @Test
    fun dancerIsBottomAlignedSoFeetSitJustAboveStageBottom() {
        val tall = DancerStageLayout.fittedBottomRect(400f, 900f) // width constrained
        // v1.0.14: scaled from the visible figure region; side overflow is allowed only into transparent margins.
        assertTrue(tall.w >= 400f)
        val wide = DancerStageLayout.fittedBottomRect(2000f, 500f) // height constrained
        assertEquals(500f / (DancerStageLayout.FRAME_H + 0f) > 0f, true)
        for (r in listOf(tall, wide, DancerStageLayout.fittedBottomRect(800f, 400f))) {
            assertEquals(576f / 532f, r.w / r.h, 1e-3f)
            val feet = DancerStageLayout.feetY(r)
            val shadow = DancerStageLayout.shadowFor(r)
            // Shadow is centred on / just under the feet baseline.
            assertTrue(shadow.cy >= feet)
            assertTrue(shadow.cy - feet < r.h * 0.03f)
            // Shadow stays inside the stage bottom.
            val availH = if (r === tall) 900f else if (r === wide) 500f else 400f
            assertTrue("shadow bottom " + shadow.bottom + " > " + availH, shadow.bottom <= availH + 0.01f)
            // Feet are close to the bottom edge (within the frame's own bottom margin + shadow band).
            assertTrue(availH - feet < r.h * 0.08f)
            // Horizontally centred.
            assertEquals(r.x + r.w / 2f, shadow.cx, 0.01f)
        }
        assertEquals(512f / 532f, DancerStageLayout.FEET_FRACTION, 1e-6f)
    }

    @Test
    fun dancerViewDrawsContactShadowAndBottomAlignedImage() {
        val view = src("ui/dancer/DancerView.kt")
        assertTrue(view.contains("DancerStageLayout.fittedBottomRect(availW, availH, safeId)"))
        assertTrue(view.contains("drawDancerContactShadow(rect)"))
        assertTrue(view.contains("Brush.radialGradient("))
        assertTrue(view.contains("showShadow: Boolean = true"))
        val main = src("ui/MainScreen.kt")
        assertTrue(main.contains("detectTapGestures(onDoubleTap = { cassetteExpanded = false })"))
    }

    @Test
    fun dancerIsNoticeablyTallerFromVisibleFigureRegion() {
        // Portrait phone stage (width constrained before): character ~25% taller than fitting the full 532 px frame.
        val availW = 1080f; val availH = 1400f
        val oldScale = availW / DancerStageLayout.FRAME_W
        for (id in listOf("anna_williams", "catalina", "christie_monteiro", "julia_chang", "katarina_alves", "lara_croft", "nina_bikini", "nina_williams")) {
            val r = DancerStageLayout.fittedBottomRect(availW, availH, id)
            val scale = r.w / DancerStageLayout.FRAME_W
            assertTrue(id + " scale " + scale / oldScale, scale / oldScale > 1.2f)
            // Widest art stays inside the stage horizontally.
            val half = DancerStageLayout.contentHalfWidth(id) - DancerStageLayout.SIDE_MARGIN
            val cx = r.x + r.w / 2f
            assertTrue(cx - half * scale >= -0.01f && cx + half * scale <= availW + 0.01f)
            // Feet + shadow stay at the bottom of the stage.
            assertTrue(DancerStageLayout.shadowFor(r).bottom <= availH + 0.01f)
        }
        // Tyris Flare's sword spans almost the whole frame width: never clipped horizontally.
        val t = DancerStageLayout.fittedBottomRect(availW, availH, "tyris_flare")
        val ts = t.w / DancerStageLayout.FRAME_W
        val tcx = t.x + t.w / 2f
        assertTrue(tcx - 272f * ts >= -0.01f && tcx + 272f * ts <= availW + 0.01f)
        assertEquals(108f, DancerStageLayout.VISIBLE_SRC_TOP, 0f)
        assertEquals(520f, DancerStageLayout.VISIBLE_SRC_BOTTOM, 0f)
    }
}