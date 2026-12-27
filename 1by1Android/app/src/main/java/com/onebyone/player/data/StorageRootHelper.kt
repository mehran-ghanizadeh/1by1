package com.onebyone.player.data

import com.onebyone.player.model.BreadcrumbSegment

data class StorageVolumeEntry(
    val name: String,
    val path: String,
    val isPrimary: Boolean = false,
)

/**
 * Pure helper for root storage enumeration, deduplication, parent navigation,
 * and breadcrumb construction across internal storage, SD cards, and USB OTG drives.
 */
object StorageRootHelper {
    const val ROOT_ID = "storage://root"
    const val ROOT_LABEL = "Storage"

    fun isRootPath(path: String?): Boolean {
        val trimmed = path?.trim().orEmpty()
        return trimmed.isEmpty() || trimmed == ROOT_ID || trimmed == "/"
    }

    fun normalizePath(path: String): String {
        val trimmed = path.trim()
        if (trimmed == "/") return "/"
        return trimmed.trimEnd('/', '\\')
    }

    /**
     * Deduplicates storage volumes by normalized path (keeping primary flag / first non-blank name)
     * and sorts with primary/Internal Storage first, followed by other volumes alphabetically.
     */
    fun deduplicateAndSortVolumes(candidates: List<StorageVolumeEntry>): List<StorageVolumeEntry> {
        val byPath = linkedMapOf<String, StorageVolumeEntry>()
        for (entry in candidates) {
            val norm = normalizePath(entry.path)
            if (norm.isEmpty()) continue
            val existing = byPath[norm]
            if (existing == null) {
                byPath[norm] = entry.copy(
                    path = norm,
                    name = entry.name.ifBlank { norm.substringAfterLast('/').ifBlank { "Storage" } },
                )
            } else if (!existing.isPrimary && entry.isPrimary) {
                byPath[norm] = entry.copy(path = norm)
            }
        }
        return byPath.values.sortedWith(
            compareByDescending<StorageVolumeEntry> { it.isPrimary }
                .thenBy { it.name.lowercase() }
                .thenBy { it.path.lowercase() }
        )
    }

    fun findContainingVolume(path: String, volumes: List<StorageVolumeEntry>): StorageVolumeEntry? {
        val norm = normalizePath(path)
        return volumes
            .filter { vol ->
                val vPath = normalizePath(vol.path)
                norm == vPath || norm.startsWith("$vPath/")
            }
            .maxByOrNull { normalizePath(it.path).length }
    }

    /**
     * Computes parent path for [path].
     * - Root has no parent (null).
     * - Any storage volume root has [ROOT_ID] as its parent so tapping Up returns to all storages.
     * - Subfolders return their parent directory path.
     */
    fun parentPathFor(path: String, volumes: List<StorageVolumeEntry>): String? {
        if (isRootPath(path)) return null
        val norm = normalizePath(path)
        val matchedVol = findContainingVolume(norm, volumes)
        if (matchedVol != null && normalizePath(matchedVol.path) == norm) {
            return ROOT_ID
        }
        val lastSlash = norm.lastIndexOf('/')
        if (lastSlash <= 0) return ROOT_ID
        val parent = norm.substring(0, lastSlash)
        return if (parent.isEmpty() || parent == "/storage" || parent == "/storage/emulated") {
            ROOT_ID
        } else {
            parent
        }
    }

    /**
     * Builds breadcrumbs starting with [ROOT_LABEL] ("Storage"), followed by the matched volume name
     * and any relative subfolder segments.
     */
    fun buildBreadcrumbsForPath(
        path: String,
        volumes: List<StorageVolumeEntry>,
    ): List<BreadcrumbSegment> {
        val rootSeg = BreadcrumbSegment(ROOT_LABEL, ROOT_ID, isSaf = false)
        if (isRootPath(path)) return listOf(rootSeg)

        val norm = normalizePath(path)
        val matchedVol = findContainingVolume(norm, volumes)
        if (matchedVol != null) {
            val vPath = normalizePath(matchedVol.path)
            val result = mutableListOf(
                rootSeg,
                BreadcrumbSegment(matchedVol.name, vPath, isSaf = false),
            )
            if (norm.length > vPath.length) {
                val remainder = norm.removePrefix("$vPath/")
                var acc = vPath
                for (part in remainder.split('/').filter { it.isNotEmpty() }) {
                    acc = "$acc/$part"
                    result.add(BreadcrumbSegment(part, acc, isSaf = false))
                }
            }
            return result
        }

        val result = mutableListOf(rootSeg)
        var acc = ""
        for (part in norm.split('/').filter { it.isNotEmpty() }) {
            acc = "$acc/$part"
            result.add(BreadcrumbSegment(part, acc, isSaf = false))
        }
        return result
    }
}
