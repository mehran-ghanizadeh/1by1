package com.onebyone.player.data

import android.content.Context
import com.onebyone.player.model.NotificationArtworkMode
import com.onebyone.player.model.ListItemHeight
import com.onebyone.player.model.PlayerSettings
import com.onebyone.player.model.RepeatMode
import com.onebyone.player.ui.dancer.DancerCatalog

class SettingsRepository(context: Context) {
    private val prefs = context.getSharedPreferences("onebyone_settings", Context.MODE_PRIVATE)

    fun load(): PlayerSettings {
        val viewMode = loadViewMode()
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
            cassetteShell = readLegacyCassetteShell(),
            notificationArtwork = NotificationArtworkMode.fromStored(
                prefs.getString(KEY_NOTIFICATION_ARTWORK, NotificationArtworkMode.CASSETTE.name)
            ),
            lockscreenCassette = prefs.getBoolean(KEY_LOCKSCREEN_CASSETTE, true),
            headsetAutoPlay = prefs.getBoolean(KEY_HEADSET_AUTO_PLAY, true),
            amoledCassetteBg = prefs.getBoolean(KEY_AMOLED_CASSETTE_BG, false),
            cassetteExpanded = viewMode.cassetteExpanded,
            cassetteOrientationLocked = viewMode.orientationLocked,
            listItemHeightPct = ListItemHeight.sanitize(prefs.getInt(KEY_LIST_ITEM_HEIGHT, ListItemHeight.DEFAULT)),
            dancerId = DancerCatalog.sanitize(prefs.getString(KEY_DANCER_ID, DancerCatalog.CASSETTE_ID)),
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
            .putString(KEY_CASSETTE_SHELL, settings.cassetteShell)
            .putString(KEY_NOTIFICATION_ARTWORK, settings.notificationArtwork.name)
            .putBoolean(KEY_LOCKSCREEN_CASSETTE, settings.lockscreenCassette)
            .putBoolean(KEY_HEADSET_AUTO_PLAY, settings.headsetAutoPlay)
            .putBoolean(KEY_AMOLED_CASSETTE_BG, settings.amoledCassetteBg)
            .putInt(KEY_LIST_ITEM_HEIGHT, ListItemHeight.sanitize(settings.listItemHeightPct))
            .putString(KEY_DANCER_ID, DancerCatalog.sanitize(settings.dancerId))
            // View mode is written separately by saveViewMode (immediately on every switch), so a
            // settings save from a stale snapshot can never overwrite it.
            .apply()
    }

    /**
     * Legacy "Cassette shell" preference. The setting was removed (shell colour is always hash-driven),
     * but the stored value is still read tolerantly: any type / value is accepted and never throws.
     */
    private fun readLegacyCassetteShell(): String = try {
        (prefs.all[KEY_CASSETTE_SHELL] as? String) ?: "Random"
    } catch (_: Throwable) {
        "Random"
    }

    /** Current view mode: expanded cassette vs normal list, plus the expanded view's orientation lock. */
    fun loadViewMode(): SavedViewMode = ViewModeRestore.sanitize(
        expanded = prefs.getBoolean(KEY_CASSETTE_EXPANDED, false),
        locked = prefs.getBoolean(KEY_CASSETTE_ORIENTATION_LOCKED, false),
    )

    /** Persists the view mode right away (synchronously, so it survives an immediate process kill). */
    fun saveViewMode(expanded: Boolean, orientationLocked: Boolean) {
        val mode = ViewModeRestore.sanitize(expanded, orientationLocked)
        if (prefs.getBoolean(KEY_CASSETTE_EXPANDED, false) == mode.cassetteExpanded &&
            prefs.getBoolean(KEY_CASSETTE_ORIENTATION_LOCKED, false) == mode.orientationLocked
        ) {
            return
        }
        prefs.edit()
            .putBoolean(KEY_CASSETTE_EXPANDED, mode.cassetteExpanded)
            .putBoolean(KEY_CASSETTE_ORIENTATION_LOCKED, mode.orientationLocked)
            .commit()
    }

    fun loadPlaybackSession(): SavedPlaybackSession? =
        PlaybackSessionCodec.decode(prefs.getString(KEY_PLAYBACK_SESSION, null))

    /** Saves the last queue / track / position. Pass null to forget the saved session. */
    fun savePlaybackSession(session: SavedPlaybackSession?) {
        val editor = prefs.edit()
        if (session == null || session.queue.isEmpty()) {
            editor.remove(KEY_PLAYBACK_SESSION)
        } else {
            editor.putString(KEY_PLAYBACK_SESSION, PlaybackSessionCodec.encode(session))
        }
        editor.apply()
    }

    /** Updates only the saved position (keeps the saved queue / track). */
    fun savePlaybackPosition(positionMs: Long) {
        val saved = loadPlaybackSession() ?: return
        val pos = positionMs.coerceAtLeast(0L)
        if (saved.positionMs == pos) return
        prefs.edit().putString(KEY_PLAYBACK_SESSION, PlaybackSessionCodec.encode(saved.copy(positionMs = pos))).apply()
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
        private const val KEY_NOTIFICATION_ARTWORK = "notification_artwork"
        private const val KEY_LOCKSCREEN_CASSETTE = "lockscreen_cassette"
        private const val KEY_HEADSET_AUTO_PLAY = "headset_auto_play"
        private const val KEY_AMOLED_CASSETTE_BG = "amoled_cassette_bg"
        private const val KEY_CASSETTE_EXPANDED = "view_cassette_expanded"
        private const val KEY_CASSETTE_ORIENTATION_LOCKED = "view_cassette_orientation_locked"
        private const val KEY_PLAYBACK_SESSION = "playback_session"
        private const val KEY_LIST_ITEM_HEIGHT = "list_item_height_pct"
        private const val KEY_DANCER_ID = "dancer_id"
    }
}


