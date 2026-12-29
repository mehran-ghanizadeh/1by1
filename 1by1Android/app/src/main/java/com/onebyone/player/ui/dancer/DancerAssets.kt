package com.onebyone.player.ui.dancer

import android.content.Context
import android.graphics.BitmapFactory
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import java.util.Locale

data class DancerOption(
    val id: String,
    val displayName: String,
)

/**
 * Catalog of player animations and pure frame-clock math.
 *
 * v1.0.26: Settings -> Display -> Animation offers exactly two choices, "Cassette" and "Dancer".
 * "Dancer" covers all 9 normalized 30-frame dancers: the character shown is picked
 * deterministically from the current track's content hash (the same hash that drives the cassette
 * shell model / colours), so it changes from song to song and is stable for a given file.
 * Saved values of the former individual dancer options (e.g. "tyris_flare") migrate to "dancer".
 */
object DancerCatalog {
    const val CASSETTE_ID = "cassette"
    const val DANCER_ID = "dancer"
    const val FRAME_COUNT = 30
    const val BASE_FPS = 15.0
    const val FRAME_WIDTH = 576
    const val FRAME_HEIGHT = 532

    /** The two Settings choices. */
    val OPTIONS: List<DancerOption> = listOf(
        DancerOption(CASSETTE_ID, "Cassette"),
        DancerOption(DANCER_ID, "Dancer"),
    )

    /** The 9 dancer characters behind the single "Dancer" option (asset folder ids). */
    val DANCERS: List<DancerOption> = listOf(
        DancerOption("tyris_flare", "Tyris Flare"),
        DancerOption("anna_williams", "Anna Williams"),
        DancerOption("nina_williams", "Nina Williams"),
        DancerOption("julia_chang", "Julia Chang"),
        DancerOption("lara_croft", "Lara Croft"),
        DancerOption("christie_monteiro", "Christie Monteiro"),
        DancerOption("catalina", "Catalina"),
        DancerOption("katarina_alves", "Katarina Alves"),
        DancerOption("nina_bikini", "Nina Bikini"),
    )

    private val dancerIds: Set<String> = DANCERS.map { it.id }.toSet()
    private val byId: Map<String, DancerOption> = (OPTIONS + DANCERS).associateBy { it.id }

    /** True for one of the 9 concrete dancer asset ids. */
    fun isDancerAsset(id: String?): Boolean = id != null && dancerIds.contains(id)

    /**
     * Normalizes a saved / selected Animation value to "cassette" or "dancer".
     * Legacy individual dancer ids ("tyris_flare" ... "nina_bikini") migrate to "dancer".
     */
    fun sanitize(id: String?): String = when {
        id == DANCER_ID -> DANCER_ID
        isDancerAsset(id) -> DANCER_ID
        else -> CASSETTE_ID
    }

    fun isDancer(id: String?): Boolean = sanitize(id) == DANCER_ID

    fun optionFor(id: String?): DancerOption =
        if (isDancer(id)) OPTIONS[1] else OPTIONS[0]

    /** Display name of a concrete dancer asset id (falls back to "Dancer"). */
    fun dancerName(assetId: String?): String =
        DANCERS.firstOrNull { it.id == assetId }?.displayName ?: "Dancer"

    /**
     * Salt mixed into the track hash before picking the dancer, so the dancer choice is
     * independent of the cassette shell model (bits 40..42), hub colour (bits 48..50) and the
     * shell / label / tape colour bits (0..27) of the same content hash.
     */
    const val DANCER_SALT: ULong = 0xD1B54A32D192ED03UL

    /**
     * Deterministic dancer asset id for a track content hash. Null hash (no track yet) -> first dancer.
     */
    fun dancerForHash(hash: ULong?): String {
        if (hash == null) return DANCERS.first().id
        val mixed = com.onebyone.player.ui.cassette.TrackColorHash.splitMix64(hash xor DANCER_SALT)
        return DANCERS[((mixed shr 17) % DANCERS.size.toULong()).toInt()].id
    }

    /** Asset folder id to load for [dancerId]: a concrete dancer id, or the hash pick for "dancer". */
    fun resolveAssetId(dancerId: String?, hash: ULong?): String =
        if (isDancerAsset(dancerId)) dancerId!! else dancerForHash(hash)

    private fun assetId(dancerId: String): String =
        if (isDancerAsset(dancerId)) dancerId else DANCERS.first().id

    fun frameAssetPath(dancerId: String, frameIndex: Int): String {
        val safeId = assetId(dancerId)
        val idx = frameIndex.coerceIn(0, FRAME_COUNT - 1)
        return String.format(Locale.US, "dancers/%s/frame_%02d.png", safeId, idx)
    }

    fun previewAssetPath(dancerId: String): String {
        val safeId = assetId(dancerId)
        return "dancers/$safeId/preview.png"
    }

    /**
     * Advances the continuous dancer frame phase in [0, FRAME_COUNT) scaled by [playbackSpeed].
     * - Stopped: resets phase to 0.0 (frame 0).
     * - Paused: holds current phase unchanged.
     * - Playing: advances by dtSeconds * BASE_FPS * speed, wrapping modulo FRAME_COUNT.
     */
    fun advanceFramePhase(
        currentPhase: Double,
        dtSeconds: Double,
        playbackSpeed: Float,
        isPlaying: Boolean,
        isStopped: Boolean,
    ): Double {
        if (isStopped) return 0.0
        if (!isPlaying) return normalizePhase(currentPhase)
        val safeDt = dtSeconds.coerceIn(0.0, 0.25)
        val safeSpeed = playbackSpeed.coerceIn(0.5f, 2.0f).toDouble()
        return normalizePhase(currentPhase + safeDt * BASE_FPS * safeSpeed)
    }

    fun frameIndexForPhase(phase: Double): Int {
        val normalized = normalizePhase(phase)
        return normalized.toInt().coerceIn(0, FRAME_COUNT - 1)
    }

    private fun normalizePhase(phase: Double): Double {
        val rem = phase % FRAME_COUNT
        return if (rem < 0.0) rem + FRAME_COUNT else rem
    }
}

/**
 * Lazy bitmap cache that keeps ONLY the currently active dancer's 30 frames in memory.
 * Switching to another dancer (track change, or back to Cassette) drops the previous dancer's frame references
 * so memory stays bounded. Small 96x89 Settings previews are cached separately (~34 KB each).
 */
object DancerBitmapCache {
    private val frameLock = Any()
    private var activeDancerId: String? = null
    private var activeFrames: List<ImageBitmap> = emptyList()

    private val previewLock = Any()
    private val previews = LinkedHashMap<String, ImageBitmap>()

    fun loadFrames(context: Context, dancerId: String): List<ImageBitmap> {
        val safeId = dancerId
        if (!DancerCatalog.isDancerAsset(safeId)) {
            clearActiveFrames()
            return emptyList()
        }
        synchronized(frameLock) {
            if (activeDancerId == safeId && activeFrames.size == DancerCatalog.FRAME_COUNT) {
                return activeFrames
            }
        }
        val assets = context.applicationContext.assets
        val decoded = ArrayList<ImageBitmap>(DancerCatalog.FRAME_COUNT)
        for (i in 0 until DancerCatalog.FRAME_COUNT) {
            val path = DancerCatalog.frameAssetPath(safeId, i)
            val bmp = try {
                assets.open(path).use { stream -> BitmapFactory.decodeStream(stream) }
            } catch (_: Throwable) {
                null
            }
            if (bmp != null) {
                decoded.add(bmp.asImageBitmap())
            }
        }
        synchronized(frameLock) {
            if (decoded.size == DancerCatalog.FRAME_COUNT) {
                activeDancerId = safeId
                activeFrames = decoded
            }
            // Incomplete decode: return empty so callers keep showing the previous dancer.
            return if (activeDancerId == safeId) activeFrames else emptyList()
        }
    }

    fun clearActiveFrames() {
        synchronized(frameLock) {
            activeDancerId = null
            activeFrames = emptyList()
        }
    }

    fun loadPreview(context: Context, dancerId: String): ImageBitmap? {
        val safeId = dancerId
        if (!DancerCatalog.isDancerAsset(safeId)) return null
        synchronized(previewLock) {
            previews[safeId]?.let { return it }
        }
        val bmp = try {
            context.applicationContext.assets.open(DancerCatalog.previewAssetPath(safeId)).use { stream ->
                BitmapFactory.decodeStream(stream)?.asImageBitmap()
            }
        } catch (_: Throwable) {
            null
        }
        if (bmp != null) {
            synchronized(previewLock) {
                previews[safeId] = bmp
            }
        }
        return bmp
    }
}
