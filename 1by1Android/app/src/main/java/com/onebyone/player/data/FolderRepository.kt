package com.onebyone.player.data

import android.content.Context
import android.media.MediaMetadataRetriever
import android.media.MediaScannerConnection
import android.net.Uri
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.MediaStore
import androidx.documentfile.provider.DocumentFile
import com.onebyone.player.audio.midi.MidiFileParser
import com.onebyone.player.model.BreadcrumbSegment
import com.onebyone.player.model.FolderItem
import com.onebyone.player.model.Formatters
import com.onebyone.player.model.TrackItem
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File

data class FolderScanResult(
    val currentPathOrUri: String,
    val isSaf: Boolean,
    val breadcrumbs: List<BreadcrumbSegment>,
    val parentPathOrUri: String?,
    val folders: List<FolderItem>,
    val tracks: List<TrackItem>,
)

class FolderRepository(private val context: Context) {

    fun defaultStartDirectory(): String {
        val ext = Environment.getExternalStorageDirectory()
        val music = File(ext, "Music")
        return if (music.exists() && music.isDirectory) {
            music.absolutePath
        } else {
            ext.absolutePath
        }
    }

    suspend fun scanFileSystemFolder(path: String): FolderScanResult = withContext(Dispatchers.IO) {
        val dir = File(path)
        val effectiveDir = if (dir.exists() && dir.isDirectory) dir else File(defaultStartDirectory())
        val children = effectiveDir.listFiles().orEmpty()

        val folders = children
            .filter { it.isDirectory && !it.name.startsWith(".") }
            .sortedBy { it.name.lowercase() }
            .map { sub ->
                FolderItem(
                    id = sub.absolutePath,
                    name = sub.name,
                    pathOrUri = sub.absolutePath,
                    isSaf = false,
                )
            }

        val mediaStoreMeta = queryMediaStoreMetadata(effectiveDir.absolutePath)

        val tracks = children
            .filter { it.isFile && Formatters.isSupportedAudioFile(it.name) }
            .sortedBy { it.name.lowercase() }
            .map { file ->
                val cached = mediaStoreMeta[file.absolutePath]
                TrackItem(
                    id = file.absolutePath,
                    uri = Uri.fromFile(file).toString(),
                    displayName = file.name,
                    extension = Formatters.fileExtension(file.name),
                    durationMs = cached?.durationMs ?: 0L,
                    bitrateKbps = cached?.bitrateKbps ?: 0,
                    sizeBytes = file.length(),
                    filePath = file.absolutePath,
                    artist = cached?.artist.orEmpty(),
                    album = cached?.album.orEmpty(),
                )
            }

        val rootPath = Environment.getExternalStorageDirectory().absolutePath
        val parent = effectiveDir.parentFile?.absolutePath?.takeIf {
            effectiveDir.absolutePath != rootPath && effectiveDir.absolutePath != "/"
        }

        FolderScanResult(
            currentPathOrUri = effectiveDir.absolutePath,
            isSaf = false,
            breadcrumbs = Formatters.buildFileSystemBreadcrumbs(effectiveDir.absolutePath),
            parentPathOrUri = parent,
            folders = folders,
            tracks = tracks,
        )
    }

    suspend fun scanSafFolder(
        treeUriString: String,
        stack: List<BreadcrumbSegment> = emptyList(),
    ): FolderScanResult = withContext(Dispatchers.IO) {
        val uri = Uri.parse(treeUriString)
        val doc = DocumentFile.fromTreeUri(context, uri)
            ?: return@withContext FolderScanResult(
                currentPathOrUri = treeUriString,
                isSaf = true,
                breadcrumbs = stack,
                parentPathOrUri = null,
                folders = emptyList(),
                tracks = emptyList(),
            )

        val docName = doc.name ?: "Folder"
        val breadcrumbs = if (stack.isNotEmpty()) {
            stack
        } else {
            listOf(BreadcrumbSegment(docName, treeUriString, isSaf = true))
        }

        val children = doc.listFiles()
        val folders = children
            .filter { it.isDirectory && !(it.name ?: "").startsWith(".") }
            .sortedBy { (it.name ?: "").lowercase() }
            .map { sub ->
                FolderItem(
                    id = sub.uri.toString(),
                    name = sub.name ?: "Folder",
                    pathOrUri = sub.uri.toString(),
                    isSaf = true,
                )
            }

        val tracks = children
            .filter { it.isFile && Formatters.isSupportedAudioFile(it.name ?: "") }
            .sortedBy { (it.name ?: "").lowercase() }
            .map { file ->
                val name = file.name ?: "Audio"
                TrackItem(
                    id = file.uri.toString(),
                    uri = file.uri.toString(),
                    displayName = name,
                    extension = Formatters.fileExtension(name),
                    sizeBytes = file.length(),
                    filePath = null,
                )
            }

        val parent = if (breadcrumbs.size >= 2) breadcrumbs[breadcrumbs.size - 2].pathOrUri else null

        FolderScanResult(
            currentPathOrUri = treeUriString,
            isSaf = true,
            breadcrumbs = breadcrumbs,
            parentPathOrUri = parent,
            folders = folders,
            tracks = tracks,
        )
    }

    suspend fun enrichTrackMetadata(track: TrackItem): TrackItem = withContext(Dispatchers.IO) {
        if (MidiFileParser.isMidiExtension(track.extension)) {
            return@withContext try {
                val bytes = if (track.filePath != null) {
                    File(track.filePath).readBytes()
                } else {
                    context.contentResolver.openInputStream(Uri.parse(track.uri))?.use { it.readBytes() }
                }
                if (bytes != null) {
                    val durMs = MidiFileParser.probeDurationMs(bytes)
                    track.copy(durationMs = durMs.takeIf { it > 0L } ?: track.durationMs)
                } else {
                    track
                }
            } catch (_: Throwable) {
                track
            }
        }

        val retriever = MediaMetadataRetriever()
        try {
            if (track.filePath != null) {
                retriever.setDataSource(track.filePath)
            } else {
                retriever.setDataSource(context, Uri.parse(track.uri))
            }
            val durMs = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)
                ?.toLongOrNull() ?: track.durationMs
            val bps = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_BITRATE)
                ?.toLongOrNull() ?: 0L
            val bitrateKbps = if (bps > 0L) (bps / 1000L).toInt() else track.bitrateKbps
            val artist = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ARTIST)
                ?.trim()?.takeIf { it.isNotEmpty() } ?: track.artist
            val album = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ALBUM)
                ?.trim()?.takeIf { it.isNotEmpty() } ?: track.album
            track.copy(
                durationMs = durMs,
                bitrateKbps = bitrateKbps,
                artist = artist,
                album = album,
            )
        } catch (_: Throwable) {
            track
        } finally {
            try {
                retriever.release()
            } catch (_: Throwable) {
            }
        }
    }

    suspend fun renameTrack(track: TrackItem, requestedName: String): Result<TrackItem> =
        withContext(Dispatchers.IO) {
            val validationError = Formatters.validateFileName(requestedName)
            if (validationError != null) {
                return@withContext Result.failure(IllegalArgumentException(validationError))
            }
            val newName = requestedName.trim()
            if (newName == track.displayName) {
                return@withContext Result.success(track)
            }

            try {
                if (track.filePath != null) {
                    val oldFile = File(track.filePath)
                    if (!oldFile.exists()) {
                        return@withContext Result.failure(IllegalStateException("File no longer exists"))
                    }
                    val newFile = File(oldFile.parentFile, newName)
                    if (newFile.exists()) {
                        return@withContext Result.failure(IllegalStateException("A file with that name already exists"))
                    }
                    if (!oldFile.renameTo(newFile)) {
                        return@withContext Result.failure(
                            IllegalStateException("Could not rename file (check storage write permission)")
                        )
                    }
                    MediaScannerConnection.scanFile(
                        context,
                        arrayOf(oldFile.absolutePath, newFile.absolutePath),
                        null,
                        null,
                    )
                    Result.success(
                        track.copy(
                            id = newFile.absolutePath,
                            uri = Uri.fromFile(newFile).toString(),
                            displayName = newFile.name,
                            extension = Formatters.fileExtension(newFile.name),
                            filePath = newFile.absolutePath,
                        )
                    )
                } else {
                    val uri = Uri.parse(track.uri)
                    val renamedUri = DocumentsContract.renameDocument(context.contentResolver, uri, newName)
                        ?: return@withContext Result.failure(
                            IllegalStateException("Could not rename document (grant folder write access via Pick Folder)")
                        )
                    Result.success(
                        track.copy(
                            id = renamedUri.toString(),
                            uri = renamedUri.toString(),
                            displayName = newName,
                            extension = Formatters.fileExtension(newName),
                        )
                    )
                }
            } catch (t: Throwable) {
                Result.failure(t)
            }
        }

    suspend fun deleteTrack(track: TrackItem): Result<Unit> = withContext(Dispatchers.IO) {
        try {
            if (track.filePath != null) {
                val file = File(track.filePath)
                if (file.exists() && !file.delete()) {
                    return@withContext Result.failure(
                        IllegalStateException("Could not delete file (check storage write permission)")
                    )
                }
                MediaScannerConnection.scanFile(context, arrayOf(file.absolutePath), null, null)
                Result.success(Unit)
            } else {
                val uri = Uri.parse(track.uri)
                val deleted = DocumentsContract.deleteDocument(context.contentResolver, uri)
                if (!deleted) {
                    return@withContext Result.failure(
                        IllegalStateException("Could not delete document (grant folder write access via Pick Folder)")
                    )
                }
                Result.success(Unit)
            }
        } catch (t: Throwable) {
            Result.failure(t)
        }
    }

    fun trackFromExternalUri(uri: Uri): TrackItem {
        var displayName = uri.lastPathSegment?.substringAfterLast('/') ?: "Audio"
        try {
            context.contentResolver.query(uri, arrayOf(MediaStore.MediaColumns.DISPLAY_NAME), null, null, null)
                ?.use { cursor ->
                    if (cursor.moveToFirst()) {
                        val idx = cursor.getColumnIndex(MediaStore.MediaColumns.DISPLAY_NAME)
                        if (idx >= 0) {
                            cursor.getString(idx)?.takeIf { it.isNotBlank() }?.let { displayName = it }
                        }
                    }
                }
        } catch (_: Throwable) {
        }
        return TrackItem(
            id = uri.toString(),
            uri = uri.toString(),
            displayName = displayName,
            extension = Formatters.fileExtension(displayName),
            filePath = if (uri.scheme == "file") uri.path else null,
        )
    }

    private data class CachedMediaStoreMeta(
        val durationMs: Long,
        val bitrateKbps: Int,
        val artist: String,
        val album: String,
    )

    private fun queryMediaStoreMetadata(folderPath: String): Map<String, CachedMediaStoreMeta> {
        val result = HashMap<String, CachedMediaStoreMeta>()
        try {
            val projection = arrayOf(
                MediaStore.Audio.Media.DATA,
                MediaStore.Audio.Media.DURATION,
                MediaStore.Audio.Media.BITRATE,
                MediaStore.Audio.Media.ARTIST,
                MediaStore.Audio.Media.ALBUM,
            )
            val selection = "${MediaStore.Audio.Media.DATA} LIKE ?"
            val args = arrayOf("$folderPath/%")
            context.contentResolver.query(
                MediaStore.Audio.Media.EXTERNAL_CONTENT_URI,
                projection,
                selection,
                args,
                null,
            )?.use { cursor ->
                val dataCol = cursor.getColumnIndex(MediaStore.Audio.Media.DATA)
                val durCol = cursor.getColumnIndex(MediaStore.Audio.Media.DURATION)
                val bitCol = cursor.getColumnIndex(MediaStore.Audio.Media.BITRATE)
                val artistCol = cursor.getColumnIndex(MediaStore.Audio.Media.ARTIST)
                val albumCol = cursor.getColumnIndex(MediaStore.Audio.Media.ALBUM)
                while (cursor.moveToNext()) {
                    if (dataCol < 0) continue
                    val path = cursor.getString(dataCol) ?: continue
                    val dur = if (durCol >= 0) cursor.getLong(durCol) else 0L
                    val bps = if (bitCol >= 0) cursor.getLong(bitCol) else 0L
                    val artist = if (artistCol >= 0) (cursor.getString(artistCol) ?: "").cleanUnknown() else ""
                    val album = if (albumCol >= 0) (cursor.getString(albumCol) ?: "").cleanUnknown() else ""
                    result[path] = CachedMediaStoreMeta(
                        durationMs = dur,
                        bitrateKbps = if (bps > 0L) (bps / 1000L).toInt() else 0,
                        artist = artist,
                        album = album,
                    )
                }
            }
        } catch (_: Throwable) {
        }
        return result
    }

    private fun String.cleanUnknown(): String {
        val t = trim()
        return if (t.equals("<unknown>", ignoreCase = true)) "" else t
    }
}
