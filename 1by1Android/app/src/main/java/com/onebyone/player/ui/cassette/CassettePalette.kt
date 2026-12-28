package com.onebyone.player.ui.cassette

/**
 * Shared cross-platform cassette colours derived from the track's 64-bit unsigned content hash.
 *
 * Identical formula and palettes on Windows (Rust) and Android, so the same audio file always gets
 * the same shell, label and magnetic-tape colours on both platforms. All index arithmetic uses
 * [ULong] so hashes with the sign bit set behave exactly like Rust `u64`.
 *
 * - shell:  `h % 32`            -> one of [SHELL_PALETTE] (32 colours)
 * - label:  `(h shr 8) % 36`    -> hue (36 hues, 10 degrees apart), shifted by the contrast guard
 *           `(h shr 16) % 4`    -> tone (saturation / value pair)  => 36 x 4 = 144 colourways
 * - tape:   `(h shr 24) % 10`   -> one of [TAPE_PALETTE] (10 classic tape colours)
 */
object CassettePalette {
    const val SHELL_COUNT = 32
    const val LABEL_HUE_COUNT = 36
    const val LABEL_TONE_COUNT = 4
    const val LABEL_COLORWAYS = LABEL_HUE_COUNT * LABEL_TONE_COUNT
    const val TAPE_COUNT = 10

    /** Default shell when no track colours are known: index 0, Slate. */
    const val DEFAULT_SHELL_INDEX = 0

    /** Default tape when no track colours are known: index 1, Classic Brown. */
    const val DEFAULT_TAPE_INDEX = 1

    /** 32 shell plastic colours (sRGB). */
    val SHELL_PALETTE: Array<IntArray> = arrayOf(
        intArrayOf(72, 65, 96),     // 0  Slate (default when no track)
        intArrayOf(52, 54, 62),     // 1  Charcoal
        intArrayOf(216, 208, 192),  // 2  Ivory
        intArrayOf(44, 72, 128),    // 3  Cobalt
        intArrayOf(112, 42, 54),    // 4  Burgundy
        intArrayOf(46, 86, 66),     // 5  Forest
        intArrayOf(132, 86, 42),    // 6  Amber
        intArrayOf(96, 98, 108),    // 7  Smoke
        intArrayOf(36, 52, 88),     // 8  Midnight Navy
        intArrayOf(54, 96, 118),    // 9  Petrol Blue
        intArrayOf(38, 92, 92),     // 10 Deep Teal
        intArrayOf(62, 104, 88),    // 11 Pine Sage
        intArrayOf(86, 98, 56),     // 12 Vintage Olive
        intArrayOf(108, 96, 68),    // 13 Warm Khaki
        intArrayOf(148, 98, 58),    // 14 Burnt Ochre
        intArrayOf(142, 68, 48),    // 15 Terracotta
        intArrayOf(128, 48, 44),    // 16 Oxblood
        intArrayOf(124, 58, 76),    // 17 Rosewood
        intArrayOf(92, 52, 86),     // 18 Deep Plum
        intArrayOf(68, 54, 108),    // 19 Royal Indigo
        intArrayOf(78, 92, 124),    // 20 Steel Blue
        intArrayOf(84, 108, 116),   // 21 Slate Cyan
        intArrayOf(70, 96, 74),     // 22 Moss Green
        intArrayOf(118, 74, 52),    // 23 Chestnut
        intArrayOf(88, 62, 48),     // 24 Espresso
        intArrayOf(116, 102, 94),   // 25 Warm Taupe
        intArrayOf(176, 168, 154),  // 26 Warm Sand
        intArrayOf(188, 192, 198),  // 27 Cool Silver-Gray
        intArrayOf(60, 68, 78),     // 28 Graphite Blue
        intArrayOf(98, 66, 92),     // 29 Dusty Aubergine
        intArrayOf(122, 88, 62),    // 30 Antique Bronze
        intArrayOf(50, 78, 98),     // 31 Ocean Slate
    )

    val SHELL_NAMES = listOf(
        "Slate", "Charcoal", "Ivory", "Cobalt", "Burgundy", "Forest", "Amber", "Smoke",
        "Midnight Navy", "Petrol Blue", "Deep Teal", "Pine Sage", "Vintage Olive", "Warm Khaki",
        "Burnt Ochre", "Terracotta", "Oxblood", "Rosewood", "Deep Plum", "Royal Indigo",
        "Steel Blue", "Slate Cyan", "Moss Green", "Chestnut", "Espresso", "Warm Taupe",
        "Warm Sand", "Cool Silver-Gray", "Graphite Blue", "Dusty Aubergine", "Antique Bronze", "Ocean Slate",
    )

    /** 10 classic magnetic-tape colours: (darkRgb, lightRgb) of the concentric tape-pack shading. */
    val TAPE_PALETTE: Array<Pair<IntArray, IntArray>> = arrayOf(
        intArrayOf(176, 158, 128) to intArrayOf(214, 198, 168), // 0 Cream
        intArrayOf(116, 72, 34) to intArrayOf(150, 102, 52),    // 1 Brown (default)
        intArrayOf(138, 104, 78) to intArrayOf(174, 138, 110),  // 2 Nescafe
        intArrayOf(28, 28, 34) to intArrayOf(52, 52, 62),       // 3 Black
        intArrayOf(104, 30, 42) to intArrayOf(138, 50, 64),     // 4 Burgundy
        intArrayOf(148, 78, 40) to intArrayOf(184, 108, 64),    // 5 Cinnamon
        intArrayOf(168, 76, 22) to intArrayOf(204, 106, 42),    // 6 Dark Orange
        intArrayOf(30, 46, 86) to intArrayOf(52, 72, 118),      // 7 Navy
        intArrayOf(68, 72, 80) to intArrayOf(98, 102, 112),     // 8 Dark Gray
        intArrayOf(46, 48, 54) to intArrayOf(72, 76, 84),       // 9 Charcoal
    )

    val TAPE_NAMES = listOf(
        "Cream", "Brown", "Nescafe", "Black", "Burgundy", "Cinnamon", "Dark Orange", "Navy", "Dark Gray", "Charcoal",
    )

    /** Label tones: (lowerS, lowerV, upperS, upperV). */
    private val LABEL_TONES = arrayOf(
        floatArrayOf(0.80f, 0.96f, 0.18f, 0.98f),
        floatArrayOf(0.68f, 0.90f, 0.22f, 0.97f),
        floatArrayOf(0.88f, 0.86f, 0.15f, 0.98f),
        floatArrayOf(0.56f, 0.94f, 0.24f, 0.97f),
    )

    /** Classic label colours when no track is loaded. */
    val DEFAULT_UPPER_LABEL = intArrayOf(249, 248, 226)
    val DEFAULT_LOWER_LABEL = intArrayOf(250, 149, 50)

    /** Contrast guard thresholds. */
    const val CONTRAST_MIN_SHELL_SATURATION = 0.20f
    const val CONTRAST_MIN_HUE_DISTANCE = 28f
    const val CONTRAST_HUE_SHIFT = 150f

    /** Shell palette index for [hash] (unsigned remainder, identical to Rust `h % 32`). */
    fun shellIndex(hash: ULong): Int = (hash % SHELL_COUNT.toULong()).toInt()

    /** Tape palette index for [hash]. */
    fun tapeIndex(hash: ULong): Int = ((hash shr 24) % TAPE_COUNT.toULong()).toInt()

    /** Label hue slot 0..35 for [hash] (before the contrast guard). */
    fun labelHueIndex(hash: ULong): Int = ((hash shr 8) % LABEL_HUE_COUNT.toULong()).toInt()

    /** Label tone slot 0..3 for [hash]. */
    fun labelToneIndex(hash: ULong): Int = ((hash shr 16) % LABEL_TONE_COUNT.toULong()).toInt()

    fun shellRgb(index: Int): IntArray = SHELL_PALETTE[index.coerceIn(0, SHELL_COUNT - 1)].copyOf()

    fun tapeColors(index: Int): Pair<IntArray, IntArray> {
        val (d, l) = TAPE_PALETTE[index.coerceIn(0, TAPE_COUNT - 1)]
        return d.copyOf() to l.copyOf()
    }

    /** Final label hue after the contrast guard against the chosen shell colour. */
    fun labelHue(hash: ULong): Float {
        val baseHue = labelHueIndex(hash) * 10f
        val shell = SHELL_PALETTE[shellIndex(hash)]
        val hsv = CassetteModel.rgbToHsv(shell[0], shell[1], shell[2])
        val sh = hsv[0]
        val ss = hsv[1]
        return if (ss > CONTRAST_MIN_SHELL_SATURATION && CassetteModel.hueDistance(baseHue, sh) < CONTRAST_MIN_HUE_DISTANCE) {
            (baseHue + CONTRAST_HUE_SHIFT) % 360f
        } else {
            baseHue
        }
    }

    /** Upper (cream writing strip) label colour; null hash = classic cream. */
    fun upperLabelRgb(hash: ULong?): IntArray {
        if (hash == null) return DEFAULT_UPPER_LABEL.copyOf()
        val t = LABEL_TONES[labelToneIndex(hash)]
        return CassetteModel.hsvToRgb(labelHue(hash), t[2], t[3])
    }

    /** Lower (accent band) label colour; null hash = classic orange. */
    fun lowerLabelRgb(hash: ULong?): IntArray {
        if (hash == null) return DEFAULT_LOWER_LABEL.copyOf()
        val t = LABEL_TONES[labelToneIndex(hash)]
        return CassetteModel.hsvToRgb(labelHue(hash), t[0], t[1])
    }
}

/**
 * Resolved cassette style shared by the Compose cassette views, the lockscreen cassette and the
 * notification artwork. [hash] is the track's content hash; null = default cassette (Slate shell,
 * classic cream/orange label, classic brown tape).
 */
data class CassetteStyle(val hash: ULong? = null) {
    val shellIndex: Int get() = hash?.let { CassettePalette.shellIndex(it) } ?: CassettePalette.DEFAULT_SHELL_INDEX
    val tapeIndex: Int get() = hash?.let { CassettePalette.tapeIndex(it) } ?: CassettePalette.DEFAULT_TAPE_INDEX

    /** Body model picked from independent high bits of the same content hash (null = CLASSIC). */
    val shellStyle: CassetteShellStyle get() = CassetteShellStyle.fromHash(hash)
}
