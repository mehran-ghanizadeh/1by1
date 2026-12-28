package com.onebyone.player

import com.onebyone.player.audio.ShuffleBag
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ShuffleBagTest {
    @Test
    fun fullCyclePlaysEveryTrackExactlyOnce() {
        for (n in 2..40) {
            val bag = ShuffleBag(kotlin.random.Random(n.toLong()))
            bag.reset(n, n / 2)
            assertEquals(n / 2, bag.order[0])
            val seen = bag.order.toList()
            assertEquals("n=$n no repeats", n, seen.toSet().size)
            assertEquals((0 until n).toSet(), seen.toSet())
        }
    }

    @Test
    fun nextWalksDeckWithoutRepeats() {
        val n = 12
        val bag = ShuffleBag(kotlin.random.Random(7))
        bag.reset(n, 3)
        val played = mutableListOf(3)
        var cur = 3
        repeat(n - 1) {
            cur = bag.nextOf(cur)
            assertTrue(cur >= 0)
            played.add(cur)
        }
        assertEquals(n, played.toSet().size)
        assertEquals(-1, bag.nextOf(cur))
    }

    @Test
    fun newCycleDoesNotRepeatAcrossBoundary() {
        for (n in 2..30) {
            val bag = ShuffleBag(kotlin.random.Random(100L + n))
            bag.reset(n, 0)
            repeat(12) {
                val old = bag.order.copyOf()
                val last = old.last()
                val k = ShuffleBag.boundaryCount(n)
                val tail = old.takeLast(k).toSet()
                val first = bag.newCycle(last)
                assertEquals(first, bag.order[0])
                assertEquals("just played stays last so next wraps to new first", last, bag.order.last())
                assertEquals(n, bag.order.toSet().size)
                for (i in 0 until minOf(k, n - 1)) {
                    assertFalse("n=$n boundary repeat at $i", bag.order[i] in tail)
                }
            }
        }
    }

    @Test
    fun previousReturnsToPreviouslyPlayedTrack() {
        val bag = ShuffleBag(kotlin.random.Random(3))
        bag.reset(8, 5)
        val a = bag.order[0]
        val b = bag.nextOf(a)
        val c = bag.nextOf(b)
        assertEquals(b, bag.previousOf(c))
        assertEquals(a, bag.previousOf(b))
        assertEquals(-1, bag.previousOf(a))
    }
}
