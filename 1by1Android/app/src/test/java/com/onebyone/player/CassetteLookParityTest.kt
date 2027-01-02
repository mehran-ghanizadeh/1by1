package com.onebyone.player

import com.onebyone.player.ui.cassette.CassettePalette
import com.onebyone.player.ui.cassette.CassetteShellStyle
import com.onebyone.player.ui.cassette.CassetteVector
import com.onebyone.player.ui.cassette.TrackColorHash
import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * Cross-platform parity: the same content hash must give the same shell colour, label hue slot,
 * label tone, tape colour, body model and reel-hub colour on Android and Windows.
 * The identical table is asserted by the Rust test `cross_platform_look_parity_table` in cassette.rs.
 * Columns: hash, shell, label hue slot, label tone, tape, model, hub.
 */
class CassetteLookParityTest {
    private val table = listOf(
        ulongArrayOf(0x29D10E8F84DF6F60uL, 0uL, 3uL, 3uL, 4uL, 3uL, 0uL), // song_0.mp3
        ulongArrayOf(0xE402B51C3D9F9518uL, 24uL, 1uL, 3uL, 5uL, 3uL, 4uL), // song_1.mp3
        ulongArrayOf(0x709500EFD4ACA483uL, 3uL, 4uL, 0uL, 2uL, 4uL, 1uL), // song_2.mp3
        ulongArrayOf(0xEF77B4EBCA8649E3uL, 3uL, 9uL, 2uL, 0uL, 6uL, 1uL), // Bohemian Rhapsody.mp3
        ulongArrayOf(0x24AE834336ADED4DuL, 13uL, 29uL, 1uL, 2uL, 7uL, 7uL), // شب خون.flac
        ulongArrayOf(0xD71B888753A75285uL, 5uL, 2uL, 3uL, 1uL, 0uL, 1uL), // track.wav
        ulongArrayOf(0x43F73561741536A7uL, 7uL, 22uL, 1uL, 0uL, 5uL, 3uL), // a.mp3
        ulongArrayOf(0x0000000000000000uL, 0uL, 0uL, 0uL, 0uL, 0uL, 6uL), // raw
        ulongArrayOf(0x0000000000000001uL, 1uL, 0uL, 0uL, 0uL, 7uL, 7uL), // raw
        ulongArrayOf(0xFFFFFFFFFFFFFFFFuL, 31uL, 3uL, 3uL, 5uL, 2uL, 2uL), // raw
        ulongArrayOf(0x0123456789ABCDEFuL, 15uL, 25uL, 3uL, 5uL, 7uL, 2uL), // raw
        ulongArrayOf(0xFEDCBA9876543210uL, 16uL, 14uL, 0uL, 0uL, 4uL, 7uL), // raw
        ulongArrayOf(0x8000000000000000uL, 0uL, 20uL, 0uL, 8uL, 1uL, 4uL), // raw
        ulongArrayOf(0xDEADBEEFCAFEBABEuL, 30uL, 26uL, 2uL, 6uL, 6uL, 6uL), // raw
    )

    @Test
    fun fileNameHashesMatchTheSharedTable() {
        val names = listOf("song_0.mp3", "song_1.mp3", "song_2.mp3", "Bohemian Rhapsody.mp3", "شب خون.flac", "track.wav", "a.mp3")
        names.forEachIndexed { i, n -> assertEquals(n, table[i][0], TrackColorHash.trackColorHash(n)) }
    }

    @Test
    fun lookIndicesMatchWindowsForEverySampleHash() {
        for (row in table) {
            val h = row[0]
            val tag = "hash %016x".format(h.toLong())
            assertEquals(tag + " shell", row[1].toInt(), CassettePalette.shellIndex(h))
            assertEquals(tag + " label hue", row[2].toInt(), CassettePalette.labelHueIndex(h))
            assertEquals(tag + " label tone", row[3].toInt(), CassettePalette.labelToneIndex(h))
            assertEquals(tag + " tape", row[4].toInt(), CassettePalette.tapeIndex(h))
            assertEquals(tag + " model", row[5].toInt(), CassetteShellStyle.fromHash(h).ordinal)
            assertEquals(tag + " hub", row[6].toInt(), CassetteVector.hubIndex(h))
        }
    }
}
