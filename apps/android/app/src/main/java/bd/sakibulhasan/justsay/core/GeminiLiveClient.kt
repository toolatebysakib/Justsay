package bd.sakibulhasan.justsay.core

import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

class GeminiLiveClient(
    private val keyPool: ApiKeyPool,
    private val mode: TranscriptionMode,
    private val onPartial: (String) -> Unit,
    private val onError: (String) -> Unit
) {
    private val httpClient = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(0, TimeUnit.MILLISECONDS)
        .pingInterval(20, TimeUnit.SECONDS)
        .build()

    private val accumulator = TranscriptAccumulator(mode)
    private val setupReady = AtomicBoolean(false)
    private val closed = AtomicBoolean(false)
    private val pendingAudio = ArrayDeque<ByteArray>()
    private var ws: WebSocket? = null
    private var currentSlot: Int = -1
    private var finishLatch = CountDownLatch(1)

    fun start(): Boolean {
        val picked = keyPool.pickAvailableKey()
        if (picked == null) {
            onError("No API key configured.")
            return false
        }
        currentSlot = picked.first
        val request = Request.Builder()
            .url(GeminiProtocol.buildLiveWsUrl(picked.second))
            .build()

        ws = httpClient.newWebSocket(request, object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                webSocket.send(GeminiProtocol.buildSetupJson(mode))
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                handleServerMessage(webSocket, text)
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                if (!closed.get()) {
                    if (currentSlot >= 0) keyPool.markFailed(currentSlot)
                    onError(t.message ?: "Connection failed.")
                }
                finishLatch.countDown()
            }

            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                finishLatch.countDown()
            }
        })
        return true
    }

    private fun handleServerMessage(webSocket: WebSocket, raw: String) {
        when (val evt = GeminiProtocol.parseServerMessage(raw)) {
            is GeminiProtocol.ServerEvent.SetupComplete -> {
                if (currentSlot >= 0) keyPool.markHealthy(currentSlot)
                setupReady.set(true)
                webSocket.send(GeminiProtocol.buildActivityStartJson())
                flushPending(webSocket)
            }

            is GeminiProtocol.ServerEvent.Transcript -> {
                val updated = accumulator.onTranscript(evt.text, evt.isFinished)
                if (updated.isNotEmpty()) {
                    onPartial(updated)
                }
            }

            is GeminiProtocol.ServerEvent.TurnComplete -> {
                finishLatch.countDown()
            }

            is GeminiProtocol.ServerEvent.Error -> {
                if (currentSlot >= 0) keyPool.markFailed(currentSlot)
                onError(evt.message)
                finishLatch.countDown()
            }

            GeminiProtocol.ServerEvent.Ignored -> Unit
        }
    }

    fun sendAudioChunk(pcmBytes: ByteArray) {
        if (closed.get()) return
        val socket = ws
        if (socket == null || !setupReady.get()) {
            synchronized(pendingAudio) {
                if (pendingAudio.size < 120) pendingAudio.addLast(pcmBytes)
            }
            return
        }
        socket.send(GeminiProtocol.buildAudioChunkJson(pcmBytes))
    }

    private fun flushPending(socket: WebSocket) {
        while (true) {
            val chunk = synchronized(pendingAudio) {
                if (pendingAudio.isEmpty()) null else pendingAudio.removeFirst()
            } ?: break
            socket.send(GeminiProtocol.buildAudioChunkJson(chunk))
        }
    }

    /**
     * Signals end of user speech, waits briefly for final Gemini Live transcript,
     * closes the socket cleanly, and returns the accumulated text.
     */
    fun finishAndAwait(timeoutMs: Long = 2_400L): String {
        val socket = ws
        if (socket != null && setupReady.get()) {
            flushPending(socket)
            socket.send(GeminiProtocol.buildActivityEndJson())
            try {
                finishLatch.await(timeoutMs, TimeUnit.MILLISECONDS)
            } catch (_: InterruptedException) {
                Thread.currentThread().interrupt()
            }
        }
        close()
        return accumulator.snapshot()
    }

    fun close() {
        closed.set(true)
        try {
            ws?.close(1000, "done")
        } catch (_: Exception) {
        }
        ws = null
        finishLatch.countDown()
    }
}
