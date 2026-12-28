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
 * Catalog of player animations (Cassette + 9 normalized 30-frame dancers) and pure frame-clock math.
 */
object DancerCatalog {
    const val CASSETTE_ID = "cassette"
    const val FRAME_COUNT = 30
    const val BASE_FPS = 15.0
    const val FRAME_WIDTH = 576
    const val FRAME_HEIGHT = 532

    val OPTIONS: List<DancerOption> = listOf(
        DancerOption(CASSETTE_ID, "Cassette"),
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

    val DANCERS: List<DancerOption> = OPTIONS.filter { it.id != CASSETTE_ID }

    private val byId: Map<String, DancerOption> = OPTIONS.associateBy { it.id }

    fun sanitize(id: String?): String =
        if (id != null && byId.containsKey(id)) id else CASSETTE_ID

    fun isDancer(id: String?): Boolean = sanitize(id) != CASSETTE_ID

    fun optionFor(id: String?): DancerOption =
        byId[sanitize(id)] ?: OPTIONS.first()

    fun frameAssetPath(dancerId: String, frameIndex: Int): String {
        val safeId = sanitize(dancerId)
        val idx = frameIndex.coerceIn(0, FRAME_COUNT - 1)
        return String.format(Locale.US, "dancers/%s/frame_%02d.png", safeId, idx)
    }

    fun previewAssetPath(dancerId: String): String {
        val safeId = sanitize(dancerId)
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
 * Switching to another dancer (or back to Cassette) drops the previous dancer's frame references
 * so memory stays bounded. Small 96x89 Settings previews are cached separately (~34 KB each).
 */
object DancerBitmapCache {
    private val frameLock = Any()
    private var activeDancerId: String? = null
    private var activeFrames: List<ImageBitmap> = emptyList()

    private val previewLock = Any()
    private val previews = LinkedHashMap<String, ImageBitmap>()

    fun loadFrames(context: Context, dancerId: String): List<ImageBitmap> {
        val safeId = DancerCatalog.sanitize(dancerId)
        if (safeId == DancerCatalog.CASSETTE_ID) {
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
            return activeFrames.takeIf { activeDancerId == safeId } ?: decoded
        }
    }

    fun clearActiveFrames() {
        synchronized(frameLock) {
            activeDancerId = null
            activeFrames = emptyList()
        }
    }

    fun loadPreview(context: Context, dancerId: String): ImageBitmap? {
        val safeId = DancerCatalog.sanitize(dancerId)
        if (safeId == DancerCatalog.CASSETTE_ID) return null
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
