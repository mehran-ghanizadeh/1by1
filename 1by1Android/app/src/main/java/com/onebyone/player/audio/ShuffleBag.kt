package com.onebyone.player.audio

import kotlin.random.Random

/**
 * Fisher-Yates shuffle bag ("no-repeat deck") for shuffled playback.
 *
 * [order] is a permutation of playlist indices. Shuffled playback walks [order] forward, so every
 * track plays exactly once per cycle. When the deck wraps around, a fresh Fisher-Yates permutation
 * is built whose first tracks avoid the tail of the previous deck, so nothing repeats back-to-back
 * across cycles. The track that ended the previous deck is kept at the END of the new order, so the
 * player sitting on it advances (wraps) to the new deck's first track.
 *
 * Pure Kotlin so it can be unit tested without Android.
 */
class ShuffleBag(private val random: Random = Random.Default) {
    var order: IntArray = IntArray(0)
        private set

    val size: Int get() = order.size

    /** Builds a new deck for [n] tracks with [current] placed at position 0. */
    fun reset(n: Int, current: Int) {
        if (n <= 0) {
            order = IntArray(0)
            return
        }
        val perm = fisherYates(n)
        val cur = current.coerceIn(0, n - 1)
        val at = perm.indexOf(cur)
        if (at > 0) {
            val t = perm[0]; perm[0] = perm[at]; perm[at] = t
        }
        order = perm
    }

    fun positionOf(playlistIndex: Int): Int = order.indexOf(playlistIndex)

    fun nextOf(playlistIndex: Int): Int {
        val p = positionOf(playlistIndex)
        return if (p < 0 || p >= order.size - 1) -1 else order[p + 1]
    }

    fun previousOf(playlistIndex: Int): Int {
        val p = positionOf(playlistIndex)
        return if (p <= 0) -1 else order[p - 1]
    }

    fun isLast(playlistIndex: Int): Boolean = order.isNotEmpty() && order.last() == playlistIndex

    /**
     * Starts a new cycle after [lastPlayed] finished the previous deck.
     * Returns the first track of the new cycle.
     */
    fun newCycle(lastPlayed: Int): Int {
        val n = order.size
        if (n <= 1) return lastPlayed
        val k = boundaryCount(n)
        val oldTail = order.takeLast(k).toSet()
        val perm = fisherYates(n).toMutableList()
        // The just-played track goes last: "next" from it wraps to the new first track.
        if (perm.remove(lastPlayed)) perm.add(lastPlayed)
        // Boundary rule: none of the first k tracks of the new deck may be among the last k of the old deck.
        val head = minOf(k, n - 1)
        for (i in 0 until head) {
            if (perm[i] in oldTail) {
                val swap = (head until n - 1).firstOrNull { j -> perm[j] !in oldTail }
                    ?: (head until n - 1).firstOrNull { j -> perm[j] != lastPlayed }
                if (swap != null) {
                    val t = perm[i]; perm[i] = perm[swap]; perm[swap] = t
                }
            }
        }
        order = perm.toIntArray()
        return order[0]
    }

    fun adopt(newOrder: IntArray) {
        order = newOrder
    }

    companion object {
        /** How many tracks at the cycle boundary are protected from repeating (1, or min(2, n/3) when n >= 4). */
        fun boundaryCount(n: Int): Int = if (n >= 4) minOf(2, n / 3).coerceAtLeast(1) else 1
    }

    private fun fisherYates(n: Int): IntArray {
        val a = IntArray(n) { it }
        for (i in n - 1 downTo 1) {
            val j = random.nextInt(i + 1)
            val t = a[i]; a[i] = a[j]; a[j] = t
        }
        return a
    }
}
