package com.onebyone.player

import android.app.Application
import com.onebyone.player.audio.SharedEqParams
import com.onebyone.player.audio.midi.MidiSoundFontManager
import com.onebyone.player.data.SettingsRepository

class OneByOneApplication : Application() {
    lateinit var eqParams: SharedEqParams
        private set
    lateinit var settingsRepository: SettingsRepository
        private set
    lateinit var soundFontManager: MidiSoundFontManager
        private set

    override fun onCreate() {
        super.onCreate()
        settingsRepository = SettingsRepository(this)
        val saved = settingsRepository.load()
        eqParams = SharedEqParams().apply {
            enabled = saved.eqEnabled
            setGains(saved.eqGains.toFloatArray())
        }
        soundFontManager = MidiSoundFontManager(this).apply {
            setSoundFontUri(saved.soundFontUri)
        }
    }
}
