package com.onebyone.player

import androidx.media3.common.C
import androidx.media3.common.PlaybackParameters
import androidx.media3.common.audio.AudioProcessor.AudioFormat
import androidx.media3.common.audio.SonicAudioProcessor
import com.onebyone.player.audio.BiquadCoeffs
import com.onebyone.player.audio.BiquadState
import com.onebyone.player.audio.EqConstants
import com.onebyone.player.audio.SharedEqParams
import com.onebyone.player.audio.SpeedPitchThenEqProcessorChain
import com.onebyone.player.audio.TenBandEqAudioProcessor
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.abs

class SpeedPitchThenEqProcessorChainTest {

    private val format = AudioFormat(44100, 2, C.ENCODING_PCM_16BIT)

    private fun pcm(frames: Int): ByteBuffer {
        val buf = ByteBuffer.allocateDirect(frames * 2 * 2).order(ByteOrder.nativeOrder())
        for (i in 0 until frames) {
            val v = (Math.sin(i * 0.05) * 12000).toInt().toShort()
            buf.putShort(v)
            buf.putShort(v)
        }
        buf.flip()
        return buf
    }

    @Test
    fun chainOrdersSonicSpeedPitchBeforeTenBandEq() {
        val eq = TenBandEqAudioProcessor(SharedEqParams())
        val chain = SpeedPitchThenEqProcessorChain(eq)
        val processors = chain.getAudioProcessors()
        assertEquals(2, processors.size)
        assertTrue("First processor must be SonicAudioProcessor", processors[0] is SonicAudioProcessor)
        assertSame("Second processor must be the 10-band EQ", eq, processors[1])
    }

    @Test
    fun applyPlaybackParametersIsForwardedToSonicAndReturnedUnchanged() {
        val chain = SpeedPitchThenEqProcessorChain(TenBandEqAudioProcessor(SharedEqParams()))
        val sonic = chain.getAudioProcessors()[0]

        val params = PlaybackParameters(1.5f, 0.8f)
        assertEquals(params, chain.applyPlaybackParameters(params))

        sonic.configure(format)
        sonic.flush()
        assertTrue("Sonic should be active after a non-1x speed/pitch change", sonic.isActive)

        // Feed 1 s of audio at 1.5x speed: playout duration is ~2/3 of the media duration.
        sonic.queueInput(pcm(44100))
        val playoutUs = 1_000_000L * sonic.getOutput().remaining() / (44100L * 4L)
        val mediaUs = chain.getMediaDuration(playoutUs)
        assertTrue("media=$mediaUs playout=$playoutUs", mediaUs > playoutUs * 1.3 && mediaUs < playoutUs * 1.7)

        // Back to 1x/1x: Sonic becomes inactive (pass-through).
        chain.applyPlaybackParameters(PlaybackParameters(1f, 1f))
        sonic.flush()
        assertFalse(sonic.isActive)
    }

    @Test
    fun skipSilenceIsDisabledAndNoFramesAreSkipped() {
        val chain = SpeedPitchThenEqProcessorChain(TenBandEqAudioProcessor(SharedEqParams()))
        assertFalse(chain.applySkipSilenceEnabled(true))
        assertFalse(chain.applySkipSilenceEnabled(false))
        assertEquals(0L, chain.getSkippedOutputFrameCount())
    }

    @Test
    fun biquadStateFlushesDenormalsToZero() {
        val state = BiquadState()
        val c = BiquadCoeffs.peaking(31f, 44100f, 6f, EqConstants.Q)
        state.process(c, 1e-19f)
        for (i in 0 until 20000) state.process(c, 0f)
        assertTrue(state.z1 == 0f || abs(state.z1) >= BiquadState.DENORMAL_THRESHOLD)
        assertTrue(state.z2 == 0f || abs(state.z2) >= BiquadState.DENORMAL_THRESHOLD)
    }
}
