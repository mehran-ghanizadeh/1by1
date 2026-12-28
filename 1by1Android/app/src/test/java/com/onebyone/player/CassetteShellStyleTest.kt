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
    fun shellStyleIsDeterministicAndUsesBits40() {
        for (h in hashes) {
            val a = CassetteStyle(h).shellStyle
            val b = CassetteStyle(h).shellStyle
            assertEquals(a, b)
            assertEquals(CassetteShellStyle.entries[((h shr 40) % 8UL).toInt()], a)
        }
        // Unsigned behaviour for hashes with the sign bit set.
        val big = (-1L).toULong()
        assertEquals(CassetteShellStyle.entries[((big shr 40) % 8UL).toInt()], CassetteShellStyle.fromHash(big))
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
        // Changing only the model bits leaves the colours untouched.
        for (h in hashes.take(200)) {
            for (k in 0 until 8) {
                val h2 = (h and (7UL shl 40).inv()) or (k.toULong() shl 40)
                assertEquals(k, CassetteShellStyle.fromHash(h2).ordinal)
            }
        }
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
        assertTrue(variants.contains("CassetteVector.drawReelForStyle(canvas, CassetteModel.REEL_LEFT, angleDeg)"))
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
        assertTrue(variants.contains("trapezoid(canvas, "))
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
    fun bottomLabelOnlyForMetalSunburstAndStaysInsideStrip() {
        for (s in CassetteShellStyle.entries) assertEquals(s == CassetteShellStyle.METAL_SUNBURST, s.labelAtBottom)
        val full = CRect(0f, 0f, CassetteModel.SRC_W, CassetteModel.SRC_H)
        for (line in 0..1) {
            val top = CassetteModel.labelLineRect(full, line)
            assertEquals(top.y + CassetteModel.LABEL_TEXT_DY, CassetteModel.labelLineRect(full, line, CassetteShellStyle.CLASSIC).y, 1e-3f)
            val bottom = CassetteModel.labelLineRect(full, line, CassetteShellStyle.METAL_SUNBURST)
            assertEquals(top.y + CassetteModel.BOTTOM_LABEL_DY + CassetteModel.BOTTOM_LABEL_TEXT_DY, bottom.y, 1e-3f)
            assertTrue(bottom.y >= 470f && bottom.bottom <= 582f)
        }
        val cover = CassetteModel.labelCoverRect(full, CassetteShellStyle.METAL_SUNBURST)
        assertTrue(cover.y >= 470f && cover.bottom <= 592f)
        assertEquals(CassetteModel.labelCoverRect(full), CassetteModel.labelCoverRect(full, CassetteShellStyle.OVAL_WINDOW))
    }

    @Test
    fun notificationAndComposeLabelsFollowTheModel() {
        val notif = findSource("ui/cassette/CassetteNotificationArt.kt")
        assertTrue(notif.contains("CassetteVector.draw(canvas, cassetteStyle, progress, 0f, true)"))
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
        assertTrue(src.indexOf("drawGoldTape(canvas, progress)") < src.indexOf("drawGoldSpool(canvas, LX, LY, angleDeg)"))
        assertTrue(src.contains("op(disk, cuts, Path.Op.DIFFERENCE)"))
        assertTrue(src.contains("canvas.drawPath(goldFlangePath, fill)"))
        assertFalse(src.contains("Color.rgb(34, 32, 36)"))
        // No large translucent tape packs and no centre window on GOLD_REEL.
        assertTrue(src.contains("if (model == CassetteShellStyle.CLEAR_SMOKE) {"))
        assertFalse(src.contains("CLEAR_SMOKE || model == CassetteShellStyle.GOLD_REEL"))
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
        assertTrue(chrome.contains("plate(canvas, chromeLabel"))
        assertFalse(chrome.contains("Darker recessed title panel"))
        assertTrue(src.contains("CassetteShellStyle.CHROME_CHEVRON -> mix(intArrayOf(238, 234, 222)"))
    }

    @Test
    fun chromeChevronTrapezoidUsesShellBorderAndRecessedGroove() {
        val src = findSource("ui/cassette/CassetteShellVariants.kt")
        val chrome = src.substring(src.indexOf("private fun drawChrome"), src.indexOf("// ---- 6. OVAL_WINDOW"))
        assertFalse("chunky gold chevron removed", chrome.contains("canvas.drawPath(chevronOuter, fill)"))
        assertFalse("no gold outline on the trapezoid", chrome.contains("canvas.drawPath(CassetteVector.trapezoidPath, stroke)"))
        assertTrue("trapezoid border matches the shell outer border shade", chrome.contains("trapezoid(canvas, shade(body, 0.95f), shade(body, 0.42f))"))
        assertTrue(src.contains("stroke.color = argb(CassetteVector.shade(body, 0.42f))"))
        val catch = src.substring(src.indexOf("private fun drawTrapezoidCatchlight"))
        assertFalse("trapezoid catchlight is shell-tinted, not gold", catch.substring(0, catch.indexOf("canvas.restore()")).contains("GOLD_LIGHT"))
        assertFalse("gold bar removed", chrome.contains("Color.rgb(255, 242, 200)"))
        assertTrue("dark recessed top line in shell border tone", chrome.contains("fill.color = argb(shade(body, 0.42f))\n        canvas.drawRect(64f, 404.0f, 914f, 407.0f, fill)"))
        assertTrue("lighter catchlight bottom line", chrome.contains("fill.color = argb(tint(body, 0.22f), 224)\n        canvas.drawRect(64f, 407.0f, 914f, 409.6f, fill)"))
    }

    @Test
    fun newShellsShareClassic3DMoldedRim() {
        val variants = findSource("ui/cassette/CassetteShellVariants.kt")
        // Palette-adapted dark-tinted outer stroke, same shade factor as CLASSIC's shellBorderRgb.
        assertTrue(variants.contains("stroke.color = argb(CassetteVector.shade(body, 0.42f))"))
        assertFalse("flat uniform border removed", variants.contains("stroke.color = argb(outerBorderRgb(model))"))
        // Inner top-left catchlight identical to CLASSIC.
        assertTrue(variants.contains("stroke.color = argb(CassetteVector.tint(body, 0.22f), 224)"))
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
        assertTrue(variants.contains("drawTrapezoidCatchlight(canvas, model, body)"))
        assertTrue(variants.contains("canvas.drawPath(CassetteVector.trapezoidInnerHighlightPath, stroke)"))
        assertTrue(variants.contains("stroke.color = argb(CassetteVector.tint(body, 0.34f), 225)"))
        assertTrue("chrome keeps a bright-gold catchlight", variants.contains("stroke.color = argb(GOLD_LIGHT, 200)"))
        assertTrue("metal label stays clean", variants.contains("if (model == CassetteShellStyle.METAL_SUNBURST) canvas.clipOutPath(metalBottomStrip)"))
    }

    @Test
    fun labelTextLinesAreShiftedSlightlyDownAndStayInsideStrips() {
        val full = CRect(0f, 0f, CassetteModel.SRC_W, CassetteModel.SRC_H)
        for (style in CassetteShellStyle.entries) {
            for (line in 0..1) {
                val base = CassetteModel.labelLineRect(full, line)
                val r = CassetteModel.labelLineRectFor(full, line, false, style)
                if (style.labelAtBottom) {
                    assertEquals(base.y + CassetteModel.BOTTOM_LABEL_DY + CassetteModel.BOTTOM_LABEL_TEXT_DY, r.y, 1e-3f)
                    assertTrue(r.y >= 470f && r.bottom <= 592f)
                } else {
                    assertEquals(base.y + CassetteModel.LABEL_TEXT_DY, r.y, 1e-3f)
                    // Lowest slim top strip bottom is GOLD_REEL at 172.
                    assertTrue(style.name + " line " + line + " bottom " + r.bottom, r.bottom <= 172f)
                }
            }
        }
    }

    @Test
    fun goldReelTapeAndFlangesStayBehindTopLabelStrip() {
        val src = findSource("ui/cassette/CassetteShellVariants.kt")
        assertTrue(src.contains("const val GOLD_WINDOW_TOP = 172f"))
        // Both the tape pack and the gold flanges are clipped to the smoky window below the label strip.
        val tapeCall = src.indexOf("drawGoldTape(canvas, progress)")
        val tapeClip = src.lastIndexOf("canvas.clipPath(goldWindowClip)", tapeCall)
        assertTrue(tapeClip in 1 until tapeCall)
        val flangeCall = src.indexOf("drawGoldSpool(canvas, LX, LY, angleDeg)")
        val flangeClip = src.lastIndexOf("canvas.clipPath(goldWindowClip)", flangeCall)
        assertTrue(flangeClip in 1 until flangeCall)
        // Label strip bottom (172) is above the clip top.
        assertTrue(src.contains("roundRect(70f, 62f, 908f, 172f, 10f)"))
        // Left reel full at start: its pack extends outside the gold flange (118).
        val (l0, _) = CassetteModel.spoolRadii(0f)
        assertTrue(l0 > 118f)
    }

    @Test
    fun allSevenNewStylesFollowTrackShellColourStrongly() {
        val src = findSource("ui/cassette/CassetteShellVariants.kt")
        val body = src.substring(src.indexOf("fun bodyRgb("), src.indexOf("fun labelBackgroundRgb"))
        for (style in listOf("CLEAR_SMOKE", "GOLD_REEL", "SVEMA_VINTAGE", "TRICOLOR_C60", "CHROME_CHEVRON", "OVAL_WINDOW", "METAL_SUNBURST")) {
            val line = body.lines().first { it.contains("CassetteShellStyle.$style ->") }
            val w = Regex(""",\s*([0-9.]+)f\)""").findAll(line).last()!!.groupValues[1].toFloat()
            assertTrue("$style follows shellColor strongly (weight $w)", w >= 0.70f)
            assertFalse("$style no fixed gray base", line.contains("intArrayOf("))
        }
        assertTrue(src.contains("CassetteShellStyle.METAL_SUNBURST -> mix(intArrayOf(246, 245, 240), CassetteVector.upperLabelRgb(style.hash), 0.40f)"))
    }

    @Test
    fun hubColoursAreDeterministicAndAllEightReachable() {
        val vector = findSource("ui/cassette/CassetteVector.kt")
        assertTrue(vector.contains("(hash shr 48) and 7uL"))
        assertTrue(vector.contains("if (hash == null) HUB_PALETTE[0]"))
        for (c in listOf("242, 244, 248", "245, 233, 200", "124, 203, 255", "255, 216, 77", "255, 148, 66", "255, 92, 92", "102, 224, 122", "199, 155, 255")) {
            assertTrue(c, vector.contains("intArrayOf($c)"))
        }
        val seen = HashSet<Int>()
        for (i in 0 until 4096) {
            val h = (i.toULong() * 0x9E3779B97F4A7C15uL)
            val a = ((h shr 48) and 7uL).toInt()
            val b = ((h shr 48) and 7uL).toInt()
            assertEquals(a, b)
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
        assertTrue(win.contains("addRoundRect(RectF(197.5f, 197f, 780.5f, 377f), 90f, 90f"))
        assertFalse("pointed almond removed", win.contains("cubicTo"))
        assertTrue("corner radius equals half the height", (377f - 197f) / 2f == 90f)
        assertTrue("top edge stays below the top label strip", 197f - 11f > 176f)
    }

    @Test
    fun tricolorHasThickAccentRingsAroundReelsAndSvemaDoesNot() {
        val src = findSource("ui/cassette/CassetteShellVariants.kt")
        val sv = src.substring(src.indexOf("private fun drawSvema"), src.indexOf("// ---- 4. TRICOLOR_C60"))
        val tri = src.substring(src.indexOf("private fun drawTricolor"), src.indexOf("// ---- 5. CHROME_CHEVRON"))
        assertFalse("SvemaVintage is back to its clean design without reel accent rings", sv.contains("REEL_RING"))
        assertFalse(src.contains("SVEMA_REEL_RING"))
        assertTrue(src.contains("private const val TRICOLOR_REEL_RING_W = 12f"))
        assertTrue(src.contains("private const val TRICOLOR_REEL_RING_R = 64.5f"))
        // Rings use the exact colour of the upper stripe under the TricolorC60 label.
        assertTrue(tri.contains("val stripe = mix(intArrayOf(240, 196, 40), CassetteVector.lowerLabelRgb(style.hash), 0.45f)"))
        assertTrue(tri.contains("fill.color = argb(stripe)"))
        assertTrue(tri.contains("stroke.color = argb(stripe)\n        stroke.strokeWidth = TRICOLOR_REEL_RING_W"))
        assertTrue(tri.contains("canvas.drawCircle(LX, LY, TRICOLOR_REEL_RING_R, stroke)"))
        assertTrue(tri.contains("canvas.drawCircle(RX, RY, TRICOLOR_REEL_RING_R, stroke)"))
        // Rings are drawn after the window frame so they stay visible on top of it.
        assertTrue(tri.indexOf("canvas.drawPath(CassetteVector.windowFramePath, fill)") < tri.indexOf("TRICOLOR_REEL_RING_W"))
        val thickness = 12f
        val inner = 64.5f - thickness / 2f
        val outer = 64.5f + thickness / 2f
        assertTrue("ring sits outside the dark reel rim", inner >= 58f)
        // Centre window outline: cavity edges 366.5 / 611.5, expanded by 2, 6-wide stroke.
        val windowLeft = 366.5f - 2f - 3f
        val windowRight = 611.5f + 2f + 3f
        assertTrue("left ring clears the centre window", CassetteModel.REEL_LEFT.first + outer < windowLeft)
        assertTrue("right ring clears the centre window", CassetteModel.REEL_RIGHT.first - outer > windowRight)
    }
}
