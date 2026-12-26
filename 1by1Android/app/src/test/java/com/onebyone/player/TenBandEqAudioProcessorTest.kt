package com.onebyone.player

import com.onebyone.player.audio.BiquadCoeffs
import com.onebyone.player.audio.EqConstants
import com.onebyone.player.audio.SharedEqParams
import com.onebyone.player.audio.TenBandEqEngine
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.abs

class TenBandEqAudioProcessorTest {

    @Test
    fun hasTenBandsAndEightPresets() {
        assertEquals(10, EqConstants.BAND_COUNT)
        assertEquals(10, EqConstants.BAND_FREQUENCIES.size)
        assertEquals(10, EqConstants.BAND_LABELS.size)
        assertEquals(8, EqConstants.PRESETS.size)
    }

    @Test
    fun flatPresetIsUnityGainAcrossSpectrum() {
        val flat = EqConstants.presetGains("Flat")!!
        for (freq in EqConstants.BAND_FREQUENCIES) {
            val db = TenBandEqEngine.magnitudeResponseDb(freq, 44100f, flat)
            assertEquals("Expected 0 dB at $freq Hz", 0f, db, 0.001f)
        }
    }

    @Test
    fun singleBandBoostMatchesTargetGainAtCenterFrequency() {
        val gains = FloatArray(EqConstants.BAND_COUNT) { 0f }
        gains[5] = 6.0f // 1000 Hz
        val atCenter = TenBandEqEngine.magnitudeResponseDb(1000f, 44100f, gains)
        val farLow = TenBandEqEngine.magnitudeResponseDb(31f, 44100f, gains)
        assertEquals(6.0f, atCenter, 0.1f)
        assertTrue("Far frequency should stay near 0 dB, got $farLow", abs(farLow) < 0.2f)
    }

    @Test
    fun singleBandCutMatchesTargetGainAtCenterFrequency() {
        val gains = FloatArray(EqConstants.BAND_COUNT) { 0f }
        gains[3] = -9.0f // 250 Hz
        val atCenter = TenBandEqEngine.magnitudeResponseDb(250f, 44100f, gains)
        assertEquals(-9.0f, atCenter, 0.1f)
    }

    @Test
    fun nyquistBandBecomesIdentity() {
        val c = BiquadCoeffs.peaking(freq = 16000f, sampleRate = 22050f, gainDb = 8f)
        assertEquals(BiquadCoeffs.IDENTITY, c)
    }

    @Test
    fun disabledEnginePassesSamplesUnchanged() {
        val params = SharedEqParams().apply {
            enabled = false
            setGains(EqConstants.presetGains("Bass Boost")!!)
        }
        val engine = TenBandEqEngine().apply {
            configure(44100, 2)
            refreshIfNeeded(params, force = true)
        }
        assertFalse(engine.isActive)
        val sample = 0.4235f
        assertEquals(sample, engine.processSample(0, sample), 0f)
    }

    @Test
    fun allPresetsRoundTripAndCustomFallbackWorks() {
        for (preset in EqConstants.PRESETS) {
            val lookup = EqConstants.presetGains(preset.name)
            assertNotNull(lookup)
            assertEquals(preset.name, EqConstants.presetForGains(lookup!!))
        }
        val custom = floatArrayOf(1.5f, 0f, -3.5f, 0f, 0f, 2f, 0f, 0f, 0f, 0f)
        assertEquals(EqConstants.CUSTOM_PRESET, EqConstants.presetForGains(custom))
    }

    @Test
    fun clampGainHandlesOutOfBoundsAndNaN() {
        assertEquals(12f, EqConstants.clampGain(25f), 0f)
        assertEquals(-12f, EqConstants.clampGain(-99f), 0f)
        assertEquals(0f, EqConstants.clampGain(Float.NaN), 0f)
        assertEquals(0f, EqConstants.clampGain(Float.POSITIVE_INFINITY), 0f)
    }
}
