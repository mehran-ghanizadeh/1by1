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


    companion object {
        val ALL: List<CassetteShellStyle> = entries.toList()
        const val COUNT = 8

        /**
         * Same derivation as Windows `model_for_hash`: bits 32.. of a re-mixed copy of the content hash,
         * `splitmix64_finalize(h xor 0xD1B54A32D192ED03)`. Colour indices use bits 0..4 (shell),
         * 8..13 (label hue), 16..17 (tone) and 24..27 (tape), so the model varies independently.
         */
        fun fromHash(hash: ULong?): CassetteShellStyle {
            if (hash == null) return CLASSIC
            val mixed = TrackColorHash.splitMix64(hash xor MODEL_REMIX_XOR)
            return entries[((mixed shr 32) % COUNT.toULong()).toInt()]
        }

        const val MODEL_REMIX_XOR: ULong = 0xD1B54A32D192ED03uL
    }
}
