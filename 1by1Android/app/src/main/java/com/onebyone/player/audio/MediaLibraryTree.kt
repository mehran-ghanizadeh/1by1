package com.onebyone.player.audio

import android.net.Uri
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import com.onebyone.player.model.FolderItem
import com.onebyone.player.model.TrackItem

/**
 * Pure helper for Android Auto / MediaLibraryService browse tree IDs and [MediaItem] mapping.
 * Kept Android-context-free where possible so it is thoroughly unit-testable on JVM.
 */
object MediaLibraryTree {

    const val ROOT_ID = "onebyone_root"
    const val CURRENT_FOLDER_ID = "onebyone_current_folder"
    const val MUSIC_ROOT_ID = "onebyone_music_root"
    const val FOLDER_PREFIX = "folder:"
    const val SAF_PREFIX = "saf:"
    const val TRACK_PREFIX = "track:"

    fun buildRootItem(): MediaItem = buildBrowsableItem(
        mediaId = ROOT_ID,
        title = "1by1 Player",
        mediaType = MediaMetadata.MEDIA_TYPE_FOLDER_MIXED,
    )

    fun buildRootChildren(hasCurrentFolder: Boolean, currentFolderLabel: String): List<MediaItem> {
        val list = mutableListOf<MediaItem>()
        if (hasCurrentFolder) {
            list.add(
                buildBrowsableItem(
                    mediaId = CURRENT_FOLDER_ID,
                    title = currentFolderLabel.ifBlank { "Current Folder" },
                    subtitle = "Last opened folder",
                    mediaType = MediaMetadata.MEDIA_TYPE_FOLDER_MIXED,
                )
            )
        }
        list.add(
            buildBrowsableItem(
                mediaId = MUSIC_ROOT_ID,
                title = "Music",
                subtitle = "Device music folders",
                mediaType = MediaMetadata.MEDIA_TYPE_FOLDER_MIXED,
            )
        )
        return list
    }

    fun folderMediaId(folder: FolderItem): String {
        return if (folder.isSaf) "$SAF_PREFIX${folder.pathOrUri}" else "$FOLDER_PREFIX${folder.pathOrUri}"
    }

    fun trackMediaId(track: TrackItem): String = "$TRACK_PREFIX${track.uri}"

    fun parseFolderPath(mediaId: String): Pair<String, Boolean>? {
        return when {
            mediaId.startsWith(FOLDER_PREFIX) -> Pair(mediaId.removePrefix(FOLDER_PREFIX), false)
            mediaId.startsWith(SAF_PREFIX) -> Pair(mediaId.removePrefix(SAF_PREFIX), true)
            else -> null
        }
    }

    fun parseTrackUri(mediaId: String): String? {
        return if (mediaId.startsWith(TRACK_PREFIX)) mediaId.removePrefix(TRACK_PREFIX) else null
    }

    fun buildFolderItem(folder: FolderItem): MediaItem = buildBrowsableItem(
        mediaId = folderMediaId(folder),
        title = folder.name,
        mediaType = MediaMetadata.MEDIA_TYPE_FOLDER_MIXED,
    )

    fun buildTrackMetadata(track: TrackItem, artworkBytes: ByteArray? = null): MediaMetadata {
        val metaBuilder = MediaMetadata.Builder()
            .setTitle(track.displayName)
            .setIsBrowsable(false)
            .setIsPlayable(true)
            .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC)
        if (track.artist.isNotBlank()) {
            metaBuilder.setArtist(track.artist)
        }
        if (track.album.isNotBlank()) {
            metaBuilder.setAlbumTitle(track.album)
        }
        if (artworkBytes != null && artworkBytes.isNotEmpty()) {
            metaBuilder.setArtworkData(artworkBytes, MediaMetadata.PICTURE_TYPE_FRONT_COVER)
        }
        return metaBuilder.build()
    }

    fun buildPlayableTrackItem(track: TrackItem, artworkBytes: ByteArray? = null): MediaItem {
        val builder = MediaItem.Builder()
            .setMediaId(trackMediaId(track))
            .setMediaMetadata(buildTrackMetadata(track, artworkBytes))
        try {
            builder.setUri(Uri.parse(track.uri))
        } catch (_: RuntimeException) {
            // JVM unit test without Robolectric
        }
        return builder.build()
    }

    fun buildBrowsableItem(
        mediaId: String,
        title: String,
        subtitle: String? = null,
        mediaType: Int = MediaMetadata.MEDIA_TYPE_FOLDER_MIXED,
    ): MediaItem {
        val metaBuilder = MediaMetadata.Builder()
            .setTitle(title)
            .setIsBrowsable(true)
            .setIsPlayable(false)
            .setMediaType(mediaType)
        if (!subtitle.isNullOrBlank()) {
            metaBuilder.setSubtitle(subtitle)
        }
        return MediaItem.Builder()
            .setMediaId(mediaId)
            .setMediaMetadata(metaBuilder.build())
            .build()
    }
}
