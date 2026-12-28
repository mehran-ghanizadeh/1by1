package com.onebyone.player.audio

import androidx.media3.common.C
import androidx.media3.common.ForwardingPlayer
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.common.Timeline
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.ShuffleOrder
import kotlin.random.Random

/** Media3 [ShuffleOrder] backed by an explicit permutation of playlist indices. */
class BagShuffleOrder(private val order: IntArray) : ShuffleOrder {
    private fun pos(index: Int) = order.indexOf(index)

    override fun getLength(): Int = order.size
    override fun getFirstIndex(): Int = if (order.isEmpty()) C.INDEX_UNSET else order[0]
    override fun getLastIndex(): Int = if (order.isEmpty()) C.INDEX_UNSET else order[order.size - 1]

    override fun getNextIndex(index: Int): Int {
        val p = pos(index)
        return if (p < 0 || p >= order.size - 1) C.INDEX_UNSET else order[p + 1]
    }

    override fun getPreviousIndex(index: Int): Int {
        val p = pos(index)
        return if (p <= 0) C.INDEX_UNSET else order[p - 1]
    }

    override fun cloneAndInsert(insertionIndex: Int, insertionCount: Int): ShuffleOrder {
        val shifted = order.map { if (it >= insertionIndex) it + insertionCount else it }
        val inserted = (insertionIndex until insertionIndex + insertionCount).toList()
        return BagShuffleOrder((shifted + inserted).toIntArray())
    }

    override fun cloneAndRemove(indexFrom: Int, indexToExclusive: Int): ShuffleOrder {
        val removed = indexToExclusive - indexFrom
        val kept = order.filter { it < indexFrom || it >= indexToExclusive }
            .map { if (it >= indexToExclusive) it - removed else it }
        return BagShuffleOrder(kept.toIntArray())
    }

    override fun cloneAndClear(): ShuffleOrder = BagShuffleOrder(IntArray(0))

    fun snapshot(): IntArray = order.copyOf()
}

/**
 * Wraps the service [ExoPlayer] so shuffled playback uses a Fisher-Yates shuffle bag:
 * every track plays once per cycle, cycles never repeat back-to-back at the boundary, and
 * Previous walks back through the tracks actually played.
 */
class ShuffleBagPlayer(
    private val exo: ExoPlayer,
    private val random: Random = Random.Default,
) : ForwardingPlayer(exo) {

    private val bag = ShuffleBag(random)
    private val history = ArrayList<Int>()
    private var historyPos = -1
    private var navigatingHistory = false
    private var lastCount = -1

    init {
        exo.addListener(object : Player.Listener {
            override fun onTimelineChanged(timeline: Timeline, reason: Int) {
                val count = exo.mediaItemCount
                if (count != lastCount) {
                    lastCount = count
                    history.clear()
                    historyPos = -1
                    if (exo.shuffleModeEnabled) rebuildDeck()
                    if (count > 0) record(exo.currentMediaItemIndex)
                } else if (exo.shuffleModeEnabled) {
                    // Keep our bag in sync with whatever order the player now holds.
                    syncFromPlayer()
                }
            }

            override fun onShuffleModeEnabledChanged(shuffleModeEnabled: Boolean) {
                history.clear()
                historyPos = -1
                if (shuffleModeEnabled) rebuildDeck()
                if (exo.mediaItemCount > 0) record(exo.currentMediaItemIndex)
            }

            override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) {
                if (navigatingHistory) {
                    navigatingHistory = false
                    return
                }
                val idx = exo.currentMediaItemIndex
                if (idx == C.INDEX_UNSET) return
                if (historyPos < history.size - 1 && historyPos >= 0 && history[historyPos + 1] == idx) {
                    historyPos++
                } else {
                    record(idx)
                }
                if (exo.shuffleModeEnabled) prepareCycleIfAtEnd()
            }
        })
    }

    private fun record(idx: Int) {
        if (historyPos >= 0 && history[historyPos] == idx) return
        while (history.size > historyPos + 1) history.removeAt(history.size - 1)
        history.add(idx)
        historyPos = history.size - 1
    }

    private fun rebuildDeck() {
        val n = exo.mediaItemCount
        val cur = exo.currentMediaItemIndex.let { if (it == C.INDEX_UNSET) 0 else it }
        bag.reset(n, cur)
        exo.setShuffleOrder(BagShuffleOrder(bag.order))
    }

    private fun syncFromPlayer() {
        // Playlist size unchanged (e.g. metadata update): nothing to do.
    }

    /** When the current track is the last of the deck, pre-build the next cycle behind it. */
    private fun prepareCycleIfAtEnd() {
        val cur = exo.currentMediaItemIndex
        if (cur == C.INDEX_UNSET || bag.size != exo.mediaItemCount) return
        if (bag.isLast(cur) && bag.size > 1) {
            bag.newCycle(cur)
            exo.setShuffleOrder(BagShuffleOrder(bag.order))
        }
    }

    private fun startNewCycleFromEnd(): Boolean {
        val cur = exo.currentMediaItemIndex
        if (cur == C.INDEX_UNSET || exo.mediaItemCount <= 1) return false
        if (bag.size != exo.mediaItemCount) bag.reset(exo.mediaItemCount, cur)
        if (!bag.isLast(cur)) return false
        bag.newCycle(cur)
        exo.setShuffleOrder(BagShuffleOrder(bag.order))
        val first = bag.order[0]
        exo.seekTo(first, 0L)
        return true
    }

    override fun seekToNext() = seekToNextMediaItem()

    override fun seekToNextMediaItem() {
        if (historyPos in 0 until history.size - 1) {
            historyPos++
            navigatingHistory = true
            exo.seekTo(history[historyPos], 0L)
            return
        }
        if (exo.shuffleModeEnabled && !exo.hasNextMediaItem() && startNewCycleFromEnd()) return
        super.seekToNextMediaItem()
    }

    override fun seekToPrevious() {
        if (exo.shuffleModeEnabled && exo.currentPosition <= exo.maxSeekToPreviousPosition && historyPos > 0) {
            seekToPreviousMediaItem()
            return
        }
        super.seekToPrevious()
    }

    override fun seekToPreviousMediaItem() {
        if (exo.shuffleModeEnabled && historyPos > 0) {
            historyPos--
            navigatingHistory = true
            exo.seekTo(history[historyPos], 0L)
            return
        }
        super.seekToPreviousMediaItem()
    }

    override fun hasPreviousMediaItem(): Boolean {
        if (exo.shuffleModeEnabled && historyPos > 0) return true
        return super.hasPreviousMediaItem()
    }

    override fun hasNextMediaItem(): Boolean {
        if (historyPos in 0 until history.size - 1) return true
        if (exo.shuffleModeEnabled && exo.mediaItemCount > 1 && !super.hasNextMediaItem()) {
            val cur = exo.currentMediaItemIndex
            if (bag.size == exo.mediaItemCount && bag.isLast(cur)) return true
        }
        return super.hasNextMediaItem()
    }
}
