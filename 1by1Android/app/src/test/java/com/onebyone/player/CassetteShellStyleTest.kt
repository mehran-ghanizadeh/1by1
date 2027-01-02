package com.onebyone.player

import com.onebyone.player.ui.cassette.CassetteShellStyle
import com.onebyone.player.ui.cassette.CassetteShellVariants
import com.onebyone.player.ui.cassette.CassetteModel
import com.onebyone.player.ui.cassette.CassettePalette
import com.onebyone.player.ui.cassette.CassetteStyle
import com.onebyone.player.ui.cassette.CassetteVector
import com.onebyone.player.ui.cassette.CRect
import com.onebyone.player.ui.cassette.TrackColorHash
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import kotlin.math.abs

class CassetteShellStyleTest {
    private fun findSource(rel: String): String {
        var dir: File? = File(System.getProperty("user.dir") ?: ".").absoluteFile
        while (dir != null) {
            for (base in listOf("src/main/java/com/onebyone/player/", "app/src/main/java/com/onebyone/player/")) {
                val f = File(dir, base + rel)
                if (f.isFile) return f.readText()
            }
            dir = dir.parentFile
        }
        throw AssertionError("source not found: " + rel)
    }

    private val hashes: List<ULong> = (0 until 8000).map { TrackColorHash.trackColorHash("song_$it.mp3") }

    @Test
    fun eightShellStylesInDeclaredOrder() {
        assertEquals(
            listOf("CLASSIC", "CLEAR_SMOKE", "GOLD_REEL", "SVEMA_VINTAGE", "TRICOLOR_C60", "CHROME_CHEVRON", "OVAL_WINDOW", "METAL_SUNBURST"),
            CassetteShellStyle.entries.map { it.name },
        )
        assertEquals(8, CassetteShellStyle.COUNT)
        assertEquals(CassetteShellStyle.CLASSIC, CassetteShellStyle.fromHash(null))
        assertEquals(CassetteShellStyle.CLASSIC, CassetteStyle(null).shellStyle)
    }

    @Test
    fun shellStyleIsDeterministicAndUsesWindowsRemix() {
        for (h in hashes) {
            val a = CassetteStyle(h).shellStyle
            val b = CassetteStyle(h).shellStyle
            assertEquals(a, b)
            val mixed = TrackColorHash.splitMix64(h xor 0xD1B54A32D192ED03uL)
            assertEquals(CassetteShellStyle.entries[((mixed shr 32) % 8UL).toInt()], a)
        }
        // Unsigned behaviour for hashes with the sign bit set.
        val big = (-1L).toULong()
        val bigMixed = TrackColorHash.splitMix64(big xor 0xD1B54A32D192ED03uL)
        assertEquals(CassetteShellStyle.entries[((bigMixed shr 32) % 8UL).toInt()], CassetteShellStyle.fromHash(big))
    }

    @Test
    fun everyStyleAppearsAndIsRoughlyUniform() {
        val counts = IntArray(8)
        for (h in hashes) counts[CassetteShellStyle.fromHash(h).ordinal]++
        val expected = hashes.size / 8.0
        for (c in counts) {
            assertTrue("style missing", c > 0)
            assertTrue("style distribution skewed: " + counts.toList(), abs(c - expected) < expected * 0.25)
        }
    }

    @Test
    fun modelChoiceIsIndependentOfColours() {
        // For each shell colour, every model must occur; likewise across label hue slots.
        val byShell = Array(CassettePalette.SHELL_COUNT) { BooleanArray(8) }
        val byHue = Array(CassettePalette.LABEL_HUE_COUNT) { BooleanArray(8) }
        for (h in hashes) {
            val m = CassetteShellStyle.fromHash(h).ordinal
            byShell[CassettePalette.shellIndex(h)][m] = true
            byHue[CassettePalette.labelHueIndex(h)][m] = true
        }
        for (row in byShell) assertTrue("model correlated with shell colour", row.count { it } >= 6)
        for (row in byHue) assertTrue("model correlated with label hue", row.count { it } >= 6)
        // The model comes from a re-mixed copy of the hash, so it is not tied to the raw colour bits.
        val modelsByShell = HashMap<Int, HashSet<Int>>()
        for (h in hashes) modelsByShell.getOrPut(CassettePalette.shellIndex(h)) { HashSet() }.add(CassetteShellStyle.fromHash(h).ordinal)
        assertTrue(modelsByShell.values.all { it.size >= 6 })
    }

    @Test
    fun hollowReelCutoutsPreservedOnEveryStyle() {
        val variants = findSource("ui/cassette/CassetteShellVariants.kt")
        // Reel spindle holes are clipped out of the shell + shadow for all non-classic models.
        assertTrue(variants.contains("canvas.clipOutPath(openings)"))
        assertTrue(variants.contains("private val reelHolesPath"))
        assertTrue(variants.contains("addCircle(LX, LY, CassetteVector.REEL_HOLE_R, Path.Direction.CW)"))
        assertTrue(variants.contains("addCircle(RX, RY, CassetteVector.REEL_HOLE_R, Path.Direction.CW)"))
        // Tape drawn in the windows never reaches the reel holes.
        assertTrue(variants.contains("canvas.clipOutPath(reelHolesPath)"))
        // Hubs are the classic hollow reels.
        assertTrue(variants.contains("CassetteVector.drawReelForStyle(canvas, CassetteModel.REEL_LEFT, angleDeg.left)"))
        // Every openings path is built from the reel holes.
        for (name in listOf("classicOpenings", "svemaOpenings", "metalOpenings", "ovalOpenings")) {
            assertTrue(name, variants.contains("private val $name: Path by lazy { openings("))
        }
        // GOLD_REEL punches only the spindle holes (no circular windows, no centre window).
        assertTrue(variants.contains("private val goldOpenings: Path by lazy { Path(reelHolesPath) }"))
        val vector = findSource("ui/cassette/CassetteVector.kt")
        assertTrue(vector.contains("canvas.clipOutPath(openingsPath)"))
        assertTrue(vector.contains("if (style.shellStyle != CassetteShellStyle.CLASSIC)"))
        // Shared silhouette: variants draw the classic outer shell path.
        assertTrue(variants.contains("private val shellPath: Path get() = CassetteVector.outerShellPath"))
        assertTrue(variants.contains("canvas.drawPath(CassetteVector.trapezoidPath, stroke)"))
    }

    @Test
    fun variantsUseOnlyCachedGeometryAndNoRasterAssets() {
        val variants = findSource("ui/cassette/CassetteShellVariants.kt")
        assertFalse(variants.contains("Bitmap"))
        assertFalse(variants.contains("R.drawable"))
        // No Path allocations inside draw functions: every Path() is a cached lazy property.
        val body = variants.substring(variants.indexOf("fun draw(canvas: Canvas, style: CassetteStyle"))
        assertFalse(body.contains("Path()"))
    }

    @Test
    fun everyModelWritesItsLabelTextOnTheTopLabel() {
        val full = CRect(0f, 0f, CassetteModel.SRC_W, CassetteModel.SRC_H)
        for (style in CassetteShellStyle.entries) {
            for (line in 0..1) {
                val top = CassetteModel.labelLineRect(full, line)
                val r = CassetteModel.labelLineRect(full, line, style)
                assertEquals(style.name, top.y + CassetteModel.LABEL_TEXT_DY, r.y, 1e-3f)
                assertEquals(style.name, top.y + CassetteModel.LABEL_TEXT_DY, CassetteModel.labelLineRectFor(full, line, true, style).y, 1e-3f)
                // Windows LABEL_LINE_Y: line 1 ends at 178, inside the top writing band (ends ~194).
                assertTrue(style.name + " line " + line, r.bottom <= 186f)
            }
            assertEquals(style.name, CassetteModel.labelCoverRect(full), CassetteModel.labelCoverRect(full, style))
        }
    }

    /** Label fills / stripes / badges of each Android model, source px (x0, y0, x1, y1), mirroring the drawing code.
     *  Every non-classic model now paints inside the shared traced label outline (68..912 x 66..432), like Windows. */
    private fun labelRegions(style: CassetteShellStyle): List<FloatArray> {
        val outline = floatArrayOf(68f, 66f, 912f, 432f)
        return when (style) {
            CassetteShellStyle.SVEMA_VINTAGE -> listOf(outline, floatArrayOf(812f, 391f, 880f, 417f))
            CassetteShellStyle.TRICOLOR_C60 -> listOf(outline, floatArrayOf(92f, 372f, 146f, 424f))
            else -> listOf(outline)
        }
    }

    /** True when the axis-aligned rect overlaps the bottom trapezoid, including its 10 px border (5 px outside the path). */
    private fun overlapsTrapezoid(r: FloatArray): Boolean {
        val border = 5f
        val top = CassetteVector.TRAP_TOP_Y - border
        val bot = CassetteVector.TRAP_BOT_Y + border
        if (r[3] <= top || r[1] >= bot) return false
        // Widest horizontal extent of the trapezoid within the vertical overlap (it widens downwards).
        val yLow = minOf(r[3], bot)
        val (tl, tr) = CassetteVector.trapezoidEdges(yLow)
        return r[0] < tr + border && r[2] > tl - border
    }

    @Test
    fun noLabelFillStripeBadgeOrTextOverlapsTheBottomTrapezoid() {
        val full = CRect(0f, 0f, CassetteModel.SRC_W, CassetteModel.SRC_H)
        val variants = findSource("ui/cassette/CassetteShellVariants.kt")
        // The drawing code still uses the rectangles mirrored above.
        // Labels use the shared traced label outline (same cubic path as Windows), not Android-only plates.
        assertTrue(variants.contains("private val labelPath: Path by lazy"))
        assertTrue(variants.contains("cubicTo(680.0f, 431.5f, 300.0f, 433.0f, 122.0f, 431.5f)"))
        assertTrue(variants.contains("svemaSticker: Path by lazy { roundRect(846f - 34f, 404f - 13f, 846f + 34f, 404f + 13f, 2f) }"))
        for (old in listOf("topStripSlim", "topStripClear", "svemaLabel:", "tricolorLabel", "ovalLabel", "chromeLabel")) {
            assertFalse(old, variants.contains(old))
        }
        assertTrue(findSource("ui/cassette/CassetteVector.kt").contains("const val LABEL_B = 432f"))
        for (style in CassetteShellStyle.entries) {
            for (region in labelRegions(style)) {
                assertFalse(style.name + " label region " + region.joinToString(), overlapsTrapezoid(region))
                assertTrue(style.name + " label bottom " + region[3], region[3] <= CassetteVector.TRAP_TOP_Y - 5f - 8f)
            }
            for (hasCover in listOf(false, true)) {
                for (line in 0..1) {
                    val t = CassetteModel.labelLineRectFor(full, line, hasCover, style)
                    assertFalse(style.name + " text line " + line, overlapsTrapezoid(floatArrayOf(t.x, t.y, t.right, t.bottom)))
                }
                val c = CassetteModel.labelCoverRect(full, style)
                assertFalse(style.name + " cover", overlapsTrapezoid(floatArrayOf(c.x, c.y, c.right, c.bottom)))
            }
        }
        // Sanity: the old METAL_SUNBURST bottom strip (64,470)-(914,592) is detected as overlapping.
        assertTrue(overlapsTrapezoid(floatArrayOf(64f, 470f, 914f, 592f)))
    }

    @Test
    fun notificationAndComposeLabelsFollowTheModel() {
        val notif = findSource("ui/cassette/CassetteNotificationArt.kt")
        assertTrue(notif.contains("CassetteVector.draw(canvas, cassetteStyle, progress, ReelAngles.ZERO, true)"))
        assertTrue(notif.contains("cassetteStyle.shellStyle"))
        assertTrue(notif.contains("CassetteShellVariants.labelInkRgb(cassetteStyle)"))
        val view = findSource("ui/cassette/CassetteView.kt")
        assertTrue(view.contains("res.shellStyle"))
        assertTrue(view.contains("CassetteShellVariants.labelInkRgb(res)"))
        // No manual shell-model picker in Settings: the single Cassette option covers all models.
        val settings = findSource("ui/components/SettingsSheet.kt")
        for (s in CassetteShellStyle.entries) assertFalse(settings.contains(s.name))
        assertEquals(CassetteVector.REEL_HOLE_R > CassetteModel.REEL_DISK_R, true)
    }

    @Test
    fun goldReelTapeIsClampedInsideGoldFlangeAndDrawnBehindOpenCutouts() {
        val src0 = findSource("ui/cassette/CassetteShellVariants.kt")
        // Full natural spool radius (may extend beyond the gold flange), capped at 170 like Windows.
        assertTrue(src0.contains("const val GOLD_TAPE_R_MAX = 170f"))
        assertTrue(src0.contains("classicRadius.coerceIn(GOLD_TAPE_R_MIN, GOLD_TAPE_R_MAX)"))
        assertTrue(src0.contains("goldTapeShader"))
        val src = findSource("ui/cassette/CassetteShellVariants.kt")
        // Tape behind the flange, flange in front, cutouts subtracted (open), no black fill in cutouts.
        assertTrue(src.indexOf("drawGoldTape(canvas, progress)") < src.indexOf("drawGoldSpool(canvas, LX, LY, angleDeg.left)"))
        assertTrue(src.contains("op(disk, cuts, Path.Op.DIFFERENCE)"))
        assertTrue(src.contains("canvas.drawPath(goldFlangePath, fill)"))
        assertFalse(src.contains("Color.rgb(34, 32, 36)"))
        // No large translucent tape packs and no centre window on GOLD_REEL.
        assertTrue(src.contains("if (model == CassetteShellStyle.CLEAR_SMOKE) {"))
        assertFalse(src.contains("if (model == CassetteShellStyle.CLEAR_SMOKE || model == CassetteShellStyle.GOLD_REEL) {"))
    }

    @Test
    fun tapeWindingDirectionMatchesWindowsBuild() {
        // Both platforms intentionally wind the same way (left roll small at 0, full at 1), so Android
        // stays identical to Windows. GOLD_REEL uses the same direction.
        val (l0, r0) = CassetteModel.spoolRadii(0f)
        val (l1, r1) = CassetteModel.spoolRadii(1f)
        // Left supply reel starts FULL at progress 0 and winds onto the right reel.
        assertTrue(l0 > r0 && l1 < r1)
        // GOLD_REEL maps the classic radii monotonically, so it keeps the same direction.
        val src = findSource("ui/cassette/CassetteShellVariants.kt")
        assertTrue(src.contains("val (l, r) = CassetteModel.spoolRadii(progress)"))
        assertTrue(src.contains("return goldTapeRadius(l) to goldTapeRadius(r)"))
    }

    @Test
    fun chromeChevronHasSlimTopStripAndGunmetalBody() {
        val src = findSource("ui/cassette/CassetteShellVariants.kt")
        val chrome = src.substring(src.indexOf("private fun drawChrome"), src.indexOf("// ---- 6. OVAL_WINDOW"))
        assertTrue(chrome.contains("labelBand(canvas, 64f, 186f, labelBackgroundRgb(style))"))
        assertFalse(chrome.contains("Darker recessed title panel"))
        assertFalse("no CHROME II lettering (Windows omits decorative bitmap text)", chrome.contains("CHROME II"))
    }

    @Test
    fun chromeChevronTrapezoidUsesShellBorderAndRecessedGroove() {
        val src = findSource("ui/cassette/CassetteShellVariants.kt")
        val chrome = src.substring(src.indexOf("private fun drawChrome"), src.indexOf("// ---- 6. OVAL_WINDOW"))
        assertFalse("chunky gold chevron removed", chrome.contains("chevronOuter"))
        assertFalse("no gold outline on the trapezoid", chrome.contains("trapezoidPath"))
        // Shared hardware draws the trapezoid border in the dark shell-derived border colour.
        assertTrue(src.contains("shade(shell, 0.30f).let { intArrayOf(minOf(it[0], 40), minOf(it[1], 40), minOf(it[2], 40)) }"))
        assertFalse("gold bar removed", chrome.contains("Color.rgb(255, 242, 200)"))
        assertTrue("dark recessed top line in shell border tone", chrome.contains("fill.color = argb(shade(body, 0.42f))\n        canvas.drawRect(118f, 404.25f, 860f, 406.55f, fill)"))
        assertTrue("lighter catchlight bottom line", chrome.contains("fill.color = argb(tint(body, 0.22f))\n        canvas.drawRect(118f, 406.8f, 860f, 408.8f, fill)"))
    }

    @Test
    fun newShellsShareClassic3DMoldedRim() {
        val variants = findSource("ui/cassette/CassetteShellVariants.kt")
        // Palette-adapted dark-tinted outer stroke, same shade factor as CLASSIC's shellBorderRgb.
        assertTrue(variants.contains("else argb(CassetteVector.shade(body, 0.42f))"))
        assertFalse("flat uniform border removed", variants.contains("stroke.color = argb(outerBorderRgb(model))"))
        // Inner top-left catchlight identical to CLASSIC.
        assertTrue(variants.contains("else argb(CassetteVector.tint(body, 0.22f), 224)"))
        assertTrue(variants.contains("canvas.drawPath(CassetteVector.topBevelPath, stroke)"))
        // Bottom-right shadow bevel step.
        assertTrue(variants.contains("canvas.drawPath(bottomRightBevelPath, stroke)"))
        val classic = findSource("ui/cassette/CassetteVector.kt")
        assertTrue("CLASSIC keeps its authentic rim", classic.contains("stroke.color = argb(border)") && classic.contains("val border = shellBorderRgb(shellIndex)"))
        assertFalse(classic.contains("outerBorderRgb"))
        assertTrue(classic.contains("argb(tint(base, 0.22f), 224)"))
    }

    @Test
    fun bottomTrapezoidHas3DTopLeftCatchlightOnNewShells() {
        val variants = findSource("ui/cassette/CassetteShellVariants.kt")
        assertTrue(variants.contains("canvas.drawPath(CassetteVector.trapezoidInnerHighlightPath, stroke)"))
        assertTrue(variants.contains("stroke.color = if (lightShell) argb(intArrayOf(236, 230, 214), 148) else argb(tint(body, 0.36f), 148)"))
        assertFalse("metal no longer paints a label strip over the trapezoid", variants.contains("metalBottomStrip"))
    }

    @Test
    fun labelTextLinesAreShiftedSlightlyDownAndStayInsideStrips() {
        val full = CRect(0f, 0f, CassetteModel.SRC_W, CassetteModel.SRC_H)
        for (style in CassetteShellStyle.entries) {
            for (line in 0..1) {
                val base = CassetteModel.labelLineRect(full, line)
                val r = CassetteModel.labelLineRectFor(full, line, false, style)
                run {
                    assertEquals(base.y + CassetteModel.LABEL_TEXT_DY, r.y, 1e-3f)
                    // Top writing bands end at 186..214 depending on the model; line 1 ends at 178 (Windows).
                    assertTrue(style.name + " line " + line + " bottom " + r.bottom, r.bottom <= 186f)
                }
            }
        }
    }

    @Test
    fun goldReelTapeAndFlangesStayBehindTopLabelStrip() {
        val src = findSource("ui/cassette/CassetteShellVariants.kt")
        assertTrue(src.contains("const val GOLD_WINDOW_TOP = 196f"))
        // Both the tape pack and the gold flanges are clipped to the smoky window below the label strip.
        val tapeCall = src.indexOf("drawGoldTape(canvas, progress)")
        val tapeClip = src.lastIndexOf("canvas.clipPath(goldWindowClip)", tapeCall)
        assertTrue(tapeClip in 1 until tapeCall)
        val flangeCall = src.indexOf("drawGoldSpool(canvas, LX, LY, angleDeg.left)")
        val flangeClip = src.lastIndexOf("canvas.clipPath(goldWindowClip)", flangeCall)
        assertTrue(flangeClip in 1 until flangeCall)
        // Label strip bottom (194) is above the clip top (196), as on Windows.
        assertTrue(src.contains("labelBand(canvas, 0f, 194f, labelBackgroundRgb(style))"))
        // Left reel full at start: its pack extends outside the gold flange (108).
        val (l0, _) = CassetteModel.spoolRadii(0f)
        assertTrue(l0 > CassetteShellVariants.GOLD_SPOOL_R)
    }

    @Test
    fun allSevenNewStylesUseTheWindowsBodyColourFormulas() {
        val src = findSource("ui/cassette/CassetteShellVariants.kt")
        val body = src.substring(src.indexOf("fun bodyRgb("), src.indexOf("fun labelBackgroundRgb"))
        // Exact Windows cassette_models.rs body formulas.
        for (line in listOf(
            "CassetteShellStyle.CLEAR_SMOKE -> mix(shade(shell, 0.78f), tint(shell, 0.10f), 0.22f)",
            "CassetteShellStyle.GOLD_REEL -> mix(shade(shell, 0.70f), tint(shell, 0.06f), 0.28f)",
            "CassetteShellStyle.SVEMA_VINTAGE -> mix(shade(shell, 0.72f), shell, 0.42f)",
            "CassetteShellStyle.CHROME_CHEVRON -> mix(shade(shell, 0.58f), tint(shell, 0.10f), 0.18f)",
            "CassetteShellStyle.OVAL_WINDOW -> mix(shade(shell, 0.66f), tint(shell, 0.14f), 0.24f)",
            "CassetteShellStyle.METAL_SUNBURST -> mix(intArrayOf(12, 12, 14), shade(shell, 0.58f), 0.62f)",
            "if (CassetteVector.luminance(shell) > 175f) mix(intArrayOf(214, 210, 198), shell, 0.62f)",
        )) assertTrue(line, body.contains(line))
    }

    @Test
    fun hubColoursAreDeterministicAndAllEightReachable() {
        val vector = findSource("ui/cassette/CassetteVector.kt")
        assertTrue(vector.contains("TrackColorHash.splitMix64(hash xor 0xA5C391E74B206D11uL) shr 40"))
        assertTrue(vector.contains("if (hash == null) HUB_PALETTE[0]"))
        for (c in listOf("242, 241, 229", "245, 233, 200", "124, 203, 255", "255, 216, 77", "255, 148, 66", "255, 92, 92", "102, 224, 122", "199, 155, 255")) {
            assertTrue(c, vector.contains("intArrayOf($c)"))
        }
        val seen = HashSet<Int>()
        for (i in 0 until 4096) {
            val h = (i.toULong() * 0x9E3779B97F4A7C15uL)
            val a = CassetteVector.hubIndex(h)
            val b = CassetteVector.hubIndex(h)
            assertEquals(a, b)
            assertTrue(a in 0..7)
            seen.add(a)
        }
        assertEquals(8, seen.size)
        assertTrue(vector.contains("fill.color = argb(currentHubRgb)"))
        val variants = findSource("ui/cassette/CassetteShellVariants.kt")
        assertTrue(variants.contains("CassetteVector.currentHubRgb = CassetteVector.hubRgb(style.hash)"))
    }

    @Test
    fun ovalWindowIsSmoothCapsuleStadium() {
        val src = findSource("ui/cassette/CassetteShellVariants.kt")
        val win = src.substring(src.indexOf("private val ovalWindow"), src.indexOf("private val ovalOpenings"))
        assertTrue(src.contains("const val CAPSULE_R = 76f"))
        assertTrue(win.contains("capsule(0f)"))
        assertFalse("pointed almond removed", win.contains("cubicTo"))
        // Semicircular ends centred on the reels, radius 76 (Windows CAPSULE_R).
        assertEquals(76f, CassetteShellVariants.CAPSULE_R, 0f)
        val cy = (CassetteModel.REEL_LEFT.second + CassetteModel.REEL_RIGHT.second) * 0.5f
        assertTrue("top edge stays below the top label strip", cy - 76f > 196f)
    }

    @Test
    fun tricolorHasThickAccentRingsAroundReelsAndSvemaDoesNot() {
        val src = findSource("ui/cassette/CassetteShellVariants.kt")
        val sv = src.substring(src.indexOf("private fun drawSvema"), src.indexOf("// ---- 4. TRICOLOR_C60"))
        val tri = src.substring(src.indexOf("private fun drawTricolor"), src.indexOf("// ---- 5. CHROME_CHEVRON"))
        assertFalse("SvemaVintage is back to its clean design without reel accent rings", sv.contains("REEL_RING"))
        assertFalse(src.contains("SVEMA_REEL_RING"))
        assertTrue(src.contains("private const val TRICOLOR_REEL_RING_W = 12f"))
        assertTrue(src.contains("private const val TRICOLOR_REEL_RING_R = 60.5f"))
        // Rings use the exact colour of the upper stripe under the TricolorC60 label.
        assertTrue(tri.contains("mix(intArrayOf(240, 200, 40), hsv(CassettePalette.labelHue(h), 0.78f, 0.94f), 0.74f)"))
        assertTrue(tri.contains("labelBand(canvas, 190f, 199f, yellow)"))
        assertTrue(tri.contains("stroke.color = argb(yellow)\n        stroke.strokeWidth = TRICOLOR_REEL_RING_W"))
        assertTrue(tri.contains("canvas.drawCircle(LX, LY, TRICOLOR_REEL_RING_R, stroke)"))
        assertTrue(tri.contains("canvas.drawCircle(RX, RY, TRICOLOR_REEL_RING_R, stroke)"))
        // Rings sit on the cream label, which covers the whole label outline (Windows layout).
        assertTrue(tri.indexOf("labelBand(canvas, 0f, 640f, intArrayOf(246, 243, 232))") < tri.indexOf("TRICOLOR_REEL_RING_W"))
        // Badge is at the lower-left of the label, as on Windows.
        assertTrue(tri.contains("RectF(92f, 372f, 146f, 424f)"))
        val thickness = 12f
        val inner = 60.5f - thickness / 2f
        val outer = 60.5f + thickness / 2f
        assertTrue("ring sits outside the punched reel disk", inner >= 52.5f)
        // Centre window outline: cavity edges 366.5 / 611.5, expanded by 2, 6-wide stroke.
        val windowLeft = 366.5f - 2f - 3f
        val windowRight = 611.5f + 2f + 3f
        assertTrue("left ring clears the centre window", CassetteModel.REEL_LEFT.first + outer < windowLeft)
        assertTrue("right ring clears the centre window", CassetteModel.REEL_RIGHT.first - outer > windowRight)
    }
}
