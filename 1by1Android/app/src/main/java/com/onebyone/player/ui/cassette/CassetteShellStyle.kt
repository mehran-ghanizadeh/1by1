package com.onebyone.player.ui.cassette

/**
 * The cassette body ("shell") models. The single "Cassette" animation option in Settings covers all
 * of them: every track deterministically picks one model from its content hash, independently of
 * the shell / label / tape colours (which use other bits of the same hash).
 */
enum class CassetteShellStyle {
    CLASSIC,
    CLEAR_SMOKE,
    GOLD_REEL,
    SVEMA_VINTAGE,
    TRICOLOR_C60,
    CHROME_CHEVRON,
    OVAL_WINDOW,
    METAL_SUNBURST,
    ;

    /** METAL_SUNBURST writes the track title on its white bottom strip; every other model uses the top label. */
    val labelAtBottom: Boolean get() = this == METAL_SUNBURST

    companion object {
        val ALL: List<CassetteShellStyle> = entries.toList()
        const val COUNT = 8

        /**
         * Bits 40..42 of the (SplitMix64-finalised) content hash. Colour indices use bits 0..4 (shell),
         * 8..13 (label hue), 16..17 (tone) and 24..27 (tape), so the model varies independently.
         */
        fun fromHash(hash: ULong?): CassetteShellStyle {
            if (hash == null) return CLASSIC
            return entries[((hash shr 40) % COUNT.toULong()).toInt()]
        }
    }
}
