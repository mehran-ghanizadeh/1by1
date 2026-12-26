package com.onebyone.player.audio

import androidx.media3.common.PlaybackParameters
import androidx.media3.common.audio.AudioProcessor
import androidx.media3.common.audio.AudioProcessorChain
import androidx.media3.common.audio.SonicAudioProcessor

/**
 * Audio processor chain matching the Windows (1by1Rust) signal chain:
 * decoder -> Speed/Pitch (Sonic) -> 10-band EQ.
 *
 * Media3's default chain puts user processors first and Sonic last, so the
 * EQ would run before speed/pitch. This chain puts [SonicAudioProcessor]
 * before [TenBandEqAudioProcessor] instead. Skip-silence is not used.
 */
class SpeedPitchThenEqProcessorChain(
    private val eqProcessor: TenBandEqAudioProcessor,
) : AudioProcessorChain {

    private val sonicAudioProcessor = SonicAudioProcessor()

    private val processors: Array<AudioProcessor> = arrayOf(sonicAudioProcessor, eqProcessor)

    override fun getAudioProcessors(): Array<AudioProcessor> = processors

    override fun applyPlaybackParameters(playbackParameters: PlaybackParameters): PlaybackParameters {
        sonicAudioProcessor.setSpeed(playbackParameters.speed)
        sonicAudioProcessor.setPitch(playbackParameters.pitch)
        return playbackParameters
    }

    override fun applySkipSilenceEnabled(skipSilenceEnabled: Boolean): Boolean = false

    override fun getMediaDuration(playoutDuration: Long): Long =
        sonicAudioProcessor.getMediaDuration(playoutDuration)

    override fun getSkippedOutputFrameCount(): Long = 0L
}
