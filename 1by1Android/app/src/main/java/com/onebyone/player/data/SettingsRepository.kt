package com.onebyone.player.data

import android.content.Context
import com.onebyone.player.model.PlayerSettings
import com.onebyone.player.model.RepeatMode
import com.onebyone.player.ui.cassette.CassetteShellColor

class SettingsRepository(context: Context) {
    private val prefs = context.getSharedPreferences("onebyone_settings", Context.MODE_PRIVATE)

    fun load(): PlayerSettings {
        val gainsRaw = prefs.getString(KEY_EQ_GAINS, null)
        val gains = if (!gainsRaw.isNullOrBlank()) {
            val parsed = gainsRaw.split(',').mapNotNull { it.toFloatOrNull() }
            if (parsed.size == 10) parsed else List(10) { 0f }
        } else {
            List(10) { 0f }
        }
        return PlayerSettings(
            themeName = prefs.getString(KEY_THEME, "System") ?: "System",
            englishFont = prefs.getString(KEY_ENGLISH_FONT, "Open Sans") ?: "Open Sans",
            persianFont = prefs.getString(KEY_PERSIAN_FONT, "Vazirmatn") ?: "Vazirmatn",
            uiScale = prefs.getFloat(KEY_UI_SCALE, 1.0f).coerceIn(0.8f, 1.4f),
            eqEnabled = prefs.getBoolean(KEY_EQ_ENABLED, true),
            eqGains = gains,
            speed = prefs.getFloat(KEY_SPEED, 1.0f).coerceIn(0.5f, 2.0f),
            pitch = prefs.getFloat(KEY_PITCH, 1.0f).coerceIn(0.5f, 2.0f),
            repeatMode = RepeatMode.fromStored(prefs.getString(KEY_REPEAT, RepeatMode.OFF.name)),
            shuffle = prefs.getBoolean(KEY_SHUFFLE, false),
            volume = prefs.getFloat(KEY_VOLUME, 1.0f).coerceIn(0f, 1f),
            lastFolderPath = prefs.getString(KEY_LAST_FOLDER, "") ?: "",
            lastSafTreeUri = prefs.getString(KEY_LAST_SAF_URI, "") ?: "",
            soundFontUri = prefs.getString(KEY_SOUNDFONT_URI, "") ?: "",
            soundFontName = prefs.getString(KEY_SOUNDFONT_NAME, "") ?: "",
            cassetteShell = CassetteShellColor.sanitizeSetting(prefs.getString(KEY_CASSETTE_SHELL, "Random")),
        )
    }

    fun save(settings: PlayerSettings) {
        prefs.edit()
            .putString(KEY_THEME, settings.themeName)
            .putString(KEY_ENGLISH_FONT, settings.englishFont)
            .putString(KEY_PERSIAN_FONT, settings.persianFont)
            .putFloat(KEY_UI_SCALE, settings.uiScale)
            .putBoolean(KEY_EQ_ENABLED, settings.eqEnabled)
            .putString(KEY_EQ_GAINS, settings.eqGains.joinToString(","))
            .putFloat(KEY_SPEED, settings.speed)
            .putFloat(KEY_PITCH, settings.pitch)
            .putString(KEY_REPEAT, settings.repeatMode.name)
            .putBoolean(KEY_SHUFFLE, settings.shuffle)
            .putFloat(KEY_VOLUME, settings.volume)
            .putString(KEY_LAST_FOLDER, settings.lastFolderPath)
            .putString(KEY_LAST_SAF_URI, settings.lastSafTreeUri)
            .putString(KEY_SOUNDFONT_URI, settings.soundFontUri)
            .putString(KEY_SOUNDFONT_NAME, settings.soundFontName)
            .putString(KEY_CASSETTE_SHELL, CassetteShellColor.sanitizeSetting(settings.cassetteShell))
            .apply()
    }

    companion object {
        private const val KEY_THEME = "theme_name"
        private const val KEY_ENGLISH_FONT = "english_font"
        private const val KEY_PERSIAN_FONT = "persian_font"
        private const val KEY_UI_SCALE = "ui_scale"
        private const val KEY_EQ_ENABLED = "eq_enabled"
        private const val KEY_EQ_GAINS = "eq_gains"
        private const val KEY_SPEED = "speed"
        private const val KEY_PITCH = "pitch"
        private const val KEY_REPEAT = "repeat_mode"
        private const val KEY_SHUFFLE = "shuffle"
        private const val KEY_VOLUME = "volume"
        private const val KEY_LAST_FOLDER = "last_folder"
        private const val KEY_LAST_SAF_URI = "last_saf_uri"
        private const val KEY_SOUNDFONT_URI = "soundfont_uri"
        private const val KEY_SOUNDFONT_NAME = "soundfont_name"
        private const val KEY_CASSETTE_SHELL = "cassette_shell"
    }
}
