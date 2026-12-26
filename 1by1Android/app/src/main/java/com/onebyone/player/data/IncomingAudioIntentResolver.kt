package com.onebyone.player.data

import android.content.ContentUris
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.provider.OpenableColumns
import com.onebyone.player.model.Formatters
import com.onebyone.player.model.TrackItem
import java.io.File
import java.net.URLDecoder

/** An audio item received through "Open with" or "Share". */
data class IncomingAudioItem(
    val uri: Uri,
    /** Real local file, when the URI could be mapped to one that exists. */
    val localFile: File?,
    val displayName: String,
    val sizeBytes: Long,
) {
    fun toTrackItem(): TrackItem {
        val file = localFile
        return if (file != null) {
            TrackItem(
                id = file.absolutePath,
                uri = Uri.fromFile(file).toString(),
                displayName = file.name,
                extension = Formatters.fileExtension(file.name),
                sizeBytes = file.length(),
                filePath = file.absolutePath,
            )
        } else {
            TrackItem(
                id = uri.toString(),
                uri = uri.toString(),
                displayName = displayName,
                extension = Formatters.fileExtension(displayName),
                sizeBytes = sizeBytes,
                filePath = null,
            )
        }
    }
}

/** Result of resolving an incoming "Open with" / "Share" intent. */
data class IncomingAudioResolution(
    val items: List<IncomingAudioItem>,
    /** Parent folder to navigate to, when it is a readable local directory. */
    val parentFolder: File?,
    /** Index (into [items]) of the item that should start playing. */
    val startIndex: Int = 0,
)

/**
 * Extracts and resolves audio URIs delivered by file managers ("Open with", ACTION_VIEW)
 * or the share sheet (ACTION_SEND / ACTION_SEND_MULTIPLE).
 *
 * The pure path-mapping helpers ([mapFileUriPath], [mapExternalStorageDocumentId],
 * [providerPathCandidates], [parentPathOf], [indexOfTrackInFolder]) have no Android
 * dependencies so they can be covered by plain JVM unit tests.
 */
class IncomingAudioIntentResolver(private val context: Context) {

    fun isIncomingAudioIntent(intent: Intent?): Boolean {
        val action = intent?.action ?: return false
        return action == Intent.ACTION_VIEW ||
            action == Intent.ACTION_SEND ||
            action == Intent.ACTION_SEND_MULTIPLE
    }

    /** Extracts the incoming audio URI(s) from VIEW / SEND / SEND_MULTIPLE intents, in order, without duplicates. */
    fun extractUris(intent: Intent?): List<Uri> {
        if (intent == null || !isIncomingAudioIntent(intent)) return emptyList()
        val result = LinkedHashSet<Uri>()
        when (intent.action) {
            Intent.ACTION_VIEW -> {
                intent.data?.let { result.add(it) }
            }
            Intent.ACTION_SEND -> {
                readStreamExtra(intent)?.let { result.add(it) }
            }
            Intent.ACTION_SEND_MULTIPLE -> {
                readStreamListExtra(intent).forEach { result.add(it) }
            }
        }
        val clip = intent.clipData
        if (clip != null) {
            for (i in 0 until clip.itemCount) {
                clip.getItemAt(i)?.uri?.let { result.add(it) }
            }
        }
        // Some senders put the stream only as a generic parcelable / string.
        if (result.isEmpty() && intent.action != Intent.ACTION_VIEW) {
            try {
                @Suppress("DEPRECATION")
                val raw = intent.extras?.get(Intent.EXTRA_STREAM)
                when (raw) {
                    is Uri -> result.add(raw)
                    is String -> runCatching { Uri.parse(raw) }.getOrNull()?.let { result.add(it) }
                    is Iterable<*> -> raw.forEach { if (it is Uri) result.add(it) }
                }
            } catch (_: Throwable) {
            }
        }
        return result.filter { it.scheme?.lowercase() in setOf("content", "file", "android.resource") }
    }

    private fun readStreamExtra(intent: Intent): Uri? = try {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
        } else {
            @Suppress("DEPRECATION")
            intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM)
        }
    } catch (_: Throwable) {
        null
    }

    private fun readStreamListExtra(intent: Intent): List<Uri> = try {
        val list = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
        } else {
            @Suppress("DEPRECATION")
            intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM)
        }
        list?.filterNotNull().orEmpty()
    } catch (_: Throwable) {
        emptyList()
    }

    /** Resolves every incoming URI and decides which parent folder (if any) to open. */
    fun resolve(intent: Intent?, allowMediaStoreLookup: Boolean): IncomingAudioResolution? {
        val uris = extractUris(intent)
        if (uris.isEmpty()) return null
        val items = uris.map { resolveItem(it, allowMediaStoreLookup) }
        val parent = chooseParentFolder(items)
        return IncomingAudioResolution(items = items, parentFolder = parent, startIndex = 0)
    }

    fun resolveItem(uri: Uri, allowMediaStoreLookup: Boolean): IncomingAudioItem {
        val local = resolveLocalFile(uri, allowMediaStoreLookup)
        val (queriedName, queriedSize) = queryDisplayNameAndSize(uri)
        val name = local?.name
            ?: queriedName
            ?: uri.lastPathSegment?.let { percentDecode(it).substringAfterLast('/') }?.takeIf { it.isNotBlank() }
            ?: "Audio"
        val size = local?.length() ?: queriedSize ?: 0L
        return IncomingAudioItem(uri = uri, localFile = local, displayName = name, sizeBytes = size)
    }

    /** Maps a URI to an existing local file when possible. */
    fun resolveLocalFile(uri: Uri, allowMediaStoreLookup: Boolean): File? {
        val scheme = uri.scheme?.lowercase()
        val primaryRoot = primaryStorageRoot()

        if (scheme == "file") {
            val p = mapFileUriPath(uri.path ?: percentDecode(uri.encodedPath ?: ""))
            return existingFile(p)
        }
        if (scheme != "content") return null

        val authority = uri.authority.orEmpty().substringAfter('@')

        // 2. External storage documents provider (incl. tree/document URIs).
        if (authority == EXTERNAL_STORAGE_DOCUMENTS) {
            val docId = documentIdOf(uri)
            if (docId != null) {
                existingFile(mapExternalStorageDocumentId(docId, primaryRoot))?.let { return it }
            }
        }

        // Downloads provider: raw:/storage/... document ids.
        if (authority == DOWNLOADS_DOCUMENTS) {
            val docId = documentIdOf(uri)
            if (docId != null && docId.startsWith("raw:")) {
                existingFile(docId.removePrefix("raw:"))?.let { return it }
            }
        }

        // 3. MediaStore URIs.
        if (authority == MediaStore.AUTHORITY) {
            queryMediaStoreData(uri)?.let { existingFile(it) }?.let { return it }
        }
        if (authority == MEDIA_DOCUMENTS && allowMediaStoreLookup) {
            val docId = documentIdOf(uri)
            val id = docId?.substringAfter(':', "")?.toLongOrNull()
            if (docId != null && docId.startsWith("audio") && id != null) {
                val mediaUri = ContentUris.withAppendedId(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, id)
                queryMediaStoreData(mediaUri)?.let { existingFile(it) }?.let { return it }
            }
        }

        // 4. FileProvider-style paths used by common file managers.
        val path = uri.path
        if (!path.isNullOrEmpty()) {
            for (candidate in providerPathCandidates(path, primaryRoot)) {
                existingFile(candidate)?.let { return it }
            }
            // Path may still be percent-encoded for some providers.
            val decoded = percentDecode(uri.encodedPath ?: path)
            if (decoded != path) {
                for (candidate in providerPathCandidates(decoded, primaryRoot)) {
                    existingFile(candidate)?.let { return it }
                }
            }
        }

        // Media columns exposed by other providers (some file managers / download providers).
        if (allowMediaStoreLookup) {
            queryMediaStoreData(uri)?.let { existingFile(it) }?.let { return it }
        }

        // 5. Opaque URI: match by display name + size in MediaStore.
        if (allowMediaStoreLookup) {
            val (name, size) = queryDisplayNameAndSize(uri)
            if (!name.isNullOrBlank()) {
                findInMediaStoreByNameAndSize(name, size)?.let { existingFile(it) }?.let { return it }
            }
        }
        return null
    }

    private fun chooseParentFolder(items: List<IncomingAudioItem>): File? {
        val first = items.firstOrNull() ?: return null
        val parents = items.map { it.localFile?.parentFile }
        val firstParent = parents.firstOrNull() ?: return null
        // Multiple shared files: only open the folder if all of them live in the same folder.
        if (parents.any { it == null || it.absolutePath != firstParent.absolutePath }) return null
        if (!firstParent.exists() || !firstParent.isDirectory) return null
        // Readable check: listing must succeed (otherwise storage permission is missing).
        if (firstParent.listFiles() == null) return null
        if (first.localFile?.canRead() == false) return null
        return firstParent
    }

    private fun documentIdOf(uri: Uri): String? = try {
        when {
            DocumentsContract.isDocumentUri(context, uri) -> DocumentsContract.getDocumentId(uri)
            else -> {
                // tree/<id>/document/<id> or document/<id>
                val segments = uri.pathSegments
                val idx = segments.lastIndexOf("document")
                if (idx >= 0 && idx + 1 < segments.size) segments[idx + 1] else null
            }
        }
    } catch (_: Throwable) {
        null
    }

    private fun queryMediaStoreData(uri: Uri): String? {
        try {
            context.contentResolver.query(uri, null, null, null, null)?.use { c ->
                if (!c.moveToFirst()) return null
                val dataIdx = c.getColumnIndex(MediaStore.MediaColumns.DATA)
                if (dataIdx >= 0) {
                    c.getString(dataIdx)?.takeIf { it.isNotBlank() }?.let { return it }
                }
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    val relIdx = c.getColumnIndex(MediaStore.MediaColumns.RELATIVE_PATH)
                    val nameIdx = c.getColumnIndex(MediaStore.MediaColumns.DISPLAY_NAME)
                    val volIdx = c.getColumnIndex(MediaStore.MediaColumns.VOLUME_NAME)
                    if (relIdx >= 0 && nameIdx >= 0) {
                        val rel = c.getString(relIdx)
                        val name = c.getString(nameIdx)
                        val vol = if (volIdx >= 0) c.getString(volIdx) else null
                        if (!rel.isNullOrBlank() && !name.isNullOrBlank()) {
                            return volumeRoot(vol) + "/" + rel.trim('/') + "/" + name
                        }
                    }
                }
            }
        } catch (_: Throwable) {
        }
        return null
    }

    private fun findInMediaStoreByNameAndSize(name: String, size: Long?): String? {
        val matches = mutableListOf<String>()
        try {
            val projection = arrayOf(MediaStore.Audio.Media.DATA)
            val selection: String
            val args: Array<String>
            if (size != null && size > 0L) {
                selection = MediaStore.Audio.Media.DISPLAY_NAME + "=? AND " + MediaStore.Audio.Media.SIZE + "=?"
                args = arrayOf(name, size.toString())
            } else {
                selection = MediaStore.Audio.Media.DISPLAY_NAME + "=?"
                args = arrayOf(name)
            }
            context.contentResolver.query(
                MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, projection, selection, args, null,
            )?.use { c ->
                val idx = c.getColumnIndex(MediaStore.Audio.Media.DATA)
                while (idx >= 0 && c.moveToNext()) {
                    c.getString(idx)?.takeIf { it.isNotBlank() }?.let { matches.add(it) }
                }
            }
        } catch (_: Throwable) {
        }
        val existing = matches.filter { File(it).isFile }
        // Only trust an unambiguous match.
        return if (existing.size == 1) existing[0] else null
    }

    private fun queryDisplayNameAndSize(uri: Uri): Pair<String?, Long?> {
        if (uri.scheme?.lowercase() == "file") {
            val p = uri.path
            if (p != null) return File(p).name to File(p).length()
        }
        var name: String? = null
        var size: Long? = null
        try {
            context.contentResolver.query(
                uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null,
            )?.use { c ->
                if (c.moveToFirst()) {
                    val n = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    if (n >= 0) name = c.getString(n)?.takeIf { it.isNotBlank() }
                    val s = c.getColumnIndex(OpenableColumns.SIZE)
                    if (s >= 0 && !c.isNull(s)) size = c.getLong(s).takeIf { it > 0L }
                }
            }
        } catch (_: Throwable) {
        }
        return name to size
    }

    private fun volumeRoot(volumeName: String?): String {
        val v = volumeName?.lowercase()
        return if (v == null || v == "external_primary" || v == "external") {
            primaryStorageRoot()
        } else {
            "/storage/$v"
        }
    }

    private fun primaryStorageRoot(): String = try {
        Environment.getExternalStorageDirectory().absolutePath.trimEnd('/').replace('\\', '/')
    } catch (_: Throwable) {
        "/storage/emulated/0"
    }

    private fun existingFile(path: String?): File? {
        if (path.isNullOrBlank()) return null
        return try {
            val f = File(path)
            if (f.isFile && f.exists()) f else null
        } catch (_: Throwable) {
            null
        }
    }

    companion object {
        const val EXTERNAL_STORAGE_DOCUMENTS = "com.android.externalstorage.documents"
        const val DOWNLOADS_DOCUMENTS = "com.android.providers.downloads.documents"
        const val MEDIA_DOCUMENTS = "com.android.providers.media.documents"

        fun percentDecode(value: String): String = try {
            // URLDecoder treats '+' as space; protect literal plus signs in file names.
            URLDecoder.decode(value.replace("+", "%2B"), "UTF-8")
        } catch (_: Throwable) {
            value
        }

        private fun normalize(path: String): String {
            var p = path.replace('\\', '/')
            while (p.contains("//")) p = p.replace("//", "/")
            if (p.length > 1) p = p.trimEnd('/')
            return p
        }

        /** file:// URI path -> local path. Accepts already-decoded or percent-encoded paths. */
        fun mapFileUriPath(path: String?): String? {
            if (path.isNullOrBlank()) return null
            var p = path
            if (p.contains('%')) p = percentDecode(p)
            if (p.startsWith("file://")) p = p.removePrefix("file://")
            if (!p.startsWith("/")) p = "/$p"
            return normalize(p)
        }

        /**
         * ExternalStorageProvider document id -> local path.
         * "primary:Music/a.mp3" -> "<primaryRoot>/Music/a.mp3"; "1A2B-3C4D:x/b.flac" -> "/storage/1A2B-3C4D/x/b.flac".
         */
        fun mapExternalStorageDocumentId(documentId: String?, primaryRoot: String = "/storage/emulated/0"): String? {
            if (documentId.isNullOrBlank()) return null
            val id = if (documentId.contains('%')) percentDecode(documentId) else documentId
            if (id.startsWith("raw:")) return normalize(id.removePrefix("raw:"))
            val colon = id.indexOf(':')
            val volume = if (colon >= 0) id.substring(0, colon) else id
            val rel = if (colon >= 0) id.substring(colon + 1) else ""
            val root = when {
                volume.equals("primary", ignoreCase = true) -> primaryRoot.trimEnd('/')
                volume.equals("home", ignoreCase = true) -> primaryRoot.trimEnd('/') + "/Documents"
                volume.startsWith("/") -> volume.trimEnd('/')
                else -> "/storage/$volume"
            }
            return normalize(if (rel.isBlank()) root else root + "/" + rel.trimStart('/'))
        }

        /**
         * Candidate local paths for a FileProvider / provider URI path, most specific first.
         * Handles "/storage/...", "/sdcard/...", "/mnt/sdcard/...", "/root/...", "/external_files/...",
         * "/external/...", "/external_path/...", "/storage_root/...", "/external_root/..." etc.
         */
        fun providerPathCandidates(uriPath: String?, primaryRoot: String = "/storage/emulated/0"): List<String> {
            if (uriPath.isNullOrBlank()) return emptyList()
            val path = normalize(if (uriPath.startsWith("/")) uriPath else "/$uriPath")
            val root = primaryRoot.trimEnd('/')
            val out = LinkedHashSet<String>()

            fun addStorageAliases(p: String) {
                val n = normalize(p)
                when {
                    n.startsWith("/storage/") -> {
                        out.add(n)
                        if (n.startsWith("/sdcard/")) out.add(root + n.removePrefix("/sdcard"))
                    }
                    n == "/sdcard" || n.startsWith("/sdcard/") -> {
                        out.add(root + n.removePrefix("/sdcard"))
                        out.add(n)
                    }
                    n == "/mnt/sdcard" || n.startsWith("/mnt/sdcard/") -> {
                        out.add(root + n.removePrefix("/mnt/sdcard"))
                        out.add(n)
                    }
                    else -> out.add(n)
                }
            }

            // Embedded absolute storage path anywhere in the provider path (e.g. /root/storage/emulated/0/..).
            val embedded = listOf("/storage/", "/sdcard/", "/mnt/sdcard/")
                .map { path.indexOf(it) }
                .filter { it >= 0 }
                .minOrNull()
            if (embedded != null) {
                addStorageAliases(path.substring(embedded))
            }

            val segments = path.split('/').filter { it.isNotEmpty() }
            if (segments.isNotEmpty()) {
                val head = segments[0].lowercase()
                val rest = segments.drop(1).joinToString("/")
                when (head) {
                    "root" -> if (rest.isNotEmpty()) addStorageAliases("/$rest")
                    "external_files", "external", "external_path", "external_storage",
                    "external-path", "files", "external_files_path", "sdcard_root" ->
                        out.add(normalize(if (rest.isEmpty()) root else "$root/$rest"))
                    "storage_root", "external_root" -> {
                        // Solid Explorer: /storage_root/<volume>/... ; primary volume is often "emulated/0" or "sdcard0".
                        if (rest.isNotEmpty()) {
                            val mapped = when {
                                rest.startsWith("emulated/") -> "/storage/$rest"
                                rest.startsWith("storage/") -> "/$rest"
                                else -> "/storage/$rest"
                            }
                            addStorageAliases(mapped)
                            out.add(normalize("$root/" + rest.substringAfter('/', "")))
                        }
                    }
                }
            }
            // Last resort: the raw path itself (e.g. a provider exposing absolute paths directly).
            out.add(path)
            return out.filter { it.isNotBlank() && it != "/" }
        }

        /** Parent directory of a file path using '/' separators (platform independent). */
        fun parentPathOf(filePath: String?): String? {
            if (filePath.isNullOrBlank()) return null
            val p = normalize(filePath)
            val idx = p.lastIndexOf('/')
            return when {
                idx < 0 -> null
                idx == 0 -> "/"
                else -> p.substring(0, idx)
            }
        }

        /**
         * Finds the index of the incoming file inside a folder's track list: by absolute path first,
         * then by file name (case-insensitive). Returns -1 when not present.
         */
        fun indexOfTrackInFolder(
            trackFilePaths: List<String?>,
            trackNames: List<String>,
            filePath: String?,
            displayName: String?,
        ): Int {
            if (filePath != null) {
                val target = normalize(filePath)
                val byPath = trackFilePaths.indexOfFirst { it != null && normalize(it) == target }
                if (byPath >= 0) return byPath
            }
            val name = displayName ?: filePath?.let { normalize(it).substringAfterLast('/') }
            if (!name.isNullOrBlank()) {
                val byName = trackNames.indexOfFirst { it.equals(name, ignoreCase = true) }
                if (byName >= 0) return byName
            }
            return -1
        }

        /**
         * Pure extraction model used by unit tests and mirrored by [extractUris]:
         * returns the ordered, de-duplicated URI strings for an incoming intent.
         */
        fun selectIncomingUriStrings(
            action: String?,
            dataUri: String?,
            extraStream: List<String>,
            clipDataUris: List<String>,
        ): List<String> {
            val out = LinkedHashSet<String>()
            when (action) {
                "android.intent.action.VIEW" -> dataUri?.let { out.add(it) }
                "android.intent.action.SEND", "android.intent.action.SEND_MULTIPLE" -> out.addAll(extraStream)
                else -> return emptyList()
            }
            out.addAll(clipDataUris)
            return out.filter { it.isNotBlank() }
        }
    }
}
