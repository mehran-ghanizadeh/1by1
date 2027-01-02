package com.onebyone.player

import com.onebyone.player.ui.cassette.CassetteHueTracker
import com.onebyone.player.ui.cassette.CassetteModel
import com.onebyone.player.ui.cassette.CassetteShellColor
import com.onebyone.player.ui.cassette.CassetteShellRecolor
import com.onebyone.player.ui.cassette.CassettePalette
import com.onebyone.player.ui.cassette.CassetteStyle
import com.onebyone.player.ui.cassette.CassetteVector
import com.onebyone.player.ui.cassette.CRect
import com.onebyone.player.ui.cassette.ReelAngles
import com.onebyone.player.ui.cassette.ReelSpinIntegrator
import com.onebyone.player.ui.cassette.TrackColorHash
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.abs
import kotlin.random.Random

class CassetteTest {

    @Test
    fun spoolRadiiEndpointsAndMiddle() {
        val (l0, r0) = CassetteModel.spoolRadii(0f)
        // Left supply reel starts full at 00:00 (same as Windows).
        assertEquals(CassetteModel.SPOOL_R_MAX, l0, 1e-3f)
        assertEquals(CassetteModel.SPOOL_R_MIN, r0, 1e-3f)
        val (lm, rm) = CassetteModel.spoolRadii(0.5f)
        assertEquals(lm, rm, 1e-3f)
        val (l1, r1) = CassetteModel.spoolRadii(1f)
        assertEquals(CassetteModel.SPOOL_R_MIN, l1, 1e-3f)
        assertEquals(CassetteModel.SPOOL_R_MAX, r1, 1e-3f)
    }

    @Test
    fun spoolRadiiClampOutOfRangeAndNaN() {
        assertEquals(CassetteModel.spoolRadii(0f), CassetteModel.spoolRadii(-3f))
        assertEquals(CassetteModel.spoolRadii(1f), CassetteModel.spoolRadii(7f))
        assertEquals(CassetteModel.spoolRadii(0f), CassetteModel.spoolRadii(Float.NaN))
    }

    @Test
    fun spoolRadiiMonotonicAndConstantArea() {
        var prevL = Float.MAX_VALUE
        var prevR = -1f
        val area0 = CassetteModel.spoolRadii(0f).let { it.first * it.first + it.second * it.second }
        for (i in 0..100) {
            val (l, r) = CassetteModel.spoolRadii(i / 100f)
            assertTrue("left shrinks", l <= prevL + 1e-3f)
            assertTrue("right grows", r >= prevR - 1e-3f)
            assertEquals(area0, l * l + r * r, 1f)
            prevL = l
            prevR = r
        }
    }

    @Test
    fun progressUsesSeekPreviewAndResetsWhenStopped() {
        assertEquals(0.25f, CassetteModel.progress(10_000, 40_000, null, false), 1e-4f)
        assertEquals(0.8f, CassetteModel.progress(10_000, 40_000, 0.8f, false), 1e-4f)
        assertEquals(0f, CassetteModel.progress(10_000, 40_000, null, true), 1e-4f)
        assertEquals(0f, CassetteModel.progress(10_000, 0, null, false), 1e-4f)
        assertEquals(1f, CassetteModel.progress(0, 0, 1.5f, false), 1e-4f)
    }

    private fun rpm(degPerSec: Float) = degPerSec / 6f

    @Test
    fun reelSpeedMatchesRealCassetteRpmAtEmptyAndFullPacks() {
        val empty = rpm(CassetteModel.reelSpeedDegPerSec(CassetteModel.SPOOL_R_MIN))
        val full = rpm(CassetteModel.reelSpeedDegPerSec(CassetteModel.SPOOL_R_MAX))
        assertEquals(41.3f, empty, 0.2f)
        assertEquals(18.2f, full, 0.2f)
        assertEquals(11.0f, CassetteModel.drawnRadiusToMm(CassetteModel.SPOOL_R_MIN), 1e-4f)
        assertEquals(25.0f, CassetteModel.drawnRadiusToMm(CassetteModel.SPOOL_R_MAX), 1e-4f)
        for (i in 0..20) {
            val (l, r) = CassetteModel.reelSpeedsDegPerSec(i / 20f)
            for (w in listOf(l, r)) assertTrue("rpm " + rpm(w), rpm(w) in 18.0f..41.5f)
        }
    }

    @Test
    fun takeUpReelIsFastAtStartAndSlowAtEndSupplyOpposite() {
        val (l0, r0) = CassetteModel.reelSpeedsDegPerSec(0f)
        val (l1, r1) = CassetteModel.reelSpeedsDegPerSec(1f)
        assertTrue(r0 > r1)
        assertTrue(l1 > l0)
        val realRatio = CassetteModel.REAL_FULL_R_MM / CassetteModel.REAL_HUB_R_MM
        assertEquals(realRatio, r0 / l0, 1e-3f)
        assertEquals(realRatio, l1 / r1, 1e-3f)
        val (lm, rm) = CassetteModel.reelSpeedsDegPerSec(0.5f)
        assertEquals(lm, rm, 1e-3f)
        var prev = CassetteModel.reelSpeedsDegPerSec(0f)
        for (i in 1..50) {
            val cur = CassetteModel.reelSpeedsDegPerSec(i / 50f)
            assertTrue(cur.second < prev.second && cur.first > prev.first)
            prev = cur
        }
    }

    @Test
    fun reelSpinIntegratorFollowsPackRadiiSpeedAndPause() {
        fun spin(p: Float, ms: Int, speed: Double = 1.0): ReelSpinIntegrator {
            val s = ReelSpinIntegrator()
            repeat(ms / 10) { s.advance(10.0, p, speed) }
            return s
        }
        val start = spin(0f, 1000).angles
        assertTrue(start.right > start.left * 2f)
        assertEquals(CassetteModel.reelSpeedsDegPerSec(0f).second, start.right, 0.5f)
        assertEquals(CassetteModel.reelSpeedsDegPerSec(0f).first, start.left, 0.5f)
        val end = spin(1f, 1000).angles
        assertTrue(end.left > end.right * 2f)
        val half = spin(0f, 1000, 0.5).angles
        assertEquals(start.right, half.right * 2f, 0.5f)
        assertEquals(start.left, half.left * 2f, 0.5f)
        // Pause = no advances: angles stay frozen; afterwards spinning resumes.
        val s = spin(0.3f, 500)
        val frozen = s.angles
        assertEquals(frozen, s.angles)
        s.advance(100.0, 0.3f, 1.0)
        assertTrue(s.angles.left > frozen.left && s.angles.right > frozen.right)
        // Long play stays wrapped in [0, 360).
        val lng = spin(0f, 60_000).angles
        assertTrue(lng.left in 0f..360f && lng.right in 0f..360f && lng.left < 360f && lng.right < 360f)
        s.reset()
        assertEquals(ReelAngles.ZERO, s.angles)
    }

    /** Cross-platform parity table: (progress, left deg/s, right deg/s), identical in the Windows Rust tests. */
    @Test
    fun reelSpeedsMatchWindowsParityTable() {
        val table = listOf(
            Triple(0.00f, 109.091f, 247.934f),
            Triple(0.25f, 121.906f, 172.759f),
            Triple(0.50f, 140.767f, 140.767f),
            Triple(0.75f, 172.759f, 121.906f),
            Triple(1.00f, 247.934f, 109.091f),
        )
        for ((p, l, r) in table) {
            val (al, ar) = CassetteModel.reelSpeedsDegPerSec(p)
            assertEquals("left p=" + p, l, al, 0.01f)
            assertEquals("right p=" + p, r, ar, 0.01f)
        }
    }

    @Test
    fun huesAreValidAndAtLeast40DegreesApart() {
        val rnd = Random(1234)
        var prev: Float? = null
        repeat(2000) {
            val h = CassetteModel.randomHueForTrack(prev, rnd)
            assertTrue(h >= 0f && h < 360f)
            prev?.let { assertTrue("hue $h too close to $it", CassetteModel.hueDistance(h, it) >= 40f - 1e-3f) }
            prev = h
        }
    }

    @Test
    fun hueTrackerChangesPerLoadedFileAndKeepsColourWhenStopped() {
        val t = CassetteHueTracker()
        assertTrue(t.syncTrack("a.mp3", Random(1)))
        val h1 = t.hue
        assertNotNull(h1)
        assertFalse(t.syncTrack("a.mp3", Random(2)))
        assertEquals(h1, t.hue)
        assertFalse(t.syncTrack(null))
        assertEquals(h1, t.hue)
        assertTrue(t.syncTrack("a.mp3", Random(3)))
        // Deterministic: the same file gets the same hue again.
        assertEquals(h1, t.hue)
    }

    @Test
    fun labelLinesShowTitleAndFilename() {
        assertEquals("Artist — Title" to "song.mp3", CassetteModel.labelLines("song.mp3", "Title", "Artist"))
        assertEquals("Title" to "song.mp3", CassetteModel.labelLines("song.mp3", "Title", " "))
        assertEquals("Artist — song" to "song.mp3", CassetteModel.labelLines("song.mp3", null, "Artist"))
        assertEquals("song" to "song.mp3", CassetteModel.labelLines("song.mp3", "", ""))
        assertNull(CassetteModel.labelLines(null, "Title", "Artist"))
    }

    private val fitted = CassetteModel.fittedCassetteRect(978f, 636f)

    @Test
    fun labelLayoutWithoutCoverIsCentredAndUnchanged() {
        for (line in 0..1) {
            val a = CassetteModel.labelLineRect(fitted, line)
            val b = CassetteModel.labelLineRectFor(fitted, line, false)
            assertEquals(a, b)
            assertEquals(165f, a.x, 1e-3f)
            assertEquals(813f, a.right, 1e-3f)
        }
        assertEquals(130f, CassetteModel.labelLineRect(fitted, 0).bottom, 1e-3f)
        assertEquals(178f, CassetteModel.labelLineRect(fitted, 1).bottom, 1e-3f)
    }

    @Test
    fun labelCoverSitsLeftOfBothTextLines() {
        val cover = CassetteModel.labelCoverRect(fitted)
        assertEquals(92f, cover.x, 1e-3f)
        assertEquals(87.5f, cover.y, 1e-3f)
        assertEquals(100f, cover.w, 1e-3f)
        assertEquals(100f, cover.h, 1e-3f)
        for (line in 0..1) {
            val r = CassetteModel.labelLineRectFor(fitted, line, true)
            assertEquals(208f, r.x, 1e-3f)
            assertEquals(813f, r.right, 1e-3f)
            assertEquals(CassetteModel.labelLineRect(fitted, line).y, r.y, 1e-3f)
            assertTrue(r.x >= cover.right)
        }
        // Vertically centred between the ruled lines (114 and 161 -> midpoint 137.5).
        assertEquals(137.5f, cover.y + cover.h / 2f, 1e-3f)
    }

    @Test
    fun labelCoverScalesProportionallyWithTheCassette() {
        val half = CassetteModel.fittedCassetteRect(489f, 1000f)
        assertEquals(489f, half.w, 1e-3f)
        val cover = CassetteModel.labelCoverRect(half)
        assertEquals(half.x + 46f, cover.x, 1e-3f)
        assertEquals(50f, cover.w, 1e-3f)
        assertEquals(4f, CassetteModel.labelCoverRadiusPx(half.h), 1e-3f)
        assertTrue(abs(CassetteModel.labelFontPx(636f, 0) - 34f) < 1e-3f)
    }

    @Test
    fun fittedRectKeepsAspectAndCentres() {
        val r: CRect = CassetteModel.fittedCassetteRect(1000f, 1000f)
        assertEquals(1000f, r.w, 1e-3f)
        assertEquals(1000f / CassetteModel.ASPECT, r.h, 1e-3f)
        assertEquals(0f, r.x, 1e-3f)
        assertEquals((1000f - r.h) / 2f, r.y, 1e-3f)
    }

    // ---------------- cassette shell colours ----------------

    @Test
    fun legacyShellSettingNamesStillParseWithoutErrors() {
        // The Settings "Cassette shell" choice was removed, but legacy stored values must still parse safely.
        assertEquals(CassetteShellColor.Random, CassetteShellColor.fromSetting("Random"))
        for (c in CassetteShellColor.OPTIONS) {
            assertEquals(c, CassetteShellColor.fromSetting(c.settingName))
            assertEquals(c, CassetteShellColor.fromSetting(c.settingName.lowercase()))
        }
        assertEquals(CassetteShellColor.Random, CassetteShellColor.fromSetting("purple"))
        assertEquals(CassetteShellColor.Random, CassetteShellColor.fromSetting(""))
        assertEquals(CassetteShellColor.Random, CassetteShellColor.fromSetting(null))
        assertEquals("Random", CassetteShellColor.sanitizeSetting("legacy"))
        assertEquals("Ivory", CassetteShellColor.sanitizeSetting(" ivory "))
    }

    @Test
    fun settingsDisplayNoLongerOffersCassetteShellChoice() {
        val src = findSource("ui/components/SettingsSheet.kt")
        assertFalse("Cassette shell dropdown must be removed from Settings", src.contains("Cassette shell"))
        assertFalse(src.contains("CassetteShellSelector"))
        assertFalse(src.contains("onSelectCassetteShell"))
        val main = findSource("MainActivity.kt")
        assertFalse(main.contains("onSelectCassetteShell"))
    }

    private fun findSource(rel: String): String {
        var dir: java.io.File? = java.io.File(System.getProperty("user.dir") ?: ".").absoluteFile
        while (dir != null) {
            for (base in listOf("src/main/java/com/onebyone/player/", "app/src/main/java/com/onebyone/player/")) {
                val f = java.io.File(dir, base + rel)
                if (f.isFile) return f.readText()
            }
            dir = dir.parentFile
        }
        throw AssertionError("source not found: " + rel)
    }


    // ---------------- deterministic track colours (content fingerprint) ----------------

    private fun pattern(n: Int): ByteArray = ByteArray(n) { ((it * 31 + 7) and 0xFF).toByte() }

    @Test
    fun fileNameHashMatchesSharedFnv1aSplitMix64Values() {
        assertEquals(0xf52a15e9a9b5e89bUL, TrackColorHash.trackColorHash(""))
        assertEquals(0x43f73561741536a7UL, TrackColorHash.trackColorHash("a.mp3"))
        assertEquals(0x591970815cddd013UL, TrackColorHash.trackColorHash("track.mp3"))
        assertEquals(0x99d2ed60401edf81UL, TrackColorHash.trackColorHash("Song.MP3"))
        // Case-insensitive and trimmed.
        assertEquals(TrackColorHash.trackColorHash("song.mp3"), TrackColorHash.trackColorHash("  SONG.Mp3 "))
        assertEquals(0xb8c0ad8e515bf61cUL, TrackColorHash.trackColorHash("آهنگ فارسی.mp3"))
        assertEquals(223f, TrackColorHash.labelHue(TrackColorHash.trackColorHash("a.mp3")), 0f)
    }

    @Test
    fun contentHashMatchesExpectedValuesForSmallAndLargeFiles() {
        fun h(n: Int) = TrackColorHash.contentHashOfFile(writeTemp("c$n.bin", pattern(n)))!!
        assertEquals(0x813f0174a2367c13UL, h(0))
        assertEquals(0x7dbb8ffffa40aff9UL, h(1))
        assertEquals(0x1d03c6768aadfd98UL, h(100))
        assertEquals(0xfe1cd4687fc7e1abUL, h(65536))
        assertEquals(0x749dd5e135ca7ac4UL, h(65537))
        assertEquals(0x5249fc4a077a1bcdUL, h(70000))
        assertEquals(0xbc4f9e182883eb1cUL, h(200000))
    }

    private val tempDir: java.io.File by lazy {
        java.nio.file.Files.createTempDirectory("cassette-hash").toFile().also { it.deleteOnExit() }
    }

    private fun writeTemp(name: String, data: ByteArray): java.io.File =
        java.io.File(tempDir, name).also { it.writeBytes(data); it.deleteOnExit() }

    @Test
    fun identicalContentWithDifferentFileNamesGivesSameColours() {
        val data = pattern(150000)
        val a = writeTemp("first name.mp3", data)
        val b = writeTemp("completely-different.flac", data)
        val ha = TrackColorHash.contentHashOfFile(a)!!
        val hb = TrackColorHash.contentHashOfFile(b)!!
        assertEquals(ha, hb)
        assertEquals(CassetteStyle(ha), CassetteStyle(hb))
        assertEquals(CassettePalette.shellIndex(ha), CassettePalette.shellIndex(hb))
        assertEquals(CassettePalette.tapeIndex(ha), CassettePalette.tapeIndex(hb))
        // Repeated reads are stable.
        assertEquals(ha, TrackColorHash.contentHashOfFile(a))
        // Different content (one byte changed in the tail) changes the hash.
        val changed = data.copyOf().also { it[it.size - 10] = (it[it.size - 10] + 1).toByte() }
        val c = writeTemp("changed.mp3", changed)
        assertTrue(TrackColorHash.contentHashOfFile(c) != ha)
        // Same size but different head also changes it.
        val changedHead = data.copyOf().also { it[5] = (it[5] + 1).toByte() }
        assertTrue(TrackColorHash.contentHashOfFile(writeTemp("changedHead.mp3", changedHead)) != ha)
        // Missing file -> null (caller falls back to the file-name hash).
        assertNull(TrackColorHash.contentHashOfFile(java.io.File(tempDir, "does-not-exist.mp3")))
    }

    // ---------------- shared cross-platform hash palette (32 shells, 144 label colourways, 10 tapes) ----------------

    @Test
    fun sharedShellPaletteHas32ExactColours() {
        assertEquals(32, CassettePalette.SHELL_PALETTE.size)
        assertEquals(32, CassettePalette.SHELL_NAMES.size)
        val expected = listOf(
            listOf(72, 65, 96), listOf(52, 54, 62), listOf(216, 208, 192), listOf(44, 72, 128),
            listOf(112, 42, 54), listOf(46, 86, 66), listOf(132, 86, 42), listOf(96, 98, 108),
            listOf(36, 52, 88), listOf(54, 96, 118), listOf(38, 92, 92), listOf(62, 104, 88),
            listOf(86, 98, 56), listOf(108, 96, 68), listOf(148, 98, 58), listOf(142, 68, 48),
            listOf(128, 48, 44), listOf(124, 58, 76), listOf(92, 52, 86), listOf(68, 54, 108),
            listOf(78, 92, 124), listOf(84, 108, 116), listOf(70, 96, 74), listOf(118, 74, 52),
            listOf(88, 62, 48), listOf(116, 102, 94), listOf(176, 168, 154), listOf(188, 192, 198),
            listOf(60, 68, 78), listOf(98, 66, 92), listOf(122, 88, 62), listOf(50, 78, 98),
        )
        assertEquals(expected, CassettePalette.SHELL_PALETTE.map { it.toList() })
        assertEquals(32, expected.toSet().size)
        // Default (no track) = index 0 Slate.
        assertEquals(0, CassetteStyle(null).shellIndex)
        assertEquals(listOf(72, 65, 96), CassetteVector.shellBaseRgb(CassetteStyle(null).shellIndex).toList())
        // Every shell is reachable and borders / frames stay a darker shade of the chosen shell colour.
        val seen = HashSet<Int>()
        for (i in 0 until 4000) seen.add(CassettePalette.shellIndex(TrackColorHash.trackColorHash("song_$i.mp3")))
        assertEquals(32, seen.size)
        for (i in 0 until 32) {
            val base = CassetteVector.shellBaseRgb(i)
            assertEquals(expected[i], base.toList())
            assertTrue("border $i darker", CassetteVector.luminance(CassetteVector.shellBorderRgb(i)) < CassetteVector.luminance(base))
            assertTrue("frame $i darker", CassetteVector.luminance(CassetteVector.windowFrameRgb(i)) < CassetteVector.luminance(base))
        }
    }

    @Test
    fun unsigned64BitHashIndicesMatchRustU64() {
        // Hashes with the sign bit set must be treated as unsigned (Rust u64), not as negative Longs.
        val signed = longArrayOf(-1L, Long.MIN_VALUE, -12345678901234567L, 0x43f73561741536a7L, 0xf52a15e9a9b5e89bUL.toLong())
        for (v in signed) {
            val h = v.toULong()
            assertEquals((h % 32UL).toInt(), CassettePalette.shellIndex(h))
            assertEquals(((h shr 24) % 10UL).toInt(), CassettePalette.tapeIndex(h))
            assertEquals(((h shr 8) % 36UL).toInt(), CassettePalette.labelHueIndex(h))
            assertEquals(((h shr 16) % 4UL).toInt(), CassettePalette.labelToneIndex(h))
        }
        assertEquals(31, CassettePalette.shellIndex((-1L).toULong()))
        assertEquals((0xFFFFFFFFFFFFFFFFUL shr 24).let { (it % 10UL).toInt() }, CassettePalette.tapeIndex((-1L).toULong()))
        // Known shared file-name hashes.
        val a = TrackColorHash.trackColorHash("a.mp3")
        assertEquals(0x43f73561741536a7UL, a)
        assertEquals((a % 32UL).toInt(), CassettePalette.shellIndex(a))
        assertTrue(CassettePalette.shellIndex(a) in 0 until 32)
    }

    @Test
    fun labelColourwaysAre144AndContrastGuardShiftsClashingHues() {
        assertEquals(144, CassettePalette.LABEL_COLORWAYS)
        val hueSlots = HashSet<Int>()
        val tones = HashSet<Int>()
        val combos = HashSet<Pair<Int, Int>>()
        var shifted = 0
        var unshifted = 0
        for (i in 0 until 6000) {
            val h = TrackColorHash.trackColorHash("track_$i.flac")
            val hi = CassettePalette.labelHueIndex(h)
            val ti = CassettePalette.labelToneIndex(h)
            hueSlots.add(hi); tones.add(ti); combos.add(hi to ti)
            val baseHue = hi * 10f
            val shell = CassettePalette.SHELL_PALETTE[CassettePalette.shellIndex(h)]
            val hsv = CassetteModel.rgbToHsv(shell[0], shell[1], shell[2])
            val hue = CassettePalette.labelHue(h)
            if (hsv[1] > 0.20f && CassetteModel.hueDistance(baseHue, hsv[0]) < 28f) {
                assertEquals((baseHue + 150f) % 360f, hue, 1e-3f)
                shifted++
            } else {
                assertEquals(baseHue, hue, 0f)
                unshifted++
            }
            val up = CassetteVector.upperLabelRgb(h)
            val lo = CassetteVector.lowerLabelRgb(h)
            assertTrue(CassetteVector.luminance(up) > CassetteVector.luminance(lo))
            val upHsv = CassetteModel.rgbToHsv(up[0], up[1], up[2])
            assertTrue("upper pastel", upHsv[1] <= 0.25f && upHsv[2] > 0.9f)
        }
        assertEquals(36, hueSlots.size)
        assertEquals(4, tones.size)
        assertEquals(144, combos.size)
        assertTrue("contrast guard triggers sometimes", shifted > 0)
        assertTrue("and not always", unshifted > 0)
        // Tone table: check saturation / value of each tone on a hash whose label hue is not shifted.
        val toneSV = arrayOf(
            floatArrayOf(0.80f, 0.96f, 0.18f, 0.98f),
            floatArrayOf(0.68f, 0.90f, 0.22f, 0.97f),
            floatArrayOf(0.88f, 0.86f, 0.15f, 0.98f),
            floatArrayOf(0.56f, 0.94f, 0.24f, 0.97f),
        )
        val checked = BooleanArray(4)
        for (i in 0 until 6000) {
            val h = TrackColorHash.trackColorHash("track_$i.flac")
            val ti = CassettePalette.labelToneIndex(h)
            if (checked[ti]) continue
            val hue = CassettePalette.labelHue(h)
            val lo = CassetteModel.rgbToHsv(CassetteVector.lowerLabelRgb(h).let { it[0] } , CassetteVector.lowerLabelRgb(h)[1], CassetteVector.lowerLabelRgb(h)[2])
            val upRgb = CassetteVector.upperLabelRgb(h)
            val up = CassetteModel.rgbToHsv(upRgb[0], upRgb[1], upRgb[2])
            assertEquals("tone $ti lower s", toneSV[ti][0], lo[1], 0.02f)
            assertEquals("tone $ti lower v", toneSV[ti][1], lo[2], 0.02f)
            assertEquals("tone $ti upper s", toneSV[ti][2], up[1], 0.02f)
            assertEquals("tone $ti upper v", toneSV[ti][3], up[2], 0.02f)
            assertTrue(CassetteModel.hueDistance(lo[0], hue) < 3f)
            checked[ti] = true
        }
        assertTrue(checked.all { it })
        // No track: classic cream upper and orange lower.
        assertEquals(listOf(249, 248, 226), CassetteVector.upperLabelRgb(null).toList())
        assertEquals(listOf(250, 149, 50), CassetteVector.lowerLabelRgb(null).toList())
    }

    @Test
    fun tapePaletteHas10ClassicColoursDrivenByHashBits24() {
        assertEquals(10, CassettePalette.TAPE_PALETTE.size)
        val expectedDark = listOf(
            listOf(176, 158, 128), listOf(116, 72, 34), listOf(138, 104, 78), listOf(28, 28, 34), listOf(104, 30, 42),
            listOf(148, 78, 40), listOf(168, 76, 22), listOf(30, 46, 86), listOf(68, 72, 80), listOf(46, 48, 54),
        )
        val expectedLight = listOf(
            listOf(214, 198, 168), listOf(150, 102, 52), listOf(174, 138, 110), listOf(52, 52, 62), listOf(138, 50, 64),
            listOf(184, 108, 64), listOf(204, 106, 42), listOf(52, 72, 118), listOf(98, 102, 112), listOf(72, 76, 84),
        )
        for (i in 0 until 10) {
            val (d, l) = CassetteVector.tapeColors(i)
            assertEquals("dark $i", expectedDark[i], d.toList())
            assertEquals("light $i", expectedLight[i], l.toList())
            assertTrue("light brighter than dark $i", CassetteVector.luminance(l) > CassetteVector.luminance(d))
        }
        // Default when no track is loaded: index 1 Classic Brown.
        assertEquals(1, CassetteStyle(null).tapeIndex)
        assertEquals(listOf(116, 72, 34), CassetteVector.tapeColors(CassetteStyle(null).tapeIndex).first.toList())
        val seen = HashSet<Int>()
        for (i in 0 until 4000) {
            val h = TrackColorHash.trackColorHash("song_$i.mp3")
            val t = CassetteStyle(h).tapeIndex
            assertEquals(((h shr 24) % 10UL).toInt(), t)
            seen.add(t)
        }
        assertEquals(10, seen.size)
        // Bits 0..23 do not influence the tape index; bits 24+ do.
        val base = 0x123456789A000000UL
        for (low in listOf(0UL, 0xFFFFFFUL, 0x123456UL)) {
            assertEquals(CassettePalette.tapeIndex(base), CassettePalette.tapeIndex(base or low))
        }
    }

    // ---- pure vector cassette renderer ----

    @Test
    fun vectorGeometryKeepsOverlayAlignment() {
        // Reel holes are centred on the reel centres used by the spool / reel overlay.
        assertTrue(CassetteVector.REEL_HOLE_R > CassetteModel.REEL_DISK_R)
        assertTrue(CassetteVector.REEL_OUTER_R <= CassetteVector.REEL_HOLE_R)
        assertTrue(CassetteVector.REEL_RING_INNER_R < CassetteVector.REEL_OUTER_R)
        assertTrue(CassetteVector.REEL_TOOTH_TIP_R < CassetteVector.REEL_RING_INNER_R)
        assertEquals(6, CassetteVector.reelToothAngles().size)
        val angles = CassetteVector.reelToothAngles()
        for (i in 1 until angles.size) assertEquals(60f, angles[i] - angles[i - 1], 1e-3f)
        // Central cavity equals the window interior the tape was always clipped to.
        assertEquals(CassetteModel.WIN.toList(), CassetteVector.CAVITY.toList())
        // Label contains the cover thumbnail and both text lines.
        val full = CRect(0f, 0f, CassetteModel.SRC_W, CassetteModel.SRC_H)
        val cover = CassetteModel.labelCoverRect(full)
        assertTrue(cover.x > CassetteVector.LABEL_L && cover.y > CassetteVector.LABEL_T)
        assertTrue(cover.bottom < CassetteVector.LABEL_SPLIT_Y)
        for (line in 0..1) {
            val r = CassetteModel.labelLineRect(full, line)
            assertTrue(r.x > CassetteVector.LABEL_L && r.right < CassetteVector.LABEL_R)
            assertTrue(r.bottom <= CassetteVector.LABEL_SPLIT_Y)
        }
        // Trapezoid widens towards the bottom and stays inside the shell.
        val (tl, tr) = CassetteVector.trapezoidEdges(CassetteVector.TRAP_TOP_Y)
        val (bl, br) = CassetteVector.trapezoidEdges(CassetteVector.TRAP_BOT_Y)
        assertTrue(bl < tl && br > tr)
        assertTrue(bl > CassetteVector.SHELL_L && br < CassetteVector.SHELL_R)
        for ((hx, hy) in CassetteVector.CAPSTAN_HOLES + CassetteVector.GUIDE_HOLES) {
            val (l, r) = CassetteVector.trapezoidEdges(hy)
            assertTrue(hx > l && hx < r)
        }
        for ((sx, sy) in CassetteVector.SCREWS) {
            assertTrue(sx > CassetteVector.SHELL_L && sx < CassetteVector.SHELL_R)
            assertTrue(sy > CassetteVector.SHELL_T && sy < CassetteVector.SHELL_B)
        }
    }
    @Test
    fun reelSpindleCentresAndEmptyCavityAreHollowLikeWindows() {
        val src = findSource("ui/cassette/CassetteVector.kt")
        // The reel holes + central cavity are clipped OUT of the shell (and its shadow), so they are
        // fully transparent instead of being filled with the old dark cavity colour.
        assertTrue(src.contains("canvas.clipOutPath(openingsPath)"))
        assertFalse(src.contains("Color.rgb(24, 19, 36)"))
        // Tape is only drawn inside the central cavity, never inside the reel holes.
        assertTrue(src.contains("drawTape(canvas, cavityPath, progress, style.tapeIndex)"))
        assertFalse(src.contains("drawTape(canvas, openingsPath"))
        // The rim strokes around the openings are drawn after the clip-out ends, so they stay intact.
        val clipEnd = src.indexOf("// end of the openings clip-out")
        val rims = src.indexOf("// Crisp dark-tinted outlines framing the reel cutouts")
        assertTrue(clipEnd in 1 until rims)
        // Both reel layers are hollow rings (even-odd outer + inner circle) united with the 6 teeth,
        // so the spindle interior stays empty.
        val dark = src.substring(src.indexOf("private val reelDarkOutlinePath"), src.indexOf("private val reelWhitePath"))
        assertTrue(dark.contains("Path.FillType.EVEN_ODD"))
        assertTrue(dark.contains("addCircle(0f, 0f, REEL_DARK_INNER_R, Path.Direction.CW)"))
        assertTrue(dark.contains("REEL_DARK_TOOTH_TIP_R, -halfW"))
        val white = src.substring(src.indexOf("private val reelWhitePath"), src.indexOf("private fun drawReel"))
        assertTrue(white.contains("Path.FillType.EVEN_ODD"))
        assertTrue(white.contains("addCircle(0f, 0f, REEL_RING_INNER_R, Path.Direction.CW)"))
        val reel = src.substring(src.indexOf("private fun drawReel"), src.indexOf("private fun drawTrapezoid"))
        assertFalse(reel.contains("drawCircle"))

        // Geometry: the centre of each reel and the area between the teeth (r < 24.5) is outside
        // every reel layer, while the white ring (44.5..51.5) and the teeth are covered.
        val darkToothTip = 24.5f
        val darkInner = 37.5f
        for ((cx, cy) in listOf(CassetteModel.REEL_LEFT, CassetteModel.REEL_RIGHT)) {
            // centre is inside the punched reel hole
            assertTrue(CassetteVector.REEL_HOLE_R > darkInner)
            // spindle interior radius is smaller than the innermost reel ink
            assertTrue(darkToothTip < CassetteVector.REEL_TOOTH_TIP_R)
            assertTrue(cx > CassetteVector.SHELL_L && cx < CassetteVector.SHELL_R)
            assertTrue(cy > CassetteVector.SHELL_T && cy < CassetteVector.SHELL_B)
        }
        // Reel holes do not overlap the central cavity, so the tape never reaches the reel centres.
        val (lx, _) = CassetteModel.REEL_LEFT
        val (rx, _) = CassetteModel.REEL_RIGHT
        assertTrue(lx + CassetteVector.REEL_HOLE_R < CassetteVector.CAVITY[0])
        assertTrue(rx - CassetteVector.REEL_HOLE_R > CassetteVector.CAVITY[2])
        // White ring band is opaque ink; centre is not.
        assertTrue(CassetteVector.REEL_RING_INNER_R > darkInner)
    }

    @Test
    fun narrowTrackListPutsShuffleThenRepeatThenMiniCassetteAtTheRight() {
        val main = findSource("ui/MainScreen.kt")
        val start = main.indexOf("if (!cassetteExpanded) {")
        val end = main.indexOf("} else if (compactTransport) {", start)
        assertTrue(start in 1 until end)
        val row = main.substring(start, end)
        val shuffle = row.indexOf("WinIcons.Shuffle")
        val repeat = row.indexOf("\"Repeat\"")
        val cassette = row.indexOf("CassetteImage(")
        assertTrue(shuffle in 1 until repeat)
        assertTrue(repeat in 1 until cassette)
    }
}
