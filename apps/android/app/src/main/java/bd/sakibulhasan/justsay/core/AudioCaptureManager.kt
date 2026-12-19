package bd.sakibulhasan.justsay.core

import android.annotation.SuppressLint
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.sqrt

class AudioCaptureManager(
    private val onChunk: (ByteArray) -> Unit,
    private val onLevel: (Float) -> Unit
) {
    private val running = AtomicBoolean(false)
    private var recordThread: Thread? = null
    private var audioRecord: AudioRecord? = null

    @SuppressLint("MissingPermission")
    fun start(): Boolean {
        if (running.getAndSet(true)) return true

        val minBuf = AudioRecord.getMinBufferSize(
            GeminiProtocol.SAMPLE_RATE_HZ,
            AudioFormat.CHANNEL_IN_MONO,
            AudioFormat.ENCODING_PCM_16BIT
        )
        if (minBuf <= 0) {
            running.set(false)
            return false
        }

        val bufferSize = maxOf(minBuf * 2, GeminiProtocol.CHUNK_BYTES * 2)
        val recorder = try {
            AudioRecord(
                MediaRecorder.AudioSource.VOICE_RECOGNITION,
                GeminiProtocol.SAMPLE_RATE_HZ,
                AudioFormat.CHANNEL_IN_MONO,
                AudioFormat.ENCODING_PCM_16BIT,
                bufferSize
            )
        } catch (_: Exception) {
            running.set(false)
            return false
        }

        if (recorder.state != AudioRecord.STATE_INITIALIZED) {
            recorder.release()
            running.set(false)
            return false
        }

        audioRecord = recorder
        recorder.startRecording()

        recordThread = Thread({
            val buf = ByteArray(GeminiProtocol.CHUNK_BYTES)
            while (running.get()) {
                val read = recorder.read(buf, 0, buf.size)
                if (read > 0) {
                    val chunk = if (read == buf.size) buf.copyOf() else buf.copyOf(read)
                    onLevel(computeRmsLevel(chunk))
                    onChunk(chunk)
                }
            }
        }, "justsay-mic-capture").apply {
            isDaemon = true
            start()
        }

        return true
    }

    fun stop() {
        if (!running.getAndSet(false)) return
        try {
            recordThread?.join(400)
        } catch (_: InterruptedException) {
            Thread.currentThread().interrupt()
        }
        recordThread = null
        try {
            audioRecord?.stop()
        } catch (_: Exception) {
        }
        audioRecord?.release()
        audioRecord = null
        onLevel(0f)
    }

    private fun computeRmsLevel(pcm: ByteArray): Float {
        if (pcm.size < 2) return 0f
        var sumSq = 0.0
        var samples = 0
        var i = 0
        while (i + 1 < pcm.size) {
            val lo = pcm[i].toInt() and 0xFF
            val hi = pcm[i + 1].toInt()
            val sample = ((hi shl 8) or lo).toShort().toDouble() / 32768.0
            sumSq += sample * sample
            samples++
            i += 2
        }
        if (samples == 0) return 0f
        val rms = sqrt(sumSq / samples).toFloat()
        return (rms * 5.2f).coerceIn(0f, 1f)
    }
}
