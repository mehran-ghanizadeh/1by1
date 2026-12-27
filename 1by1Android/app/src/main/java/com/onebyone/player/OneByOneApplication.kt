package com.onebyone.player

import android.app.Application
import com.onebyone.player.audio.SharedEqParams
import com.onebyone.player.audio.midi.MidiSoundFontManager
import com.onebyone.player.data.SettingsRepository
import com.onebyone.player.model.PlayerSettings
import com.onebyone.player.model.TrackItem
import com.onebyone.player.ui.cassette.CassetteShellColor
import com.onebyone.player.ui.cassette.TrackColorFingerprint
import com.onebyone.player.ui.cassette.TrackColorHash
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

class OneByOneApplication : Application() {
    lateinit var eqParams: SharedEqParams
        private set
    lateinit var settingsRepository: SettingsRepository
        private set
    lateinit var soundFontManager: MidiSoundFontManager
        private set

    private val _settingsFlow = MutableStateFlow(PlayerSettings())
    val settingsFlow: StateFlow<PlayerSettings> = _settingsFlow.asStateFlow()

    private val cassetteLock = Any()
    /** Last resolved colours, kept while playback is stopped (no track). */
    private var lastHue: Float? = null
    private var lastShell: CassetteShellColor = CassetteShellColor.Slate

    override fun onCreate() {
        super.onCreate()
        settingsRepository = SettingsRepository(this)
        val saved = settingsRepository.load()
        _settingsFlow.value = saved
        eqParams = SharedEqParams().apply {
            enabled = saved.eqEnabled
            setGains(saved.eqGains.toFloatArray())
        }
        soundFontManager = MidiSoundFontManager(this).apply {
            setSoundFontUri(saved.soundFontUri)
        }
    }

    fun updateSettings(mutator: PlayerSettings.() -> PlayerSettings): PlayerSettings {
        val next = _settingsFlow.value.mutator()
        _settingsFlow.value = next
        settingsRepository.save(next)
        return next
    }

    /**
     * Resolves the consistent (label hue, plastic shell colour) for [track] and [shellPreference]
     * shared between the main UI, lockscreen cassette, and media notification artwork.
     * Colours come from the track's content fingerprint (file-name hash as fallback), so the same
     * song always gets the same colours, matching the Windows build.
     * May read up to 64 KiB of the file on first use (cached afterwards): call off the main thread.
     */
    fun resolveCassetteStyle(track: TrackItem?, shellPreference: String): Pair<Float?, CassetteShellColor> {
        val hash = track?.let { TrackColorFingerprint.hashForTrack(this, it) }
        return resolveFromHash(track != null, hash, shellPreference)
    }

    /** Same as [resolveCassetteStyle] when only a track id / path / URI string is known. */
    fun resolveCassetteStyle(trackKey: String?, shellPreference: String): Pair<Float?, CassetteShellColor> {
        val hash = trackKey?.let { TrackColorFingerprint.hashForKey(this, it) }
        return resolveFromHash(trackKey != null, hash, shellPreference)
    }

    private fun resolveFromHash(hasTrack: Boolean, hash: ULong?, shellPreference: String): Pair<Float?, CassetteShellColor> {
        val pref = CassetteShellColor.fromSetting(shellPreference)
        return synchronized(cassetteLock) {
            if (hasTrack && hash != null) {
                lastHue = TrackColorHash.labelHue(hash)
                lastShell = if (pref == CassetteShellColor.Random) TrackColorHash.randomShell(hash) else pref
            } else if (pref != CassetteShellColor.Random) {
                lastShell = pref
            }
            lastHue to lastShell
        }
    }
}
