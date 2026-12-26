package com.onebyone.player.audio.midi

import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.charset.StandardCharsets
import kotlin.math.pow

/**
 * Pure-Kotlin SoundFont 2 (.sf2) parser.
 * Supports RIFF sfbk INFO, sdta (smpl 16-bit PCM), and pdta (phdr, pbag, pgen, inst, ibag, igen, shdr),
 * resolving preset and instrument zones (including global zones), key/velocity ranges, loop points,
 * root keys, coarse/fine tuning, pan, attenuation, and ADSR volume envelopes.
 */
class SoundFont2 private constructor(
    val name: String,
    val sampleData: ShortArray,
    private val presets: Map<Long, Preset>,
) {
    data class Region(
        val keyLow: Int,
        val keyHigh: Int,
        val velLow: Int,
        val velHigh: Int,
        val sampleStart: Int,
        val sampleEnd: Int,
        val loopStart: Int,
        val loopEnd: Int,
        val sampleRate: Int,
        val rootKey: Int,
        val pitchCorrectionCents: Int,
        val coarseTuneSemitones: Int,
        val fineTuneCents: Int,
        val sampleModes: Int, // 0 = no loop, 1 = continuous loop, 3 = loop until release
        val pan: Float, // -1f..1f
        val attenuationGain: Float, // 0f..1f
        val attackSec: Float,
        val decaySec: Float,
        val sustainLevel: Float, // 0f..1f
        val releaseSec: Float,
    )

    data class Preset(
        val bank: Int,
        val program: Int,
        val name: String,
        val regions: List<Region>,
    )

    val presetCount: Int get() = presets.size

    fun findRegions(bank: Int, program: Int, key: Int, velocity: Int): List<Region> {
        val preset = presets[presetKey(bank, program)]
            ?: (if (bank != 0 && bank != 128) presets[presetKey(0, program)] else null)
            ?: (if (bank == 128) presets[presetKey(128, 0)] else null)
            ?: presets[presetKey(0, 0)]
            ?: return emptyList()

        return preset.regions.filter { r ->
            key in r.keyLow..r.keyHigh && velocity in r.velLow..r.velHigh
        }
    }

    private data class Phdr(val name: String, val program: Int, val bank: Int, val bagIdx: Int)
    private data class Bag(val genIdx: Int)
    private data class Gen(val oper: Int, val amount: Short)
    private data class Inst(val name: String, val bagIdx: Int)
    private data class Shdr(
        val name: String,
        val start: Int,
        val end: Int,
        val loopStart: Int,
        val loopEnd: Int,
        val sampleRate: Int,
        val originalKey: Int,
        val pitchCorrection: Int,
        val sampleType: Int,
    )

    companion object {
        private const val GEN_START_ADDRS_OFFSET = 0
        private const val GEN_END_ADDRS_OFFSET = 1
        private const val GEN_START_LOOP_OFFSET = 2
        private const val GEN_END_LOOP_OFFSET = 3
        private const val GEN_START_ADDRS_COARSE = 4
        private const val GEN_END_ADDRS_COARSE = 12
        private const val GEN_PAN = 17
        private const val GEN_ATTACK_VOL_ENV = 34
        private const val GEN_DECAY_VOL_ENV = 36
        private const val GEN_SUSTAIN_VOL_ENV = 37
        private const val GEN_RELEASE_VOL_ENV = 38
        private const val GEN_INSTRUMENT = 41
        private const val GEN_KEY_RANGE = 43
        private const val GEN_VEL_RANGE = 44
        private const val GEN_START_LOOP_COARSE = 45
        private const val GEN_INITIAL_ATTENUATION = 48
        private const val GEN_END_LOOP_COARSE = 50
        private const val GEN_COARSE_TUNE = 51
        private const val GEN_FINE_TUNE = 52
        private const val GEN_SAMPLE_ID = 53
        private const val GEN_SAMPLE_MODES = 54
        private const val GEN_OVERRIDING_ROOT_KEY = 58

        private fun presetKey(bank: Int, program: Int): Long =
            ((bank.toLong() and 0xFFFFL) shl 16) or (program.toLong() and 0xFFFFL)

        fun isValidSf2Header(bytes: ByteArray): Boolean {
            return bytes.size >= 12 &&
                bytes[0] == 'R'.code.toByte() && bytes[1] == 'I'.code.toByte() &&
                bytes[2] == 'F'.code.toByte() && bytes[3] == 'F'.code.toByte() &&
                bytes[8] == 's'.code.toByte() && bytes[9] == 'f'.code.toByte() &&
                bytes[10] == 'b'.code.toByte() && bytes[11] == 'k'.code.toByte()
        }

        fun parse(bytes: ByteArray): SoundFont2 {
            if (!isValidSf2Header(bytes)) {
                throw IllegalArgumentException("Not a valid SoundFont 2 (.sf2) file")
            }
            val buf = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
            val totalSize = bytes.size

            var sfName = "SoundFont"
            var smplStart = -1
            var smplLen = 0
            val phdrs = ArrayList<Phdr>()
            val pbags = ArrayList<Bag>()
            val pgens = ArrayList<Gen>()
            val insts = ArrayList<Inst>()
            val ibags = ArrayList<Bag>()
            val igens = ArrayList<Gen>()
            val shdrs = ArrayList<Shdr>()

            var pos = 12
            while (pos + 8 <= totalSize) {
                val id = fourCc(bytes, pos)
                val size = buf.getInt(pos + 4)
                val start = pos + 8
                val end = (start + size).coerceAtMost(totalSize)
                pos = end + (size and 1)

                if (id != "LIST" || start + 4 > end) continue
                val listType = fourCc(bytes, start)
                var subPos = start + 4
                while (subPos + 8 <= end) {
                    val subId = fourCc(bytes, subPos)
                    val subSize = buf.getInt(subPos + 4)
                    val subStart = subPos + 8
                    val subEnd = (subStart + subSize).coerceAtMost(end)
                    subPos = subEnd + (subSize and 1)

                    when (listType) {
                        "INFO" -> {
                            if (subId == "INAM" && subEnd > subStart) {
                                sfName = readZString(bytes, subStart, subEnd - subStart)
                                    .ifBlank { "SoundFont" }
                            }
                        }
                        "sdta" -> {
                            if (subId == "smpl") {
                                smplStart = subStart
                                smplLen = subEnd - subStart
                            }
                        }
                        "pdta" -> {
                            when (subId) {
                                "phdr" -> {
                                    var o = subStart
                                    while (o + 38 <= subEnd) {
                                        val name = readZString(bytes, o, 20)
                                        val preset = buf.getShort(o + 20).toInt() and 0xFFFF
                                        val bank = buf.getShort(o + 22).toInt() and 0xFFFF
                                        val bagIdx = buf.getShort(o + 24).toInt() and 0xFFFF
                                        phdrs.add(Phdr(name, preset, bank, bagIdx))
                                        o += 38
                                    }
                                }
                                "pbag" -> {
                                    var o = subStart
                                    while (o + 4 <= subEnd) {
                                        pbags.add(Bag(buf.getShort(o).toInt() and 0xFFFF))
                                        o += 4
                                    }
                                }
                                "pgen" -> {
                                    var o = subStart
                                    while (o + 4 <= subEnd) {
                                        val oper = buf.getShort(o).toInt() and 0xFFFF
                                        val amount = buf.getShort(o + 2)
                                        pgens.add(Gen(oper, amount))
                                        o += 4
                                    }
                                }
                                "inst" -> {
                                    var o = subStart
                                    while (o + 22 <= subEnd) {
                                        val name = readZString(bytes, o, 20)
                                        val bagIdx = buf.getShort(o + 20).toInt() and 0xFFFF
                                        insts.add(Inst(name, bagIdx))
                                        o += 22
                                    }
                                }
                                "ibag" -> {
                                    var o = subStart
                                    while (o + 4 <= subEnd) {
                                        ibags.add(Bag(buf.getShort(o).toInt() and 0xFFFF))
                                        o += 4
                                    }
                                }
                                "igen" -> {
                                    var o = subStart
                                    while (o + 4 <= subEnd) {
                                        val oper = buf.getShort(o).toInt() and 0xFFFF
                                        val amount = buf.getShort(o + 2)
                                        igens.add(Gen(oper, amount))
                                        o += 4
                                    }
                                }
                                "shdr" -> {
                                    var o = subStart
                                    while (o + 46 <= subEnd) {
                                        val name = readZString(bytes, o, 20)
                                        val sStart = buf.getInt(o + 20)
                                        val sEnd = buf.getInt(o + 24)
                                        val sLoopStart = buf.getInt(o + 28)
                                        val sLoopEnd = buf.getInt(o + 32)
                                        val sRate = buf.getInt(o + 36).coerceAtLeast(8000)
                                        val origKey = bytes[o + 40].toInt() and 0xFF
                                        val pitchCorr = bytes[o + 41].toInt()
                                        val sType = buf.getShort(o + 44).toInt() and 0xFFFF
                                        shdrs.add(
                                            Shdr(name, sStart, sEnd, sLoopStart, sLoopEnd, sRate, origKey, pitchCorr, sType)
                                        )
                                        o += 46
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if (smplStart < 0 || smplLen < 2) {
                throw IllegalArgumentException("SoundFont missing smpl sample data")
            }

            val sampleCount = smplLen / 2
            val samples = ShortArray(sampleCount)
            val shortBuf = ByteBuffer.wrap(bytes, smplStart, sampleCount * 2)
                .order(ByteOrder.LITTLE_ENDIAN)
                .asShortBuffer()
            shortBuf.get(samples)

            // Pre-build instrument zone lists
            val instZones = Array<List<Map<Int, Short>>>(insts.size) { emptyList() }
            for (i in 0 until (insts.size - 1).coerceAtLeast(0)) {
                val bStart = insts[i].bagIdx
                val bEnd = insts[i + 1].bagIdx.coerceAtMost(ibags.size - 1)
                if (bStart >= bEnd) continue
                var globalGens: Map<Int, Short> = emptyMap()
                val zones = ArrayList<Map<Int, Short>>()
                for (b in bStart until bEnd) {
                    val gStart = ibags[b].genIdx
                    val gEnd = ibags[b + 1].genIdx.coerceAtMost(igens.size)
                    val gMap = HashMap<Int, Short>()
                    for (g in gStart until gEnd) {
                        gMap[igens[g].oper] = igens[g].amount
                    }
                    if (!gMap.containsKey(GEN_SAMPLE_ID)) {
                        if (b == bStart) globalGens = gMap
                    } else {
                        val merged = HashMap(globalGens)
                        merged.putAll(gMap)
                        zones.add(merged)
                    }
                }
                instZones[i] = zones
            }

            // Build presets
            val presetMap = HashMap<Long, Preset>()
            for (p in 0 until (phdrs.size - 1).coerceAtLeast(0)) {
                val phdr = phdrs[p]
                val bStart = phdr.bagIdx
                val bEnd = phdrs[p + 1].bagIdx.coerceAtMost(pbags.size - 1)
                if (bStart >= bEnd) continue

                var globalPGen: Map<Int, Short> = emptyMap()
                val regions = ArrayList<Region>()

                for (b in bStart until bEnd) {
                    val gStart = pbags[b].genIdx
                    val gEnd = pbags[b + 1].genIdx.coerceAtMost(pgens.size)
                    val pMap = HashMap<Int, Short>()
                    for (g in gStart until gEnd) {
                        pMap[pgens[g].oper] = pgens[g].amount
                    }
                    if (!pMap.containsKey(GEN_INSTRUMENT)) {
                        if (b == bStart) globalPGen = pMap
                        continue
                    }
                    val mergedP = HashMap(globalPGen)
                    mergedP.putAll(pMap)
                    val instIdx = mergedP[GEN_INSTRUMENT]?.toInt()?.and(0xFFFF) ?: continue
                    if (instIdx >= instZones.size) continue

                    val pKeyRange = mergedP[GEN_KEY_RANGE]
                    val pKeyLo = pKeyRange?.let { it.toInt() and 0xFF } ?: 0
                    val pKeyHi = pKeyRange?.let { (it.toInt() shr 8) and 0xFF } ?: 127
                    val pVelRange = mergedP[GEN_VEL_RANGE]
                    val pVelLo = pVelRange?.let { it.toInt() and 0xFF } ?: 0
                    val pVelHi = pVelRange?.let { (it.toInt() shr 8) and 0xFF } ?: 127

                    for (iz in instZones[instIdx]) {
                        val sampleId = iz[GEN_SAMPLE_ID]?.toInt()?.and(0xFFFF) ?: continue
                        if (sampleId >= shdrs.size) continue
                        val shdr = shdrs[sampleId]
                        if (shdr.end <= shdr.start || shdr.start < 0 || shdr.end > sampleCount) continue

                        val iKeyRange = iz[GEN_KEY_RANGE]
                        val keyLo = maxOf(pKeyLo, iKeyRange?.let { it.toInt() and 0xFF } ?: 0)
                        val keyHi = minOf(pKeyHi, iKeyRange?.let { (it.toInt() shr 8) and 0xFF } ?: 127)
                        if (keyLo > keyHi) continue

                        val iVelRange = iz[GEN_VEL_RANGE]
                        val velLo = maxOf(pVelLo, iVelRange?.let { it.toInt() and 0xFF } ?: 0)
                        val velHi = minOf(pVelHi, iVelRange?.let { (it.toInt() shr 8) and 0xFF } ?: 127)
                        if (velLo > velHi) continue

                        val sStart = (shdr.start + (iz[GEN_START_ADDRS_OFFSET]?.toInt() ?: 0) +
                            ((iz[GEN_START_ADDRS_COARSE]?.toInt() ?: 0) * 32768))
                            .coerceIn(0, sampleCount - 1)
                        val sEnd = (shdr.end + (iz[GEN_END_ADDRS_OFFSET]?.toInt() ?: 0) +
                            ((iz[GEN_END_ADDRS_COARSE]?.toInt() ?: 0) * 32768))
                            .coerceIn(sStart + 1, sampleCount)
                        val lStart = (shdr.loopStart + (iz[GEN_START_LOOP_OFFSET]?.toInt() ?: 0) +
                            ((iz[GEN_START_LOOP_COARSE]?.toInt() ?: 0) * 32768))
                            .coerceIn(sStart, sEnd - 1)
                        val lEnd = (shdr.loopEnd + (iz[GEN_END_LOOP_OFFSET]?.toInt() ?: 0) +
                            ((iz[GEN_END_LOOP_COARSE]?.toInt() ?: 0) * 32768))
                            .coerceIn(lStart + 1, sEnd)

                        val overrideRoot = iz[GEN_OVERRIDING_ROOT_KEY]?.toInt() ?: -1
                        val rootKey = when {
                            overrideRoot in 0..127 -> overrideRoot
                            shdr.originalKey in 0..127 -> shdr.originalKey
                            else -> 60
                        }

                        val coarseTune = (iz[GEN_COARSE_TUNE]?.toInt() ?: 0) + (mergedP[GEN_COARSE_TUNE]?.toInt() ?: 0)
                        val fineTune = (iz[GEN_FINE_TUNE]?.toInt() ?: 0) + (mergedP[GEN_FINE_TUNE]?.toInt() ?: 0)
                        val sampleModes = iz[GEN_SAMPLE_MODES]?.toInt() ?: 0

                        val panRaw = (iz[GEN_PAN]?.toInt() ?: 0) + (mergedP[GEN_PAN]?.toInt() ?: 0)
                        val pan = (panRaw / 500f).coerceIn(-1f, 1f)

                        val attenCb = ((iz[GEN_INITIAL_ATTENUATION]?.toInt() ?: 0) +
                            (mergedP[GEN_INITIAL_ATTENUATION]?.toInt() ?: 0)).coerceAtLeast(0)
                        // SF2 attenuation is in centibels (0.1 dB); 100 cb = 10 dB
                        val attenGain = 10.0.pow(-attenCb / 200.0).toFloat().coerceIn(0f, 1f)

                        val attackTc = (iz[GEN_ATTACK_VOL_ENV]?.toInt() ?: -12000) + (mergedP[GEN_ATTACK_VOL_ENV]?.toInt() ?: 0)
                        val decayTc = (iz[GEN_DECAY_VOL_ENV]?.toInt() ?: -12000) + (mergedP[GEN_DECAY_VOL_ENV]?.toInt() ?: 0)
                        val sustainCb = ((iz[GEN_SUSTAIN_VOL_ENV]?.toInt() ?: 0) + (mergedP[GEN_SUSTAIN_VOL_ENV]?.toInt() ?: 0))
                            .coerceIn(0, 1440)
                        val releaseTc = (iz[GEN_RELEASE_VOL_ENV]?.toInt() ?: -12000) + (mergedP[GEN_RELEASE_VOL_ENV]?.toInt() ?: 0)

                        regions.add(
                            Region(
                                keyLow = keyLo,
                                keyHigh = keyHi,
                                velLow = velLo,
                                velHigh = velHi,
                                sampleStart = sStart,
                                sampleEnd = sEnd,
                                loopStart = lStart,
                                loopEnd = lEnd,
                                sampleRate = shdr.sampleRate,
                                rootKey = rootKey,
                                pitchCorrectionCents = shdr.pitchCorrection,
                                coarseTuneSemitones = coarseTune,
                                fineTuneCents = fineTune,
                                sampleModes = sampleModes,
                                pan = pan,
                                attenuationGain = attenGain,
                                attackSec = timecentsToSeconds(attackTc).coerceIn(0.001f, 8f),
                                decaySec = timecentsToSeconds(decayTc).coerceIn(0.005f, 10f),
                                sustainLevel = 10.0.pow(-sustainCb / 200.0).toFloat().coerceIn(0f, 1f),
                                releaseSec = timecentsToSeconds(releaseTc).coerceIn(0.015f, 6f),
                            )
                        )
                    }
                }

                if (regions.isNotEmpty()) {
                    val key = presetKey(phdr.bank, phdr.program)
                    presetMap[key] = Preset(phdr.bank, phdr.program, phdr.name, regions)
                }
            }

            return SoundFont2(sfName, samples, presetMap)
        }

        private fun timecentsToSeconds(tc: Int): Float {
            if (tc <= -12000) return 0.001f
            return 2.0.pow(tc / 1200.0).toFloat()
        }

        private fun fourCc(b: ByteArray, o: Int): String =
            String(b, o, 4, StandardCharsets.US_ASCII)

        private fun readZString(b: ByteArray, o: Int, maxLen: Int): String {
            var end = o
            val limit = (o + maxLen).coerceAtMost(b.size)
            while (end < limit && b[end] != 0.toByte()) end++
            return String(b, o, end - o, StandardCharsets.UTF_8).trim()
        }
    }
}
