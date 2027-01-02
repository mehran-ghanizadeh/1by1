package com.onebyone.player.model

import java.util.Locale

enum class NotificationArtworkMode {
    CASSETTE,
    ALBUM_ART;

    companion object {
        fun fromStored(value: String?): NotificationArtworkMode =
            entries.firstOrNull { it.name.equals(value?.trim(), ignoreCase = true) } ?: CASSETTE
    }
}

enum class RepeatMode {
    OFF,
    ALL,
    ONE;

    fun next(): RepeatMode = when (this) {
        OFF -> ALL
        ALL -> ONE
        ONE -> OFF
    }

    companion object {
        fun fromStored(value: String?): RepeatMode =
            entries.firstOrNull { it.name.equals(value, ignoreCase = true) } ?: OFF
    }
}

data class FolderItem(
    val id: String,
    val name: String,
    val pathOrUri: String,
    val isSaf: Boolean = false,
    val isStorageVolume: Boolean = false,
)

data class TrackItem(
    val id: String,
    val uri: String,
    val displayName: String,
    val extension: String,
    val durationMs: Long = 0L,
    val bitrateKbps: Int = 0,
    val sizeBytes: Long = 0L,
    val filePath: String? = null,
    val artist: String = "",
    val album: String = "",
)

data class TrackDetails(
    val displayName: String,
    val title: String = "",
    val artist: String = "",
    val album: String = "",
    val albumArtist: String = "",
    val year: String = "",
    val trackNumber: String = "",
    val genre: String = "",
    val extension: String = "",
    val durationMs: Long = 0L,
    val bitrateKbps: Int = 0,
    val sampleRateHz: Int = 0,
    val channels: Int = 0,
    val sizeBytes: Long = 0L,
    val filePath: String? = null,
    val uri: String = "",
    val artworkBytes: ByteArray? = null,
) {
    override fun equals(other: Any?): Boolean {
        if (this === other) return true
        if (other !is TrackDetails) return false
        return displayName == other.displayName &&
            title == other.title &&
            artist == other.artist &&
            album == other.album &&
            albumArtist == other.albumArtist &&
            year == other.year &&
            trackNumber == other.trackNumber &&
            genre == other.genre &&
            extension == other.extension &&
            durationMs == other.durationMs &&
            bitrateKbps == other.bitrateKbps &&
            sampleRateHz == other.sampleRateHz &&
            channels == other.channels &&
            sizeBytes == other.sizeBytes &&
            filePath == other.filePath &&
            uri == other.uri &&
            artworkBytes.contentEquals(other.artworkBytes)
    }

    override fun hashCode(): Int {
        var result = displayName.hashCode()
        result = 31 * result + uri.hashCode()
        result = 31 * result + (artworkBytes?.contentHashCode() ?: 0)
        return result
    }
}

data class BreadcrumbSegment(
    val label: String,
    val pathOrUri: String,
    val isSaf: Boolean = false,
)

data class PlayerSettings(
    val themeName: String = "System",
    val englishFont: String = "Open Sans",
    val persianFont: String = "Vazirmatn",
    val uiScale: Float = 1.0f,
    val eqEnabled: Boolean = true,
    val eqGains: List<Float> = List(10) { 0f },
    val speed: Float = 1.0f,
    val pitch: Float = 1.0f,
    val repeatMode: RepeatMode = RepeatMode.OFF,
    val shuffle: Boolean = false,
    val volume: Float = 1.0f,
    val lastFolderPath: String = "",
    val lastSafTreeUri: String = "",
    val soundFontUri: String = "",
    val soundFontName: String = "",
    /**
     * Legacy Settings -> Display -> Cassette shell value ("Random" or a fixed shell colour name).
     * No longer shown or used: the shell colour is always computed from the track's content hash.
     * Still read/written so settings saved by older versions load without errors.
     */
    val cassetteShell: String = "Random",
    /** Settings -> Display -> Notification artwork: CASSETTE (default) or ALBUM_ART. */
    val notificationArtwork: NotificationArtworkMode = NotificationArtworkMode.CASSETTE,
    /** Settings -> Display -> Lockscreen cassette: show animated cassette over lockscreen while playing. */
    val lockscreenCassette: Boolean = true,
    /** Settings -> Audio -> Headset & Bluetooth: play on connect, pause on disconnect. */
    val headsetAutoPlay: Boolean = true,
    /** Settings -> Display -> AMOLED black background: pure #000000 in fullscreen cassette view. */
    val amoledCassetteBg: Boolean = false,
    /** Last view mode: true = expanded cassette, false = normal list. */
    val cassetteExpanded: Boolean = false,
    /** Orientation lock of the expanded cassette view (only meaningful while expanded). */
    val cassetteOrientationLocked: Boolean = false,
    /** Settings -> Display -> Item height: track/folder row height as a percentage (50..200, default 100). */
    val listItemHeightPct: Int = ListItemHeight.DEFAULT,
    /** Settings -> Display -> Animation: "cassette" (default) or "dancer" (character picked per track from its hash). */
    val dancerId: String = "cassette",
)

data class PlaybackUiState(
    val currentTrack: TrackItem? = null,
    val currentArtwork: ByteArray? = null,
    val currentIndex: Int = -1,
    val isPlaying: Boolean = false,
    val positionMs: Long = 0L,
    val durationMs: Long = 0L,
    val volume: Float = 1.0f,
    val isMuted: Boolean = false,
    val repeatMode: RepeatMode = RepeatMode.OFF,
    val shuffle: Boolean = false,
    val speed: Float = 1.0f,
    val pitch: Float = 1.0f,
    val eqEnabled: Boolean = true,
    val eqGains: List<Float> = List(10) { 0f },
) {
    override fun equals(other: Any?): Boolean {
        if (this === other) return true
        if (other !is PlaybackUiState) return false
        return currentTrack == other.currentTrack &&
            currentArtwork.contentEquals(other.currentArtwork) &&
            currentIndex == other.currentIndex &&
            isPlaying == other.isPlaying &&
            positionMs == other.positionMs &&
            durationMs == other.durationMs &&
            volume == other.volume &&
            isMuted == other.isMuted &&
            repeatMode == other.repeatMode &&
            shuffle == other.shuffle &&
            speed == other.speed &&
            pitch == other.pitch &&
            eqEnabled == other.eqEnabled &&
            eqGains == other.eqGains
    }

    override fun hashCode(): Int {
        var result = currentTrack?.hashCode() ?: 0
        result = 31 * result + (currentArtwork?.contentHashCode() ?: 0)
        result = 31 * result + currentIndex
        result = 31 * result + isPlaying.hashCode()
        result = 31 * result + positionMs.hashCode()
        result = 31 * result + durationMs.hashCode()
        return result
    }
}

object Formatters {
    val SUPPORTED_AUDIO_EXTENSIONS: Set<String> = setOf(
        "mp3", "flac", "ogg", "opus", "wav", "m4a", "aac",
        "wma", "webm", "weba", "amr", "3gp", "3gpp", "mid", "midi", "rmi", "kar",
        "mp2", "mp1", "mpa", "m4b", "m4r", "mp4", "aiff", "aif", "aifc", "ape", "wv",
        "mka", "oga", "spx", "ac3", "eac3", "ec3", "dts"
    )

    private val INVALID_FILENAME_CHARS = charArrayOf('/', '\\', ':', '*', '?', '"', '<', '>', '|', '\u0000')

    fun isSupportedAudioFile(fileName: String): Boolean {
        val ext = fileExtension(fileName)
        return ext.isNotEmpty() && ext in SUPPORTED_AUDIO_EXTENSIONS
    }

    fun fileExtension(fileName: String): String {
        val dot = fileName.lastIndexOf('.')
        if (dot <= 0 || dot == fileName.length - 1) return ""
        return fileName.substring(dot + 1).lowercase(Locale.ROOT)
    }

    /** Returns an error message if [newName] is invalid, or null if valid. */
    fun validateFileName(newName: String): String? {
        val trimmed = newName.trim()
        if (trimmed.isEmpty()) return "File name cannot be empty"
        if (trimmed == "." || trimmed == "..") return "Invalid file name"
        if (trimmed.any { it in INVALID_FILENAME_CHARS || it.code < 0x20 }) {
            return "File name contains invalid characters"
        }
        return null
    }

    fun formatDuration(ms: Long): String {
        if (ms <= 0L) return "00:00"
        if (SafeAudio.duration(ms) == 0L) return ""
        val totalSeconds = ms / 1000L
        val hours = totalSeconds / 3600L
        val minutes = (totalSeconds % 3600L) / 60L
        val seconds = totalSeconds % 60L
        return if (hours > 0L) {
            String.format(Locale.US, "%d:%02d:%02d", hours, minutes, seconds)
        } else {
            String.format(Locale.US, "%02d:%02d", minutes, seconds)
        }
    }

    fun formatFileSize(bytes: Long): String {
        if (bytes <= 0L) return "0 B"
        return when {
            bytes >= 1024L * 1024L * 1024L -> String.format(Locale.US, "%.2f GB", bytes / (1024.0 * 1024.0 * 1024.0))
            bytes >= 1024L * 1024L -> String.format(Locale.US, "%.2f MB", bytes / (1024.0 * 1024.0))
            bytes >= 1024L -> String.format(Locale.US, "%.1f KB", bytes / 1024.0)
            else -> "$bytes B"
        }
    }

    fun formatArtistAlbum(artist: String, album: String): String {
        val a = artist.trim()
        val al = album.trim()
        return when {
            a.isNotEmpty() && al.isNotEmpty() -> "$a · $al"
            a.isNotEmpty() -> a
            al.isNotEmpty() -> al
            else -> ""
        }
    }

    fun formatTrackTechInfo(extension: String, bitrateKbps: Int, durationMs: Long): String {
        val parts = mutableListOf<String>()
        if (extension.isNotBlank()) {
            parts.add(extension.uppercase(Locale.ROOT))
        }
        if (bitrateKbps > 0) {
            parts.add("$bitrateKbps kbps")
        }
        if (SafeAudio.duration(durationMs) > 0L) {
            parts.add(formatDuration(durationMs))
        }
        return parts.joinToString(" · ")
    }

    /** "Mono" / "Stereo" / "N ch", or "" when the channel count is unknown. */
    fun formatChannels(channels: Int): String = when {
        channels <= 0 -> ""
        channels == 1 -> "Mono"
        channels == 2 -> "Stereo"
        else -> "$channels ch"
    }

    /** Label of the merged bitrate/channels row: "Bitrate (Ch)" when channels are known, else "Bitrate". */
    fun bitrateChannelsLabel(channels: Int): String =
        if (formatChannels(channels).isNotEmpty()) "Bitrate (Ch)" else "Bitrate"

    /**
     * Value of the merged bitrate/channels row, channels in parentheses when known:
     * "320 kbps (Stereo)", "320 kbps", "(Stereo)"; "" if neither is known.
     */
    fun formatBitrateChannels(bitrateKbps: Int, channels: Int): String {
        val bitrate = if (bitrateKbps > 0) "$bitrateKbps kbps" else ""
        val ch = formatChannels(channels)
        return when {
            ch.isEmpty() -> bitrate
            bitrate.isEmpty() -> "($ch)"
            else -> "$bitrate ($ch)"
        }
    }

    /**
     * Parent folder of a track for the details page (never repeats the file name).
     * Filesystem paths: "/storage/emulated/0/Music/Dariush/song.mp3" -> "/storage/emulated/0/Music/Dariush".
     * SAF document URIs: the document id's folder, mapped to a storage path when it is a
     * external-storage volume ("primary:Music/Dariush/song.mp3" -> "/storage/emulated/0/Music/Dariush").
     * Returns null when no folder can be determined (e.g. plain MediaStore ids).
     */
    fun parentFolderForDisplay(filePath: String?, uri: String, displayName: String): String? {
        if (!filePath.isNullOrBlank()) return parentOfPath(filePath)
        if (uri.isBlank()) return null
        val decoded = percentDecode(uri)
        if (decoded.startsWith("file:")) {
            val p = decoded.removePrefix("file://").removePrefix("file:")
            return parentOfPath(p)
        }
        val marker = "/document/"
        val idx = decoded.lastIndexOf(marker)
        if (idx < 0) {
            // Some providers expose a real path as the last segments; only trust it if it ends with the file name.
            if (displayName.isNotBlank() && decoded.startsWith("content:") && decoded.endsWith("/$displayName")) {
                val before = decoded.removeSuffix("/$displayName")
                val slash = before.indexOf('/', "content://".length)
                if (slash >= 0) return before.substring(slash).ifBlank { null }
            }
            return null
        }
        val docId = decoded.substring(idx + marker.length).substringBefore('?').substringBefore('#')
        val parentId = parentOfDocumentId(docId) ?: return null
        return storagePathOfDocumentId(parentId)
    }

    private fun parentOfPath(path: String): String? {
        val trimmed = path.trimEnd('/', '\\')
        val slash = maxOf(trimmed.lastIndexOf('/'), trimmed.lastIndexOf('\\'))
        if (slash < 0) return null
        if (slash == 0) return "/"
        return trimmed.substring(0, slash)
    }

    private fun parentOfDocumentId(docId: String): String? {
        val slash = docId.lastIndexOf('/')
        if (slash >= 0) return docId.substring(0, slash).ifBlank { null }
        // File sits directly in the volume root, e.g. "primary:song.mp3".
        val colon = docId.indexOf(':')
        if (colon >= 0) return docId.substring(0, colon + 1)
        return null
    }

    private fun storagePathOfDocumentId(docId: String): String {
        val colon = docId.indexOf(':')
        if (colon <= 0) return docId
        val volume = docId.substring(0, colon)
        val rel = docId.substring(colon + 1).trim('/')
        val root = if (volume.equals("primary", ignoreCase = true)) "/storage/emulated/0" else "/storage/$volume"
        return if (rel.isEmpty()) root else "$root/$rel"
    }

    private fun percentDecode(value: String): String {
        if (!value.contains('%')) return value
        return try {
            // Keep '+' literal (URLDecoder would turn it into a space).
            java.net.URLDecoder.decode(value.replace("+", "%2B"), "UTF-8")
        } catch (_: Exception) {
            value
        }
    }

    fun buildFileSystemBreadcrumbs(path: String): List<BreadcrumbSegment> {
        val normalized = path.trimEnd('/', '\\')
        if (normalized.isEmpty()) return emptyList()

        val primaryRoot = "/storage/emulated/0"
        if (normalized == primaryRoot) {
            return listOf(BreadcrumbSegment("Internal", primaryRoot, isSaf = false))
        }
        if (normalized.startsWith("$primaryRoot/")) {
            val result = mutableListOf(BreadcrumbSegment("Internal", primaryRoot, isSaf = false))
            val remainder = normalized.removePrefix("$primaryRoot/")
            var acc = primaryRoot
            for (part in remainder.split('/').filter { it.isNotEmpty() }) {
                acc = "$acc/$part"
                result.add(BreadcrumbSegment(part, acc, isSaf = false))
            }
            return result
        }

        val result = mutableListOf<BreadcrumbSegment>()
        var acc = ""
        for (part in normalized.split('/').filter { it.isNotEmpty() }) {
            acc = "$acc/$part"
            result.add(BreadcrumbSegment(part, acc, isSaf = false))
        }
        return result
    }
}

/** Settings -> Display -> Item height (percentage of the default list row height). */
object ListItemHeight {
    const val MIN = 50
    const val MAX = 200
    const val DEFAULT = 100
    const val STEP = 5
    const val BASE_ROW_HEIGHT_DP = 29f

    /** Clamps to 50..200 and snaps to the nearest 5 % step. */
    fun sanitize(pct: Int): Int {
        val clamped = pct.coerceIn(MIN, MAX)
        val snapped = MIN + Math.round((clamped - MIN).toFloat() / STEP) * STEP
        return snapped.coerceIn(MIN, MAX)
    }

    fun sanitize(pct: Float): Int = if (pct.isNaN()) DEFAULT else sanitize(Math.round(pct))

    /** Row height in dp for [pct] percent of the default 29 dp row. */
    fun rowHeightDp(pct: Int): Float = BASE_ROW_HEIGHT_DP * (sanitize(pct) / 100f)
}

