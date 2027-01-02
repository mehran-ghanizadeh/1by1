package com.onebyone.player.data

import android.content.Context
import android.media.MediaMetadataRetriever
import android.media.MediaScannerConnection
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.storage.StorageManager
import android.provider.DocumentsContract
import android.provider.MediaStore
import androidx.documentfile.provider.DocumentFile
import com.onebyone.player.audio.midi.MidiFileParser
import com.onebyone.player.model.BreadcrumbSegment
import com.onebyone.player.model.SafeAudio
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

    fun defaultStartDirectory(): String = StorageRootHelper.ROOT_ID

    fun enumerateStorageVolumes(): List<StorageVolumeEntry> {
        val candidates = mutableListOf<StorageVolumeEntry>()

        // 1. Primary API on Android 11+ (API 30+): StorageManager.storageVolumes with real directory paths
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            try {
                val sm = context.getSystemService(Context.STORAGE_SERVICE) as? StorageManager
                sm?.storageVolumes?.forEach { vol ->
                    val state = vol.state
                    if (state == Environment.MEDIA_MOUNTED || state == Environment.MEDIA_MOUNTED_READ_ONLY) {
                        val dir = vol.directory
                        if (dir != null && dir.exists() && dir.isDirectory) {
                            val label = if (vol.isPrimary) {
                                "Internal Storage"
                            } else {
                                vol.getDescription(context)?.takeIf { it.isNotBlank() } ?: dir.name
                            }
                            val canonical = try { dir.canonicalPath } catch (_: Throwable) { dir.absolutePath }
                            candidates.add(StorageVolumeEntry(name = label, path = canonical, isPrimary = vol.isPrimary))
                        }
                    }
                }
            } catch (_: Throwable) {
            }
        }

        // 2. Always include Environment.getExternalStorageDirectory() as Internal Storage
        try {
            val ext = Environment.getExternalStorageDirectory()
            if (ext != null && ext.exists() && ext.isDirectory) {
                val canonical = try { ext.canonicalPath } catch (_: Throwable) { ext.absolutePath }
                candidates.add(StorageVolumeEntry(name = "Internal Storage", path = canonical, isPrimary = true))
            }
        } catch (_: Throwable) {
        }

        // 3. Fallback scan of /storage/* for removable SD cards & USB OTG drives (especially API 26-29)
        try {
            val storageDir = File("/storage")
            val ignored = setOf("self", "emulated", "enc_emulated", "knox-emulated")
            storageDir.listFiles()?.forEach { child ->
                if (child.isDirectory && child.name !in ignored && child.canRead()) {
                    val canonical = try { child.canonicalPath } catch (_: Throwable) { child.absolutePath }
                    candidates.add(StorageVolumeEntry(name = child.name, path = canonical, isPrimary = false))
                }
            }
        } catch (_: Throwable) {
        }

        return StorageRootHelper.deduplicateAndSortVolumes(candidates)
    }

    suspend fun scanStorageRoot(): FolderScanResult = withContext(Dispatchers.IO) {
        val volumes = enumerateStorageVolumes()
        val folders = volumes.map { vol ->
            FolderItem(
                id = vol.path,
                name = vol.name,
                pathOrUri = vol.path,
                isSaf = false,
                isStorageVolume = true,
            )
        }
        FolderScanResult(
            currentPathOrUri = StorageRootHelper.ROOT_ID,
            isSaf = false,
            breadcrumbs = StorageRootHelper.buildBreadcrumbsForPath(StorageRootHelper.ROOT_ID, volumes),
            parentPathOrUri = null,
            folders = folders,
            tracks = emptyList(),
        )
    }

    suspend fun scanFileSystemFolder(path: String): FolderScanResult = withContext(Dispatchers.IO) {
        if (StorageRootHelper.isRootPath(path)) {
            return@withContext scanStorageRoot()
        }

        val dir = File(path)
        if (!dir.exists() || !dir.isDirectory) {
            return@withContext scanStorageRoot()
        }

        val effectiveDir = try { dir.canonicalFile } catch (_: Throwable) { dir }
        val volumes = enumerateStorageVolumes()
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
                    isStorageVolume = false,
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
                    durationMs = SafeAudio.duration(cached?.durationMs),
                    bitrateKbps = cached?.bitrateKbps ?: 0,
                    sizeBytes = file.length(),
                    filePath = file.absolutePath,
                    artist = cached?.artist.orEmpty(),
                    album = cached?.album.orEmpty(),
                )
            }

        FolderScanResult(
            currentPathOrUri = effectiveDir.absolutePath,
            isSaf = false,
            breadcrumbs = StorageRootHelper.buildBreadcrumbsForPath(effectiveDir.absolutePath, volumes),
            parentPathOrUri = StorageRootHelper.parentPathFor(effectiveDir.absolutePath, volumes),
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
                    SafeAudio.readMidiFile(File(track.filePath))
                } else {
                    context.contentResolver.openInputStream(Uri.parse(track.uri))?.use { SafeAudio.readBounded(it, SafeAudio.MAX_MIDI_BYTES) }
                }
                if (bytes != null) {
                    val durMs = MidiFileParser.probeDurationMs(bytes)
                    track.copy(durationMs = SafeAudio.firstDuration(durMs, track.durationMs))
                } else {
                    track
                }
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (_: Throwable) {
                track.copy(durationMs = SafeAudio.duration(track.durationMs))
            }
        }

        var retriever: MediaMetadataRetriever? = null
        try {
            retriever = MediaMetadataRetriever()
            if (track.filePath != null) {
                retriever.setDataSource(track.filePath)
            } else {
                retriever.setDataSource(context, Uri.parse(track.uri))
            }
            var durMs = SafeAudio.firstDuration(
                SafeAudio.parseDuration(AudioMetadataFallback.field(retriever, MediaMetadataRetriever.METADATA_KEY_DURATION)),
                track.durationMs,
            )
            val bps = AudioMetadataFallback.field(retriever, MediaMetadataRetriever.METADATA_KEY_BITRATE)
                ?.toLongOrNull() ?: 0L
            val bitrateKbps = SafeAudio.bitrateKbps(bps, track.bitrateKbps)
            val artist = AudioMetadataFallback.field(retriever, MediaMetadataRetriever.METADATA_KEY_ARTIST)
                ?.trim()?.takeIf { it.isNotEmpty() } ?: track.artist
            val album = AudioMetadataFallback.field(retriever, MediaMetadataRetriever.METADATA_KEY_ALBUM)
                ?.trim()?.takeIf { it.isNotEmpty() } ?: track.album
            if (durMs <= 0L) durMs = AudioMetadataFallback.duration(context, track)
            track.copy(
                durationMs = durMs,
                bitrateKbps = bitrateKbps,
                artist = artist,
                album = album,
            )
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (_: Throwable) {
            val known = SafeAudio.duration(track.durationMs)
            track.copy(
                durationMs = if (known > 0L) known else AudioMetadataFallback.duration(context, track),
                bitrateKbps = track.bitrateKbps.coerceAtLeast(0),
            )
        } finally {
            try {
                retriever?.release()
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
                    val dur = if (durCol >= 0) SafeAudio.duration(cursor.getLong(durCol)) else 0L
                    val bps = if (bitCol >= 0) cursor.getLong(bitCol) else 0L
                    val artist = if (artistCol >= 0) (cursor.getString(artistCol) ?: "").cleanUnknown() else ""
                    val album = if (albumCol >= 0) (cursor.getString(albumCol) ?: "").cleanUnknown() else ""
                    result[path] = CachedMediaStoreMeta(
                        durationMs = dur,
                        bitrateKbps = SafeAudio.bitrateKbps(bps),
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

