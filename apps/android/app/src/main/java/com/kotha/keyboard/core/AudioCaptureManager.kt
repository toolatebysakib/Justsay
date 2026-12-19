package com.kotha.keyboard.core

import android.annotation.SuppressLint
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.media.audiofx.NoiseSuppressor
import java.io.BufferedOutputStream
import java.io.File
import java.io.FileOutputStream
import java.io.RandomAccessFile
import kotlin.math.abs
import kotlin.math.log10
import kotlin.math.sqrt

object WavUtils {
    fun buildWavHeader(
        sampleRateHz: Int = GeminiProtocol.TARGET_SAMPLE_RATE_HZ,
        channels: Int = GeminiProtocol.TARGET_CHANNELS,
        dataBytes: Long
    ): ByteArray {
        val byteRate = sampleRateHz.toLong() * channels.toLong() * 2L
        val blockAlign = (channels * 2).toShort()
        val riffSize = (36L + dataBytes).coerceAtMost(0xFFFF_FFFFL)
        val clampedData = dataBytes.coerceAtMost(0xFFFF_FFFFL)

        val hdr = ByteArray(44)
        // "RIFF"
        hdr[0] = 'R'.code.toByte()
        hdr[1] = 'I'.code.toByte()
        hdr[2] = 'F'.code.toByte()
        hdr[3] = 'F'.code.toByte()
        writeU32Le(hdr, 4, riffSize)
        // "WAVE"
        hdr[8] = 'W'.code.toByte()
        hdr[9] = 'A'.code.toByte()
        hdr[10] = 'V'.code.toByte()
        hdr[11] = 'E'.code.toByte()
        // "fmt "
        hdr[12] = 'f'.code.toByte()
        hdr[13] = 'm'.code.toByte()
        hdr[14] = 't'.code.toByte()
        hdr[15] = ' '.code.toByte()
        writeU32Le(hdr, 16, 16L) // PCM fmt chunk size
        writeU16Le(hdr, 20, 1)   // PCM format = 1
        writeU16Le(hdr, 22, channels)
        writeU32Le(hdr, 24, sampleRateHz.toLong())
        writeU32Le(hdr, 28, byteRate)
        writeU16Le(hdr, 32, blockAlign.toInt())
        writeU16Le(hdr, 34, 16)  // 16 bits per sample
        // "data"
        hdr[36] = 'd'.code.toByte()
        hdr[37] = 'a'.code.toByte()
        hdr[38] = 't'.code.toByte()
        hdr[39] = 'a'.code.toByte()
        writeU32Le(hdr, 40, clampedData)
        return hdr
    }

    fun readWavPcm16(file: File): Pair<Int, ByteArray> {
        val bytes = file.readBytes()
        require(bytes.size >= 44 && bytes[0] == 'R'.code.toByte() && bytes[1] == 'I'.code.toByte() &&
            bytes[2] == 'F'.code.toByte() && bytes[3] == 'F'.code.toByte() &&
            bytes[8] == 'W'.code.toByte() && bytes[9] == 'A'.code.toByte() &&
            bytes[10] == 'V'.code.toByte() && bytes[11] == 'E'.code.toByte()
        ) { "Invalid WAV header in ${file.absolutePath}" }

        var pos = 12
        var sampleRate = GeminiProtocol.TARGET_SAMPLE_RATE_HZ
        while (pos + 8 <= bytes.size) {
            val chunkId = String(bytes, pos, 4, Charsets.US_ASCII)
            val chunkLen = readU32Le(bytes, pos + 4).toInt().coerceAtLeast(0)
            val dataStart = pos + 8
            val dataEnd = (dataStart + chunkLen).coerceAtMost(bytes.size)
            if (chunkId == "fmt " && chunkLen >= 16 && dataStart + 16 <= bytes.size) {
                sampleRate = readU32Le(bytes, dataStart + 4).toInt()
            } else if (chunkId == "data") {
                return sampleRate to bytes.copyOfRange(dataStart, dataEnd)
            }
            val padded = chunkLen + (chunkLen % 2)
            pos = dataStart + padded
        }
        error("No 'data' chunk found in ${file.absolutePath}")
    }

    fun computePcm16RmsDbfs(pcm16le: ByteArray): Float {
        var sumSq = 0.0
        var count = 0L
        var i = 0
        while (i + 1 < pcm16le.size) {
            val lo = pcm16le[i].toInt() and 0xFF
            val hi = pcm16le[i + 1].toInt()
            val sample = ((hi shl 8) or lo).toShort()
            val norm = sample.toDouble() / 32768.0
            sumSq += norm * norm
            count++
            i += 2
        }
        if (count == 0L) return -96.0f
        val rms = sqrt(sumSq / count.toDouble())
        return if (rms <= 1e-6) -96.0f else (20.0 * log10(rms)).toFloat()
    }

    /**
     * Compute `bands` normalized (0f..1f) amplitude bars for crisp UI waveform rendering.
     */
    fun computePcmLevels(pcm16le: ByteArray, bands: Int = 24): Pair<Float, FloatArray> {
        val sampleCount = pcm16le.size / 2
        if (sampleCount == 0 || bands <= 0) {
            return 0f to FloatArray(bands.coerceAtLeast(0))
        }

        val samples = ShortArray(sampleCount)
        var totalSq = 0.0
        for (i in 0 until sampleCount) {
            val lo = pcm16le[i * 2].toInt() and 0xFF
            val hi = pcm16le[i * 2 + 1].toInt()
            val s = ((hi shl 8) or lo).toShort()
            samples[i] = s
            val norm = s.toDouble() / 32768.0
            totalSq += norm * norm
        }

        val totalRms = (sqrt(totalSq / sampleCount.toDouble()) * 4.5).toFloat().coerceIn(0f, 1f)
        val step = (sampleCount / bands).coerceAtLeast(1)
        val bars = FloatArray(bands)
        for (b in 0 until bands) {
            val start = (b * step).coerceAtMost(sampleCount)
            val end = ((b + 1) * step).coerceAtMost(sampleCount)
            if (start >= end) {
                bars[b] = 0f
                continue
            }
            var peak = 0f
            for (k in start until end) {
                val v = abs(samples[k].toFloat()) / 32768f
                if (v > peak) peak = v
            }
            bars[b] = sqrt((peak * 3.8f).coerceAtLeast(0f)).coerceIn(0f, 1f)
        }
        return totalRms to bars
    }

    private fun writeU16Le(buf: ByteArray, offset: Int, value: Int) {
        buf[offset] = (value and 0xFF).toByte()
        buf[offset + 1] = ((value ushr 8) and 0xFF).toByte()
    }

    private fun writeU32Le(buf: ByteArray, offset: Int, value: Long) {
        buf[offset] = (value and 0xFF).toByte()
        buf[offset + 1] = ((value ushr 8) and 0xFF).toByte()
        buf[offset + 2] = ((value ushr 16) and 0xFF).toByte()
        buf[offset + 3] = ((value ushr 24) and 0xFF).toByte()
    }

    private fun readU32Le(buf: ByteArray, offset: Int): Long =
        (buf[offset].toLong() and 0xFFL) or
            ((buf[offset + 1].toLong() and 0xFFL) shl 8) or
            ((buf[offset + 2].toLong() and 0xFFL) shl 16) or
            ((buf[offset + 3].toLong() and 0xFFL) shl 24)
}

/**
 * Streaming 16-bit PCM mono WAV writer that writes a valid 44-byte RIFF header up front
 * and updates chunk sizes cleanly on periodic flush and finalize.
 */
class WavStreamWriter(
    val file: File,
    private val sampleRateHz: Int = GeminiProtocol.TARGET_SAMPLE_RATE_HZ,
    private val channels: Int = GeminiProtocol.TARGET_CHANNELS
) {
    private val out: BufferedOutputStream
    private var dataBytes: Long = 0L
    private var sumSq: Double = 0.0
    private var sampleCount: Long = 0L
    private var finalized = false

    init {
        file.parentFile?.mkdirs()
        out = BufferedOutputStream(FileOutputStream(file), 8192)
        out.write(WavUtils.buildWavHeader(sampleRateHz, channels, 0L))
        out.flush()
    }

    fun writePcm16le(bytes: ByteArray, offset: Int = 0, length: Int = bytes.size) {
        if (finalized) return
        val evenLen = length - (length % 2)
        if (evenLen <= 0) return
        out.write(bytes, offset, evenLen)
        dataBytes += evenLen

        var i = offset
        val end = offset + evenLen
        while (i + 1 < end) {
            val lo = bytes[i].toInt() and 0xFF
            val hi = bytes[i + 1].toInt()
            val sample = ((hi shl 8) or lo).toShort()
            val norm = sample.toDouble() / 32768.0
            sumSq += norm * norm
            sampleCount++
            i += 2
        }
    }

    fun durationMs(): Long {
        val bytesPerSec = sampleRateHz.toLong() * channels.toLong() * 2L
        return if (bytesPerSec <= 0L) 0L else (dataBytes * 1000L) / bytesPerSec
    }

    fun rmsDbfs(): Float {
        if (sampleCount == 0L) return -96.0f
        val rms = sqrt(sumSq / sampleCount.toDouble())
        return if (rms <= 1e-6) -96.0f else (20.0 * log10(rms)).toFloat()
    }

    fun flushHeader() {
        out.flush()
        RandomAccessFile(file, "rw").use { raf ->
            raf.seek(0L)
            raf.write(WavUtils.buildWavHeader(sampleRateHz, channels, dataBytes))
        }
    }

    fun finalize(): Pair<Long, Float> {
        if (!finalized) {
            finalized = true
            runCatching { out.flush() }
            runCatching { out.close() }
            runCatching {
                RandomAccessFile(file, "rw").use { raf ->
                    raf.seek(0L)
                    raf.write(WavUtils.buildWavHeader(sampleRateHz, channels, dataBytes))
                }
            }
        }
        return durationMs() to rmsDbfs()
    }
}

data class CaptureSummary(
    val wavFile: File,
    val durationMs: Long,
    val rmsDbfs: Float
)

/**
 * Captures 16 kHz mono PCM16LE from Android's microphone (VOICE_RECOGNITION + NoiseSuppressor),
 * emits 100 ms (3200 byte) chunks with real-time RMS & 24-band waveform levels,
 * and simultaneously persists a valid RIFF WAV file in the Audio Vault.
 */
class AudioCaptureManager {
    @Volatile
    private var capturing = false
    private var audioRecord: AudioRecord? = null
    private var noiseSuppressor: NoiseSuppressor? = null
    private var captureThread: Thread? = null
    private var wavWriter: WavStreamWriter? = null

    val isCapturing: Boolean
        get() = capturing

    @SuppressLint("MissingPermission")
    fun startCapture(
        outputWavFile: File,
        onChunk: (pcm16le: ByteArray, rmsNormalized: Float, bands24: FloatArray) -> Unit,
        onError: (Throwable) -> Unit
    ) {
        stopCapture()

        val sampleRate = GeminiProtocol.TARGET_SAMPLE_RATE_HZ
        val channelConfig = AudioFormat.CHANNEL_IN_MONO
        val encoding = AudioFormat.ENCODING_PCM_16BIT
        val minBuf = AudioRecord.getMinBufferSize(sampleRate, channelConfig, encoding)
            .coerceAtLeast(GeminiProtocol.TARGET_CHUNK_BYTES * 2)
        val bufferSize = maxOf(minBuf, GeminiProtocol.TARGET_CHUNK_BYTES * 4)

        val record = createAudioRecord(sampleRate, channelConfig, encoding, bufferSize)
            ?: throw IllegalStateException("Unable to initialize Android AudioRecord (16 kHz mono PCM16).")

        val suppressor = runCatching {
            if (NoiseSuppressor.isAvailable()) {
                NoiseSuppressor.create(record.audioSessionId)?.apply { enabled = true }
            } else {
                null
            }
        }.getOrNull()

        val writer = WavStreamWriter(outputWavFile)
        audioRecord = record
        noiseSuppressor = suppressor
        wavWriter = writer
        capturing = true

        record.startRecording()

        captureThread = Thread({
            val chunkBuf = ByteArray(GeminiProtocol.TARGET_CHUNK_BYTES)
            var filled = 0
            var lastFlushMs = System.currentTimeMillis()
            try {
                while (capturing) {
                    val read = record.read(chunkBuf, filled, chunkBuf.size - filled)
                    if (read > 0) {
                        filled += read
                        if (filled >= chunkBuf.size) {
                            val chunk = chunkBuf.copyOf()
                            filled = 0
                            writer.writePcm16le(chunk)
                            val now = System.currentTimeMillis()
                            if (now - lastFlushMs >= 2_000L) {
                                runCatching { writer.flushHeader() }
                                lastFlushMs = now
                            }
                            val (rmsNorm, bands) = WavUtils.computePcmLevels(chunk, 24)
                            onChunk(chunk, rmsNorm, bands)
                        }
                    } else if (read < 0) {
                        throw IllegalStateException("AudioRecord read error code $read")
                    }
                }
                // Flush partial tail chunk on clean stop
                if (filled > 1) {
                    val even = filled - (filled % 2)
                    val tail = chunkBuf.copyOfRange(0, even)
                    writer.writePcm16le(tail)
                    val (rmsNorm, bands) = WavUtils.computePcmLevels(tail, 24)
                    onChunk(tail, rmsNorm, bands)
                }
            } catch (t: Throwable) {
                if (capturing) {
                    onError(t)
                }
            }
        }, "kotha-audio-capture").apply {
            priority = Thread.MAX_PRIORITY
            start()
        }
    }

    fun stopCapture(): CaptureSummary? {
        capturing = false
        val rec = audioRecord
        audioRecord = null
        runCatching { rec?.stop() }

        val thread = captureThread
        captureThread = null
        if (thread != null && Thread.currentThread() !== thread) {
            runCatching { thread.join(1200L) }
        }

        runCatching { noiseSuppressor?.release() }
        noiseSuppressor = null
        runCatching { rec?.release() }

        val writer = wavWriter
        wavWriter = null
        return writer?.let {
            val (dur, rms) = it.finalize()
            CaptureSummary(it.file, dur, rms)
        }
    }

    @SuppressLint("MissingPermission")
    private fun createAudioRecord(
        sampleRate: Int,
        channelConfig: Int,
        encoding: Int,
        bufferSize: Int
    ): AudioRecord? {
        val sources = intArrayOf(
            MediaRecorder.AudioSource.VOICE_RECOGNITION,
            MediaRecorder.AudioSource.MIC
        )
        for (src in sources) {
            val rec = runCatching {
                AudioRecord(src, sampleRate, channelConfig, encoding, bufferSize)
            }.getOrNull()
            if (rec != null && rec.state == AudioRecord.STATE_INITIALIZED) {
                return rec
            }
            runCatching { rec?.release() }
        }
        return null
    }
}
