package com.kotha.keyboard.core

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.UUID
import java.util.concurrent.TimeUnit

sealed class LiveSessionEvent {
    data class Connecting(val slot: Int, val attempt: Int, val reconnecting: Boolean) : LiveSessionEvent()
    data class Connected(val slot: Int, val reconnected: Boolean) : LiveSessionEvent()
    data class InterimTranscript(val text: String, val detectedLanguage: String?) : LiveSessionEvent()
    data class FinalTranscript(val text: String, val detectedLanguage: String?) : LiveSessionEvent()
    data class Recovering(val reason: String, val fromSlot: Int, val toSlot: Int) : LiveSessionEvent()
    data class Warning(val message: String) : LiveSessionEvent()
}

data class LiveSessionOutcome(
    val recordingId: String,
    val wavFile: File,
    val wavFilename: String,
    val transcript: String,
    val detectedLanguage: String?,
    val durationMs: Long,
    val rmsDbfs: Float,
    val apiKeySlot: Int,
    val sessionRecovered: Boolean,
    val usedReplayFallback: Boolean,
    val latencyMs: Long
)

data class ReplayResult(
    val transcript: String,
    val detectedLanguage: String?,
    val apiKeySlot: Int,
    val latencyMs: Long
)

class GeminiLiveClient(
    private val keyPoolManager: ApiKeyPoolManager,
    private val vaultStore: AudioVaultStore,
    private val httpClient: OkHttpClient = ApiKeyPoolManager.defaultHttpClient()
) {
    private val clientScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    fun startSession(
        setup: SessionSetupOptions,
        recordingId: String = UUID.randomUUID().toString(),
        wavFileOverride: File? = null,
        onEvent: (LiveSessionEvent) -> Unit = {}
    ): Result<LiveSessionHandle> {
        if (keyPoolManager.configuredCount() == 0) {
            return Result.failure(NoApiKeysException())
        }
        val (wavName, defaultFile) = vaultStore.allocateRecordingFile(recordingId)
        val wavFile = wavFileOverride ?: defaultFile
        val handle = LiveSessionHandle(
            recordingId = recordingId,
            wavFilename = wavName,
            wavFile = wavFile,
            setup = setup,
            keyPoolManager = keyPoolManager,
            httpClient = httpClient,
            scope = clientScope,
            onEvent = onEvent
        )
        handle.start()
        return Result.success(handle)
    }

    suspend fun transcribeSavedWav(
        wavFile: File,
        setup: SessionSetupOptions,
        onEvent: (LiveSessionEvent) -> Unit = {}
    ): Result<ReplayResult> = withContext(Dispatchers.IO) {
        val pcmRes = runCatching { WavUtils.readWavPcm16(wavFile).second }
        val pcm = pcmRes.getOrElse { return@withContext Result.failure(it) }
        transcribePcm16WithFailover(
            keyPoolManager = keyPoolManager,
            httpClient = httpClient,
            pcm16le = pcm,
            setup = setup,
            initialExcluded = emptySet(),
            onEvent = onEvent
        )
    }

    companion object {
        internal suspend fun transcribePcm16WithFailover(
            keyPoolManager: ApiKeyPoolManager,
            httpClient: OkHttpClient,
            pcm16le: ByteArray,
            setup: SessionSetupOptions,
            initialExcluded: Set<Int>,
            onEvent: (LiveSessionEvent) -> Unit
        ): Result<ReplayResult> {
            val tried = initialExcluded.toMutableSet()
            var lastError: Throwable? = null

            for (attemptIdx in 0 until MAX_API_KEYS) {
                val selected = keyPoolManager.selectNext(tried)
                if (selected.isFailure) {
                    if (attemptIdx == 0) return Result.failure(selected.exceptionOrNull()!!)
                    break
                }
                val (slot, apiKey) = selected.getOrThrow()
                tried.add(slot)

                onEvent(LiveSessionEvent.Connecting(slot = slot, attempt = attemptIdx + 1, reconnecting = attemptIdx > 0))

                val single = transcribePcm16SingleKey(
                    slot = slot,
                    apiKey = apiKey,
                    httpClient = httpClient,
                    pcm16le = pcm16le,
                    setup = setup,
                    onEvent = onEvent
                )
                if (single.isSuccess) {
                    val (transcript, lang, latencyMs) = single.getOrThrow()
                    keyPoolManager.recordSuccess(slot, latencyMs)
                    return Result.success(
                        ReplayResult(
                            transcript = transcript,
                            detectedLanguage = lang,
                            apiKeySlot = slot,
                            latencyMs = latencyMs
                        )
                    )
                } else {
                    val err = single.exceptionOrNull() ?: IllegalStateException("Transcription failed")
                    val kind = (err as? KeyClassifiedException)?.kind ?: ApiKeyPool.classifyErrorText(err.message.orEmpty())
                    keyPoolManager.recordFailure(slot, kind, err.message ?: "Replay failed")
                    lastError = err
                }
            }

            return Result.failure(
                lastError ?: AllKeysExhaustedException("No usable API keys available for transcription.")
            )
        }

        private suspend fun transcribePcm16SingleKey(
            slot: Int,
            apiKey: String,
            httpClient: OkHttpClient,
            pcm16le: ByteArray,
            setup: SessionSetupOptions,
            onEvent: (LiveSessionEvent) -> Unit
        ): Result<Triple<String, String?, Long>> {
            val t0 = System.nanoTime()
            val setupDone = CompletableDeferred<Result<WebSocket>>()
            val finishedDone = CompletableDeferred<Result<Pair<String, String?>>>()
            val assembler = TranscriptAssembler(setup.mode)
            val rmsDbfs = WavUtils.computePcm16RmsDbfs(pcm16le)
            var finalizeSentAtMs = 0L
            var activityEndAtMs = 0L

            val req = Request.Builder()
                .url(GeminiProtocol.buildLiveWsUrl(apiKey))
                .build()

            val ws = httpClient.newWebSocket(req, object : WebSocketListener() {
                override fun onOpen(webSocket: WebSocket, response: Response) {
                    val setupMsg = GeminiProtocol.buildSetupMessage(setup)
                    if (!webSocket.send(setupMsg)) {
                        setupDone.complete(
                            Result.failure(
                                KeyClassifiedException(KeyFailureKind.TRANSIENT, "Failed to send setup")
                            )
                        )
                    }
                }

                override fun onMessage(webSocket: WebSocket, text: String) {
                    val parsed = runCatching { GeminiProtocol.parseServerMessage(text) }.getOrNull() ?: return
                    parsed.error?.let { err ->
                        val msg = err.message ?: "Server API error"
                        val ex = KeyClassifiedException(ApiKeyPool.classifyErrorText(msg), msg)
                        if (!setupDone.isCompleted) setupDone.complete(Result.failure(ex))
                        if (!finishedDone.isCompleted) finishedDone.complete(Result.failure(ex))
                        webSocket.close(1000, "error")
                        return
                    }
                    if (parsed.setupComplete && !setupDone.isCompleted) {
                        setupDone.complete(Result.success(webSocket))
                    }
                    val u = assembler.applyServerMessage(parsed)
                    if (u.interimText.isNotEmpty()) {
                        onEvent(LiveSessionEvent.InterimTranscript(u.interimText, u.detectedLanguage))
                    }
                    if (u.finalizedThisEvent) {
                        onEvent(LiveSessionEvent.FinalTranscript(u.fullFinalText, u.detectedLanguage))
                        if (finalizeSentAtMs > 0L && !finishedDone.isCompleted) {
                            finishedDone.complete(Result.success(u.fullFinalText to u.detectedLanguage))
                        }
                    }
                    if (u.activityEnd && activityEndAtMs == 0L) {
                        activityEndAtMs = System.currentTimeMillis()
                    }
                    if (u.turnComplete && finalizeSentAtMs > 0L && !finishedDone.isCompleted) {
                        finishedDone.complete(Result.success(assembler.fullFinalText() to assembler.detectedLanguage()))
                    }
                }

                override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
                    onMessage(webSocket, bytes.utf8())
                }

                override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                    if (!setupDone.isCompleted) {
                        setupDone.complete(
                            Result.failure(
                                KeyClassifiedException(KeyFailureKind.TRANSIENT, "Closed before setupComplete")
                            )
                        )
                    } else if (!finishedDone.isCompleted) {
                        finishedDone.complete(Result.success(assembler.fullFinalText() to assembler.detectedLanguage()))
                    }
                }

                override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                    val msg = buildString {
                        if (response != null) append("HTTP ${response.code}: ")
                        append(t.message ?: t.javaClass.simpleName)
                    }
                    val ex = KeyClassifiedException(ApiKeyPool.classifyErrorText(msg), msg)
                    if (!setupDone.isCompleted) setupDone.complete(Result.failure(ex))
                    if (!finishedDone.isCompleted) {
                        if (assembler.fullFinalText().isNotEmpty()) {
                            finishedDone.complete(Result.success(assembler.fullFinalText() to assembler.detectedLanguage()))
                        } else {
                            finishedDone.complete(Result.failure(ex))
                        }
                    }
                }
            })

            val readyWs = withTimeoutOrNull(8_000L) { setupDone.await() }
                ?: run {
                    ws.cancel()
                    return Result.failure(
                        KeyClassifiedException(KeyFailureKind.TRANSIENT, "Timed out waiting for setupComplete")
                    )
                }

            if (readyWs.isFailure) {
                ws.cancel()
                return Result.failure(readyWs.exceptionOrNull()!!)
            }

            onEvent(LiveSessionEvent.Connected(slot = slot, reconnected = false))

            if (setup.vadMode == VadMode.MANUAL) {
                ws.send(GeminiProtocol.buildActivityStartMessage())
            }

            var offset = 0
            while (offset < pcm16le.size) {
                if (finishedDone.isCompleted) break
                val len = minOf(GeminiProtocol.TARGET_CHUNK_BYTES, pcm16le.size - offset)
                val msg = GeminiProtocol.buildAudioChunkMessage(pcm16le, offset, len)
                if (!ws.send(msg)) {
                    ws.cancel()
                    return Result.failure(
                        KeyClassifiedException(KeyFailureKind.TRANSIENT, "WebSocket send failed during replay")
                    )
                }
                offset += len
                delay(15L)
            }

            if (setup.vadMode == VadMode.AUTO) {
                val tailSilence = ByteArray(GeminiProtocol.TARGET_CHUNK_BYTES * 4)
                ws.send(GeminiProtocol.buildAudioChunkMessage(tailSilence))
                ws.send(GeminiProtocol.buildAudioStreamEndMessage())
            } else {
                ws.send(GeminiProtocol.buildActivityEndMessage())
            }
            finalizeSentAtMs = System.currentTimeMillis()

            // Wait up to 10s with silence guard
            val deadline = finalizeSentAtMs + 10_000L
            while (!finishedDone.isCompleted && System.currentTimeMillis() < deadline) {
                if (activityEndAtMs > 0L && System.currentTimeMillis() - activityEndAtMs >= 1800L && rmsDbfs < -46.0f) {
                    break
                }
                delay(100L)
            }

            val outcome = if (finishedDone.isCompleted) {
                finishedDone.await()
            } else {
                Result.success(assembler.fullFinalText() to assembler.detectedLanguage())
            }

            ws.close(1000, "done")
            return outcome.map { (txt, lang) ->
                val elapsed = TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - t0)
                Triple(txt, lang, elapsed)
            }
        }
    }
}

private class KeyClassifiedException(
    val kind: KeyFailureKind,
    message: String
) : IllegalStateException(message)

class LiveSessionHandle internal constructor(
    private val recordingId: String,
    private val wavFilename: String,
    private val wavFile: File,
    private val setup: SessionSetupOptions,
    private val keyPoolManager: ApiKeyPoolManager,
    private val httpClient: OkHttpClient,
    private val scope: CoroutineScope,
    private val onEvent: (LiveSessionEvent) -> Unit
) {
    private sealed class ActorEvent {
        data class PushPcm(val chunk: ByteArray) : ActorEvent()
        data class Finish(
            val reply: CompletableDeferred<Result<LiveSessionOutcome>>,
            val durationMsOverride: Long?,
            val rmsDbfsOverride: Float?
        ) : ActorEvent()
        data class Cancel(val reply: CompletableDeferred<Unit>) : ActorEvent()
        data class WsOpened(val connId: Long) : ActorEvent()
        data class WsMessage(val connId: Long, val text: String) : ActorEvent()
        data class WsFailed(val connId: Long, val reason: String, val kind: KeyFailureKind) : ActorEvent()
        data class WsClosed(val connId: Long, val reason: String) : ActorEvent()
        data object Tick : ActorEvent()
    }

    private data class ActiveConn(
        val connId: Long,
        val ws: WebSocket,
        val slot: Int,
        val openedAtMs: Long,
        var setupComplete: Boolean = false,
        var activityStarted: Boolean = false,
        var sentCursor: Int = 0
    )

    private val events = Channel<ActorEvent>(Channel.UNLIMITED)
    private var started = false

    internal fun start() {
        if (started) return
        started = true
        val actorJob = scope.launch { runActor() }
        scope.launch {
            while (isActive && !actorJob.isCompleted) {
                delay(50L)
                events.trySend(ActorEvent.Tick)
            }
        }
    }

    fun pushPcm16le(chunk: ByteArray) {
        if (chunk.isNotEmpty()) {
            events.trySend(ActorEvent.PushPcm(chunk))
        }
    }

    suspend fun finish(
        durationMsOverride: Long? = null,
        rmsDbfsOverride: Float? = null
    ): Result<LiveSessionOutcome> {
        val deferred = CompletableDeferred<Result<LiveSessionOutcome>>()
        val sent = events.trySend(ActorEvent.Finish(deferred, durationMsOverride, rmsDbfsOverride))
        if (sent.isFailure) {
            return Result.failure(IllegalStateException("Live session closed unexpectedly"))
        }
        return deferred.await()
    }

    suspend fun cancel() {
        val deferred = CompletableDeferred<Unit>()
        if (events.trySend(ActorEvent.Cancel(deferred)).isSuccess) {
            withTimeoutOrNull(1500L) { deferred.await() }
        }
    }

    private suspend fun runActor() {
        val sessionStartMs = System.currentTimeMillis()
        val assembler = TranscriptAssembler(setup.mode)
        val pcmBuffer = ByteArrayOutputStream(GeminiProtocol.TARGET_CHUNK_BYTES * 40)
        var pcmCache: ByteArray? = null

        var finalizedPcmCursor = 0
        var sessionRecovered = false
        var usedReplayFallback = false
        val triedSlots = mutableSetOf<Int>()
        var lastGoodSlot = 1
        var attempt = 0
        var connIdGen = 0L
        var activeConn: ActiveConn? = null
        var lastResumptionHandle: String? = null

        var finishingReply: CompletableDeferred<Result<LiveSessionOutcome>>? = null
        var durationOverride: Long? = null
        var rmsOverride: Float? = null
        var finalizeSent = false
        var finalizeSentAtMs = 0L
        var activityEndSeenAtMs = 0L
        var lastFinalAfterEndAtMs = 0L

        fun getPcmBytes(): ByteArray {
            val cached = pcmCache
            if (cached != null && cached.size == pcmBuffer.size()) return cached
            return pcmBuffer.toByteArray().also { pcmCache = it }
        }

        fun openConnectionWithFailover(
            resumptionHandle: String?,
            reconnecting: Boolean
        ): ActiveConn? {
            for (i in 0 until MAX_API_KEYS) {
                val sel = keyPoolManager.selectNext(triedSlots)
                if (sel.isFailure) return null
                val (slot, apiKey) = sel.getOrThrow()
                triedSlots.add(slot)
                attempt++

                onEvent(LiveSessionEvent.Connecting(slot = slot, attempt = attempt, reconnecting = reconnecting))

                val connId = ++connIdGen
                val req = Request.Builder()
                    .url(GeminiProtocol.buildLiveWsUrl(apiKey))
                    .build()

                val ws = httpClient.newWebSocket(req, object : WebSocketListener() {
                    override fun onOpen(webSocket: WebSocket, response: Response) {
                        val setupOpts = setup.copy(resumptionHandle = resumptionHandle)
                        val setupMsg = GeminiProtocol.buildSetupMessage(setupOpts)
                        if (webSocket.send(setupMsg)) {
                            events.trySend(ActorEvent.WsOpened(connId))
                        } else {
                            events.trySend(
                                ActorEvent.WsFailed(connId, "Failed to send setup", KeyFailureKind.TRANSIENT)
                            )
                        }
                    }

                    override fun onMessage(webSocket: WebSocket, text: String) {
                        events.trySend(ActorEvent.WsMessage(connId, text))
                    }

                    override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
                        events.trySend(ActorEvent.WsMessage(connId, bytes.utf8()))
                    }

                    override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                        events.trySend(ActorEvent.WsClosed(connId, "Closed ($code): $reason"))
                    }

                    override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                        val msg = buildString {
                            if (response != null) append("HTTP ${response.code}: ")
                            append(t.message ?: t.javaClass.simpleName)
                        }
                        events.trySend(
                            ActorEvent.WsFailed(connId, msg, ApiKeyPool.classifyErrorText(msg))
                        )
                    }
                })

                return ActiveConn(
                    connId = connId,
                    ws = ws,
                    slot = slot,
                    openedAtMs = System.currentTimeMillis()
                )
            }
            return null
        }

        fun handleReconnect(reason: String, allowSameKeyResume: Boolean) {
            val old = activeConn
            activeConn = null
            old?.ws?.close(1000, "reconnect")

            val fromSlot = lastGoodSlot
            sessionRecovered = true
            finalizeSent = false
            finalizeSentAtMs = 0L
            activityEndSeenAtMs = 0L
            lastFinalAfterEndAtMs = 0L

            val resumeHandle = if (allowSameKeyResume) {
                lastResumptionHandle
            } else {
                assembler.snapshotPrefixForFreshConnection()
                null
            }

            if (allowSameKeyResume) {
                triedSlots.remove(fromSlot)
            } else {
                triedSlots.add(fromSlot)
            }

            val nextConn = openConnectionWithFailover(resumeHandle, reconnecting = true)
            if (nextConn != null) {
                nextConn.sentCursor = if (allowSameKeyResume && resumeHandle != null) {
                    pcmBuffer.size()
                } else {
                    finalizedPcmCursor
                }
                lastGoodSlot = nextConn.slot
                onEvent(LiveSessionEvent.Recovering(reason, fromSlot, nextConn.slot))
                activeConn = nextConn
            } else {
                onEvent(
                    LiveSessionEvent.Warning(
                        "Reconnect failed ($reason); continuing local WAV capture for final retry."
                    )
                )
            }
        }

        fun drainAudioChunksAndFinalizeIfReady(): Boolean {
            val conn = activeConn
            if (conn != null) {
                if (conn.setupComplete) {
                    if (setup.vadMode == VadMode.MANUAL && !conn.activityStarted) {
                        if (conn.ws.send(GeminiProtocol.buildActivityStartMessage())) {
                            conn.activityStarted = true
                        }
                    }
                    val totalPcm = pcmBuffer.size()
                    var chunksSent = 0
                    val maxPerTick = if (finishingReply != null) 20 else 6
                    while (conn.sentCursor < totalPcm && chunksSent < maxPerTick) {
                        val remaining = totalPcm - conn.sentCursor
                        if (remaining < GeminiProtocol.TARGET_CHUNK_BYTES && finishingReply == null) {
                            break
                        }
                        val len = minOf(GeminiProtocol.TARGET_CHUNK_BYTES, remaining)
                        val raw = getPcmBytes()
                        val msg = GeminiProtocol.buildAudioChunkMessage(raw, conn.sentCursor, len)
                        if (!conn.ws.send(msg)) {
                            keyPoolManager.recordFailure(conn.slot, KeyFailureKind.TRANSIENT, "WebSocket send failed")
                            handleReconnect("WebSocket send failed", allowSameKeyResume = false)
                            return false
                        }
                        conn.sentCursor += len
                        chunksSent++
                    }

                    if (finishingReply != null && !finalizeSent && conn.sentCursor >= pcmBuffer.size()) {
                        if (setup.vadMode == VadMode.AUTO) {
                            val tailSilence = ByteArray(GeminiProtocol.TARGET_CHUNK_BYTES * 4)
                            conn.ws.send(GeminiProtocol.buildAudioChunkMessage(tailSilence))
                            conn.ws.send(GeminiProtocol.buildAudioStreamEndMessage())
                        } else {
                            conn.ws.send(GeminiProtocol.buildActivityEndMessage())
                        }
                        finalizeSent = true
                        finalizeSentAtMs = System.currentTimeMillis()
                    }
                }
            } else if (finishingReply != null) {
                // No active connection when finish requested -> exit loop to trigger WAV replay fallback
                return true
            }

            if (finalizeSentAtMs > 0L) {
                val now = System.currentTimeMillis()
                if (lastFinalAfterEndAtMs > 0L) {
                    val drainMs = if (setup.vadMode == VadMode.MANUAL) 150L else 850L
                    if (now - lastFinalAfterEndAtMs >= drainMs) return true
                }
                val rms = WavUtils.computePcm16RmsDbfs(getPcmBytes())
                if (activityEndSeenAtMs > 0L && now - activityEndSeenAtMs >= 1800L && rms < -46.0f) {
                    return true
                }
                if (now - finalizeSentAtMs >= 8_000L) {
                    return true
                }
            }
            return false
        }

        // Open initial connection immediately
        val initialConn = openConnectionWithFailover(resumptionHandle = null, reconnecting = false)
        if (initialConn != null) {
            lastGoodSlot = initialConn.slot
            activeConn = initialConn
        } else {
            onEvent(
                LiveSessionEvent.Warning(
                    "Initial WebSocket connection unavailable; capturing locally for retry."
                )
            )
        }

        loop@ for (ev in events) {
            when (ev) {
                is ActorEvent.PushPcm -> {
                    pcmBuffer.write(ev.chunk)
                }

                is ActorEvent.Finish -> {
                    finishingReply = ev.reply
                    durationOverride = ev.durationMsOverride
                    rmsOverride = ev.rmsDbfsOverride
                    if (pcmBuffer.size() == 0) {
                        break@loop
                    }
                    if (drainAudioChunksAndFinalizeIfReady()) {
                        break@loop
                    }
                }

                is ActorEvent.Cancel -> {
                    activeConn?.ws?.close(1000, "cancelled")
                    activeConn = null
                    ev.reply.complete(Unit)
                    return
                }

                is ActorEvent.WsOpened -> {
                    // Wait for setupComplete
                }

                is ActorEvent.WsMessage -> {
                    val conn = activeConn
                    if (conn == null || conn.connId != ev.connId) continue@loop
                    val parsed = runCatching { GeminiProtocol.parseServerMessage(ev.text) }.getOrNull() ?: continue@loop

                    val err = parsed.error
                    if (err != null) {
                        val msg = err.message ?: "Server API error"
                        val kind = ApiKeyPool.classifyErrorText(msg)
                        keyPoolManager.recordFailure(conn.slot, kind, msg)
                        handleReconnect(msg, allowSameKeyResume = false)
                        continue@loop
                    }

                    if (parsed.setupComplete && !conn.setupComplete) {
                        conn.setupComplete = true
                        val rtt = System.currentTimeMillis() - conn.openedAtMs
                        keyPoolManager.recordSuccess(conn.slot, rtt)
                        lastGoodSlot = conn.slot
                        onEvent(LiveSessionEvent.Connected(slot = conn.slot, reconnected = sessionRecovered))
                        if (drainAudioChunksAndFinalizeIfReady()) break@loop
                    }

                    parsed.sessionResumptionUpdate?.let { sru ->
                        if (sru.resumable != false && !sru.newHandle.isNullOrBlank()) {
                            lastResumptionHandle = sru.newHandle
                        }
                    }

                    if (parsed.goAway != null) {
                        handleReconnect("Server requested handoff (goAway)", allowSameKeyResume = true)
                        continue@loop
                    }

                    val u = assembler.applyServerMessage(parsed)
                    if (u.interimText.isNotEmpty()) {
                        onEvent(LiveSessionEvent.InterimTranscript(u.interimText, u.detectedLanguage))
                    }
                    if (u.finalizedThisEvent) {
                        finalizedPcmCursor = conn.sentCursor
                        onEvent(LiveSessionEvent.FinalTranscript(u.fullFinalText, u.detectedLanguage))
                    }
                    if (u.activityEnd && activityEndSeenAtMs == 0L) {
                        activityEndSeenAtMs = System.currentTimeMillis()
                    }
                    if (finalizeSent && u.finalizedThisEvent) {
                        lastFinalAfterEndAtMs = System.currentTimeMillis()
                        if (setup.vadMode == VadMode.MANUAL && u.turnComplete) {
                            break@loop
                        }
                    }
                    if (finalizeSent && u.turnComplete) {
                        if (setup.vadMode == VadMode.MANUAL) {
                            break@loop
                        } else if (assembler.fullFinalText().isNotBlank()) {
                            if (lastFinalAfterEndAtMs == 0L) {
                                lastFinalAfterEndAtMs = System.currentTimeMillis()
                            }
                        }
                    }
                }

                is ActorEvent.WsFailed -> {
                    val conn = activeConn
                    if (conn == null || conn.connId != ev.connId) continue@loop
                    keyPoolManager.recordFailure(conn.slot, ev.kind, ev.reason)
                    handleReconnect(ev.reason, allowSameKeyResume = false)
                }

                is ActorEvent.WsClosed -> {
                    val conn = activeConn
                    if (conn == null || conn.connId != ev.connId) continue@loop
                    if (finishingReply != null && finalizeSent && assembler.fullFinalText().isNotBlank()) {
                        break@loop
                    }
                    handleReconnect(ev.reason, allowSameKeyResume = false)
                }

                ActorEvent.Tick -> {
                    if (drainAudioChunksAndFinalizeIfReady()) {
                        break@loop
                    }
                }
            }
        }

        activeConn?.ws?.close(1000, "finished")
        activeConn = null

        val allPcm = getPcmBytes()
        val durationMs = durationOverride
            ?: ((allPcm.size.toLong() * 1000L) / (GeminiProtocol.TARGET_SAMPLE_RATE_HZ.toLong() * 2L))
        val rmsDbfs = rmsOverride ?: WavUtils.computePcm16RmsDbfs(allPcm)

        var finalText = assembler.fullFinalText()
        var detectedLanguage = assembler.detectedLanguage()

        // Safety Net: If audible speech was recorded and live stream returned empty,
        // automatically replay buffered PCM through next healthy key in the 5-key pool.
        if (finalText.isBlank() && durationMs >= 350L && rmsDbfs > -46.0f && allPcm.isNotEmpty()) {
            onEvent(
                LiveSessionEvent.Recovering(
                    reason = "Replaying locally stored audio through healthy Gemini key",
                    fromSlot = lastGoodSlot,
                    toSlot = lastGoodSlot
                )
            )
            val fallbackTried = if (triedSlots.size >= MAX_API_KEYS) emptySet() else triedSlots.toSet()
            val replay = GeminiLiveClient.transcribePcm16WithFailover(
                keyPoolManager = keyPoolManager,
                httpClient = httpClient,
                pcm16le = allPcm,
                setup = setup,
                initialExcluded = fallbackTried,
                onEvent = onEvent
            )
            replay.getOrNull()?.let { r ->
                if (r.transcript.isNotBlank()) {
                    finalText = r.transcript
                    if (r.detectedLanguage != null) detectedLanguage = r.detectedLanguage
                    lastGoodSlot = r.apiKeySlot
                    sessionRecovered = true
                    usedReplayFallback = true
                }
            }
        } else if (finalText.isBlank() && assembler.interimText().isNotBlank()) {
            finalText = assembler.interimText().trim()
        }

        val outcome = LiveSessionOutcome(
            recordingId = recordingId,
            wavFile = wavFile,
            wavFilename = wavFilename,
            transcript = finalText,
            detectedLanguage = detectedLanguage,
            durationMs = durationMs,
            rmsDbfs = rmsDbfs,
            apiKeySlot = lastGoodSlot,
            sessionRecovered = sessionRecovered,
            usedReplayFallback = usedReplayFallback,
            latencyMs = System.currentTimeMillis() - sessionStartMs
        )
        finishingReply?.complete(Result.success(outcome))
    }
}
