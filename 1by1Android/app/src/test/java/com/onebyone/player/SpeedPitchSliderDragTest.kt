package com.onebyone.player

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * Speed / Pitch sliders (equalizer panel):
 * - the horizontal slider handles tap + drag in one gesture and claims the pointer on down, so the
 *   panel's vertical scroll cannot cancel the drag;
 * - dragging only updates UI state (preview); the player and SharedPreferences are updated once,
 *   when the drag / tap ends (onValueChangeFinished -> commitSpeedAndPitch).
 */
class SpeedPitchSliderDragTest {

    private fun sourceRoot(): File {
        val candidates = listOf(
            File("src/main/java/com/onebyone/player"),
            File("app/src/main/java/com/onebyone/player"),
            File("../app/src/main/java/com/onebyone/player"),
        )
        return candidates.firstOrNull { it.isDirectory }
            ?: throw AssertionError("source root not found from " + File(".").absolutePath)
    }

    private fun src(rel: String) = File(sourceRoot(), rel).readText()

    private fun body(text: String, signature: String): String {
        val start = text.indexOf(signature)
        assertTrue("missing " + signature, start >= 0)
        val open = text.indexOf('{', start)
        var depth = 0
        for (i in open until text.length) {
            if (text[i] == '{') depth++
            if (text[i] == '}') {
                depth--
                if (depth == 0) return text.substring(open, i + 1)
            }
        }
        throw AssertionError("unbalanced body for " + signature)
    }

    @Test
    fun horizontalSliderClaimsPointerAndFinishesOncePerGesture() {
        val slider = src("ui/components/CustomSlider.kt")
        val horizontal = slider.substring(slider.indexOf("fun OneByOneSlider("), slider.indexOf("fun VerticalEqSlider("))
        assertTrue(horizontal.contains("awaitEachGesture"))
        assertTrue(horizontal.contains("down.consume()"))
        assertTrue(horizontal.contains("latestOnFinished?.invoke()"))
        assertFalse("separate drag detector can lose the drag to an ancestor scroll", horizontal.contains("detectHorizontalDragGestures"))
    }

    @Test
    fun speedAndPitchRowsPersistOnlyWhenTheGestureEnds() {
        val eq = src("ui/components/EqualizerSheet.kt")
        val row = eq.substring(eq.indexOf("private fun EqHorizontalRow("))
        assertTrue(row.contains("onValueChangeFinished = onChangeFinished"))
        val speedRow = eq.substring(eq.indexOf("label = \"Speed\""), eq.indexOf("label = \"Pitch\""))
        assertTrue(speedRow.contains("onChangeFinished = onSpeedPitchChangeFinished"))
        val pitchRow = eq.substring(eq.indexOf("label = \"Pitch\""))
        assertTrue(pitchRow.contains("onChangeFinished = onSpeedPitchChangeFinished"))
    }

    @Test
    fun draggingPreviewsWithoutTouchingPlayerOrStorage() {
        val controller = src("audio/PlayerController.kt")
        val preview = body(controller, "fun previewSpeedAndPitch(")
        assertTrue(preview.contains("_state.update"))
        assertFalse(preview.contains("setPlaybackParameters"))
        assertFalse(preview.contains("onSettingsChanged"))

        val commit = body(controller, "fun commitSpeedAndPitch(")
        assertTrue(commit.contains("setPlaybackParameters"))
        assertTrue(commit.contains("onSettingsChanged"))

        val activity = src("MainActivity.kt")
        assertTrue(activity.contains("onSpeedChange = { s -> playerController.previewSpeedAndPitch(s, playbackState.value.pitch) }"))
        assertTrue(activity.contains("onPitchChange = { p -> playerController.previewSpeedAndPitch(playbackState.value.speed, p) }"))
        assertTrue(activity.contains("onSpeedPitchChangeFinished = { playerController.commitSpeedAndPitch() }"))
        assertTrue(activity.contains("onResetSpeedPitch = { playerController.setSpeedAndPitch(1.0f, 1.0f) }"))
    }
}