package com.onebyone.player

import com.onebyone.player.audio.midi.MidiFileParser
import com.onebyone.player.audio.midi.MidiSynthesizer
import com.onebyone.player.audio.midi.SoundFont2
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayOutputStream
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.sin

class MidiAndSoundFontTest {

    /** Builds a valid SMF Format 0 file with 120 BPM tempo, title, C4-E4-G4 chord + drum hit. */
    private fun buildSampleMidiBytes(): ByteArray {
        val track = ByteArrayOutputStream()
        // Delta 0: Track Name "Test Song"
        track.write(byteArrayOf(0x00, 0xFF.toByte(), 0x03, 0x09))
        track.write("Test Song".toByteArray(Charsets.UTF_8))
        // Delta 0: Tempo 500,000 us/quarter (120 BPM)
        track.write(byteArrayOf(0x00, 0xFF.toByte(), 0x51, 0x03, 0x07, 0xA1.toByte(), 0x20))
        // Delta 0: Program Change ch 0 -> 0 (Acoustic Grand Piano)
        track.write(byteArrayOf(0x00, 0xC0.toByte(), 0x00))
        // Delta 0: Note On ch 0, C4 (60), vel 100
        track.write(byteArrayOf(0x00, 0x90.toByte(), 60, 100))
        // Delta 0: Note On ch 9 (drums), Kick (36), vel 110
        track.write(byteArrayOf(0x00, 0x99.toByte(), 36, 110))
        // Delta 480 (1 quarter = 0.5s): Note Off C4, Note On E4 (64)
        track.write(byteArrayOf(0x83.toByte(), 0x60, 0x80.toByte(), 60, 0))
        track.write(byteArrayOf(0x00, 0x90.toByte(), 64, 96))
        // Delta 480 (another 0.5s -> total 1.0s): Note Off E4
        track.write(byteArrayOf(0x83.toByte(), 0x60, 0x80.toByte(), 64, 0))
        // Delta 0: End of Track
        track.write(byteArrayOf(0x00, 0xFF.toByte(), 0x2F, 0x00))

        val trackBytes = track.toByteArray()
        val smf = ByteArrayOutputStream()
        // MThd header: len=6, format=0, tracks=1, division=480 TPQN
        smf.write("MThd".toByteArray(Charsets.US_ASCII))
        smf.write(byteArrayOf(0, 0, 0, 6, 0, 0, 0, 1, 0x01, 0xE0.toByte()))
        // MTrk header
        smf.write("MTrk".toByteArray(Charsets.US_ASCII))
        val len = trackBytes.size
        smf.write(byteArrayOf((len shr 24).toByte(), (len shr 16).toByte(), (len shr 8).toByte(), len.toByte()))
        smf.write(trackBytes)
        return smf.toByteArray()
    }

    /** Builds a valid minimal RIFF sfbk (.sf2) file with a 440 Hz sine sample mapped to Bank 0 Program 0. */
    private fun buildMinimalSf2Bytes(): ByteArray {
        val sampleFrames = 2048
        val smplBytes = ByteArray(sampleFrames * 2)
        val smplBuf = ByteBuffer.wrap(smplBytes).order(ByteOrder.LITTLE_ENDIAN)
        for (i in 0 until sampleFrames) {
            val s = (sin(2.0 * PI * 440.0 * i / 44100.0) * 20000.0).toInt().toShort()
            smplBuf.putShort(s)
        }

        fun chunk(id: String, payload: ByteArray): ByteArray {
            val pad = payload.size and 1
            val out = ByteBuffer.allocate(8 + payload.size + pad).order(ByteOrder.LITTLE_ENDIAN)
            out.put(id.toByteArray(Charsets.US_ASCII))
            out.putInt(payload.size)
            out.put(payload)
            if (pad == 1) out.put(0)
            return out.array()
        }

        fun listChunk(type: String, vararg children: ByteArray): ByteArray {
            val body = ByteArrayOutputStream()
            body.write(type.toByteArray(Charsets.US_ASCII))
            for (c in children) body.write(c)
            return chunk("LIST", body.toByteArray())
        }

        val info = listChunk("INFO", chunk("INAM", "TestSF2\u0000".toByteArray(Charsets.US_ASCII)))
        val sdta = listChunk("sdta", chunk("smpl", smplBytes))

        // phdr: 2 entries (preset 0 + EOP) * 38 bytes
        val phdr = ByteBuffer.allocate(38 * 2).order(ByteOrder.LITTLE_ENDIAN).apply {
            put("Piano".toByteArray(Charsets.US_ASCII))
            position(20); putShort(0); putShort(0); putShort(0) // prog=0, bank=0, bag=0
            position(38); put("EOP".toByteArray(Charsets.US_ASCII))
            position(38 + 24); putShort(1) // bag=1
        }.array()

        // pbag: 2 entries * 4 bytes
        val pbag = ByteBuffer.allocate(8).order(ByteOrder.LITTLE_ENDIAN).apply {
            putShort(0); putShort(0)
            putShort(1); putShort(0)
        }.array()

        // pgen: 1 entry (instrument=41 -> inst 0)
        val pgen = ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN).apply {
            putShort(41); putShort(0)
        }.array()

        // inst: 2 entries * 22 bytes
        val inst = ByteBuffer.allocate(44).order(ByteOrder.LITTLE_ENDIAN).apply {
            put("PianoInst".toByteArray(Charsets.US_ASCII))
            position(20); putShort(0)
            position(22); put("EOI".toByteArray(Charsets.US_ASCII))
            position(42); putShort(1)
        }.array()

        // ibag: 2 entries * 4 bytes
        val ibag = ByteBuffer.allocate(8).order(ByteOrder.LITTLE_ENDIAN).apply {
            putShort(0); putShort(0)
            putShort(2); putShort(0)
        }.array()

        // igen: 2 entries (sampleModes=54 -> 1 loop, sampleID=53 -> 0)
        val igen = ByteBuffer.allocate(8).order(ByteOrder.LITTLE_ENDIAN).apply {
            putShort(54); putShort(1)
            putShort(53); putShort(0)
        }.array()

        // shdr: 2 entries * 46 bytes
        val shdr = ByteBuffer.allocate(92).order(ByteOrder.LITTLE_ENDIAN).apply {
            put("Sine440".toByteArray(Charsets.US_ASCII))
            position(20)
            putInt(0)              // start
            putInt(sampleFrames)   // end
            putInt(100)            // loopStart
            putInt(sampleFrames - 100) // loopEnd
            putInt(44100)          // sampleRate
            put(69.toByte())       // originalKey A4
            put(0.toByte())        // pitchCorrection
            putShort(0)            // sampleLink
            putShort(1)            // monoSample
            position(46); put("EOS".toByteArray(Charsets.US_ASCII))
        }.array()

        val pdta = listChunk(
            "pdta",
            chunk("phdr", phdr),
            chunk("pbag", pbag),
            chunk("pgen", pgen),
            chunk("inst", inst),
            chunk("ibag", ibag),
            chunk("igen", igen),
            chunk("shdr", shdr),
        )

        val body = ByteArrayOutputStream()
        body.write("sfbk".toByteArray(Charsets.US_ASCII))
        body.write(info)
        body.write(sdta)
        body.write(pdta)
        return chunk("RIFF", body.toByteArray())
    }

    @Test
    fun parsesSmfTitleEventsAndDuration() {
        val midiBytes = buildSampleMidiBytes()
        val song = MidiFileParser.parse(midiBytes)
        assertEquals("Test Song", song.title)
        assertEquals(1, song.trackCount)
        assertEquals(1.0, song.durationSeconds, 0.01)
        assertTrue(song.events.size >= 5)
        val probeMs = MidiFileParser.probeDurationMs(midiBytes)
        assertTrue(probeMs in 2400L..2600L)
    }

    @Test
    fun rendersMidiWithBuiltInGmSynthToValidNonSilentWav() {
        val song = MidiFileParser.parse(buildSampleMidiBytes())
        val wavOut = ByteArrayOutputStream()
        val frames = MidiSynthesizer.renderToWavStream(song, soundFont = null, output = wavOut)
        val wav = wavOut.toByteArray()

        assertTrue(frames > 44100)
        assertEquals("RIFF", String(wav, 0, 4, Charsets.US_ASCII))
        assertEquals("WAVE", String(wav, 8, 4, Charsets.US_ASCII))
        assertEquals(44 + frames.toInt() * 4, wav.size)

        // Verify non-zero audio energy in PCM payload
        val pcmBuf = ByteBuffer.wrap(wav, 44, wav.size - 44).order(ByteOrder.LITTLE_ENDIAN)
        var peak = 0
        while (pcmBuf.remaining() >= 2) {
            val s = abs(pcmBuf.short.toInt())
            if (s > peak) peak = s
        }
        assertTrue("Expected audible peak > 500, got $peak", peak > 500)
    }

    @Test
    fun parsesMinimalSoundFontAndRendersMidiToNonSilentWav() {
        val sfBytes = buildMinimalSf2Bytes()
        assertTrue(SoundFont2.isValidSf2Header(sfBytes))
        assertFalse(SoundFont2.isValidSf2Header("not an sf2 file".toByteArray()))

        val sf2 = SoundFont2.parse(sfBytes)
        assertEquals("TestSF2", sf2.name)
        assertEquals(1, sf2.presetCount)
        val regions = sf2.findRegions(bank = 0, program = 0, key = 60, velocity = 100)
        assertEquals(1, regions.size)
        assertEquals(69, regions[0].rootKey)

        val song = MidiFileParser.parse(buildSampleMidiBytes())
        val wavOut = ByteArrayOutputStream()
        MidiSynthesizer.renderToWavStream(song, soundFont = sf2, output = wavOut)
        val wav = wavOut.toByteArray()
        assertEquals("RIFF", String(wav, 0, 4, Charsets.US_ASCII))

        val pcmBuf = ByteBuffer.wrap(wav, 44, wav.size - 44).order(ByteOrder.LITTLE_ENDIAN)
        var peak = 0
        while (pcmBuf.remaining() >= 2) {
            val s = abs(pcmBuf.short.toInt())
            if (s > peak) peak = s
        }
        assertTrue("Expected audible SF2 peak > 500, got $peak", peak > 500)
    }

    @Test
    fun parsesRealYamahaSf2WhenPresent() {
        val realSf2 = File("D:\\Projects\\byAI\\1by1\\SoundFonts\\Yamaha_XG_Sound_Set.sf2")
        if (!realSf2.exists()) return
        val sf2 = SoundFont2.parse(realSf2.readBytes())
        assertTrue("Expected > 50 presets in Yamaha XG SF2, got ${sf2.presetCount}", sf2.presetCount > 50)
        val pianoRegions = sf2.findRegions(bank = 0, program = 0, key = 60, velocity = 100)
        assertTrue("Expected piano regions for C4", pianoRegions.isNotEmpty())
        val drumRegions = sf2.findRegions(bank = 128, program = 0, key = 36, velocity = 100)
        assertTrue("Expected drum regions for Kick", drumRegions.isNotEmpty())
    }
}
