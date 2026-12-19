package com.kotha.keyboard.core

import org.json.JSONArray
import org.json.JSONObject
import java.net.URLEncoder
import java.nio.charset.StandardCharsets
import java.util.Base64

object GeminiProtocol {
    const val GEMINI_TRANSCRIBE_LIVE_MODEL = "models/gemini-transcribe-live-1"
    const val GEMINI_TRANSCRIBE_LIVE_MODEL_ID = "gemini-transcribe-live-1"

    const val MAX_CUSTOM_VOCABULARY = 1_000
    const val MAX_SOURCE_TEXT_BYTES = 65_536

    const val TARGET_SAMPLE_RATE_HZ = 16_000
    const val TARGET_CHANNELS = 1
    const val TARGET_CHUNK_MS = 100
    const val TARGET_CHUNK_SAMPLES = (TARGET_SAMPLE_RATE_HZ * TARGET_CHUNK_MS) / 1000 // 1600
    const val TARGET_CHUNK_BYTES = TARGET_CHUNK_SAMPLES * 2 // 3200 bytes

    /**
     * Build the BidiGenerateContent WebSocket URL on generativelanguage.googleapis.com.
     * Works identically for both `AQ.*` and `AIza*` Google AI Studio API keys.
     */
    fun buildLiveWsUrl(apiKey: String): String {
        val encoded = URLEncoder.encode(apiKey.trim(), StandardCharsets.UTF_8.name())
        return "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent?key=$encoded"
    }

    /**
     * Build the HTTP model metadata endpoint URL for key & model readiness verification.
     */
    fun buildModelInfoUrl(apiKey: String): String {
        val encoded = URLEncoder.encode(apiKey.trim(), StandardCharsets.UTF_8.name())
        return "https://generativelanguage.googleapis.com/v1beta/$GEMINI_TRANSCRIBE_LIVE_MODEL?key=$encoded"
    }

    fun buildSetupJson(opts: SessionSetupOptions = SessionSetupOptions()): JSONObject {
        val cleanVocab = opts.customVocabulary
            .asSequence()
            .map { it.trim() }
            .filter { it.isNotEmpty() }
            .take(MAX_CUSTOM_VOCABULARY)
            .toList()

        // sourceText is ONLY valid when mode == SMART and non-empty, capped at 64 KiB UTF-8.
        val validSourceText = if (opts.mode == TranscriptionMode.SMART) {
            opts.sourceText?.trim()?.takeIf { it.isNotEmpty() }?.let {
                truncateUtf8Bytes(it, MAX_SOURCE_TEXT_BYTES)
            }
        } else {
            null
        }

        val inputTranscription = JSONObject().apply {
            put("mode", opts.mode.wireValue)
            if (cleanVocab.isNotEmpty()) {
                put("customVocabulary", JSONArray(cleanVocab))
            }
            put("languageCodes", JSONArray(opts.languageCodes))
            if (validSourceText != null) {
                put("sourceText", validSourceText)
            }
        }

        val generationConfig = JSONObject().apply {
            put("responseModalities", JSONArray(listOf("TEXT")))
        }

        val sessionResumption = JSONObject().apply {
            opts.resumptionHandle?.takeIf { it.isNotBlank() }?.let {
                put("handle", it)
            }
        }

        val setup = JSONObject().apply {
            put("model", GEMINI_TRANSCRIBE_LIVE_MODEL)
            put("generationConfig", generationConfig)
            put("inputAudioTranscription", inputTranscription)
            if (opts.vadMode == VadMode.MANUAL) {
                put(
                    "realtimeInputConfig",
                    JSONObject().put(
                        "automaticActivityDetection",
                        JSONObject().put("disabled", true)
                    )
                )
            }
            put("sessionResumption", sessionResumption)
        }

        return JSONObject().put("setup", setup)
    }

    fun buildSetupMessage(opts: SessionSetupOptions = SessionSetupOptions()): String =
        buildSetupJson(opts).toString()

    fun buildAudioChunkJson(
        pcm16le: ByteArray,
        offset: Int = 0,
        length: Int = pcm16le.size,
        sampleRateHz: Int = TARGET_SAMPLE_RATE_HZ
    ): JSONObject {
        val slice = if (offset == 0 && length == pcm16le.size) {
            pcm16le
        } else {
            pcm16le.copyOfRange(offset, offset + length)
        }
        val b64 = Base64.getEncoder().encodeToString(slice)
        val audioObj = JSONObject()
            .put("mimeType", "audio/pcm;rate=$sampleRateHz")
            .put("data", b64)
        return JSONObject().put(
            "realtimeInput",
            JSONObject().put("audio", audioObj)
        )
    }

    fun buildAudioChunkMessage(
        pcm16le: ByteArray,
        offset: Int = 0,
        length: Int = pcm16le.size,
        sampleRateHz: Int = TARGET_SAMPLE_RATE_HZ
    ): String = buildAudioChunkJson(pcm16le, offset, length, sampleRateHz).toString()

    fun buildActivityStartMessage(): String =
        JSONObject()
            .put("realtimeInput", JSONObject().put("activityStart", JSONObject()))
            .toString()

    fun buildActivityEndMessage(): String =
        JSONObject()
            .put("realtimeInput", JSONObject().put("activityEnd", JSONObject()))
            .toString()

    fun buildAudioStreamEndMessage(): String =
        JSONObject()
            .put("realtimeInput", JSONObject().put("audioStreamEnd", true))
            .toString()

    fun parseServerMessage(jsonText: String): ServerMessage {
        val root = JSONObject(jsonText)
        val setupComplete = root.has("setupComplete") && !root.isNull("setupComplete")

        val serverContent = root.optNonNullObject("serverContent")?.let { sc ->
            ServerContent(
                interimInputTranscription = sc.optNonNullObject("interimInputTranscription")
                    ?.let(::parseSegment),
                inputTranscription = sc.optNonNullObject("inputTranscription")
                    ?.let(::parseSegment),
                turnComplete = sc.optNullableBoolean("turnComplete") == true,
                interrupted = sc.optNullableBoolean("interrupted") == true
            )
        }

        val voiceActivity = root.optNonNullObject("voiceActivity")?.let { va ->
            VoiceActivity(
                type = va.optNullableString("type"),
                audioOffset = va.optNullableString("audioOffset")
            )
        }

        val sessionResumptionUpdate = root.optNonNullObject("sessionResumptionUpdate")?.let { sru ->
            SessionResumptionUpdate(
                newHandle = sru.optNullableString("newHandle"),
                resumable = sru.optNullableBoolean("resumable")
            )
        }

        val goAway = root.optNonNullObject("goAway")?.let { ga ->
            GoAway(timeLeft = ga.optNullableString("timeLeft"))
        }

        val error = root.optNonNullObject("error")?.let { err ->
            ServerError(
                code = if (err.has("code") && !err.isNull("code")) err.optLong("code") else null,
                message = err.optNullableString("message"),
                status = err.optNullableString("status")
            )
        }

        return ServerMessage(
            setupComplete = setupComplete,
            serverContent = serverContent,
            voiceActivity = voiceActivity,
            sessionResumptionUpdate = sessionResumptionUpdate,
            goAway = goAway,
            error = error
        )
    }

    private fun parseSegment(obj: JSONObject): TranscriptionSegment =
        TranscriptionSegment(
            text = obj.optNullableString("text"),
            languageCode = obj.optNullableString("languageCode")
        )

    internal fun truncateUtf8Bytes(input: String, maxBytes: Int): String {
        val raw = input.toByteArray(StandardCharsets.UTF_8)
        if (raw.size <= maxBytes) return input
        var len = maxBytes
        // Back up if landing in the middle of a multi-byte UTF-8 sequence (continuation byte 10xxxxxx)
        while (len > 0 && (raw[len].toInt() and 0xC0) == 0x80) {
            len--
        }
        return String(raw, 0, len, StandardCharsets.UTF_8)
    }

    internal fun joinSegments(leftRaw: String, rightRaw: String): String {
        val left = leftRaw.trimEnd()
        val right = rightRaw.trimStart()
        if (left.isEmpty()) return right
        if (right.isEmpty()) return left
        val first = right[0]
        val noSpacePrefix = first == '.' || first == ',' || first == '!' || first == '?' ||
            first == ';' || first == ':' || first == '।' || first == ')' || first == ']'
        return if (noSpacePrefix) "$left$right" else "$left $right"
    }
}

enum class TranscriptionMode(val wireValue: String) {
    SMART("SMART"),
    VERBATIM("VERBATIM");

    companion object {
        fun fromString(value: String?): TranscriptionMode =
            entries.firstOrNull { it.wireValue.equals(value?.trim(), ignoreCase = true) } ?: SMART
    }
}

enum class VadMode(val configValue: String) {
    MANUAL("manual"),
    AUTO("auto");

    companion object {
        fun fromString(value: String?): VadMode =
            entries.firstOrNull { it.configValue.equals(value?.trim(), ignoreCase = true) } ?: MANUAL
    }
}

data class SessionSetupOptions(
    val mode: TranscriptionMode = TranscriptionMode.SMART,
    val vadMode: VadMode = VadMode.MANUAL,
    val customVocabulary: List<String> = emptyList(),
    val languageCodes: List<String> = emptyList(),
    val sourceText: String? = null,
    val resumptionHandle: String? = null
)

data class TranscriptionSegment(
    val text: String? = null,
    val languageCode: String? = null
)

data class ServerContent(
    val interimInputTranscription: TranscriptionSegment? = null,
    val inputTranscription: TranscriptionSegment? = null,
    val turnComplete: Boolean = false,
    val interrupted: Boolean = false
)

data class VoiceActivity(
    val type: String? = null,
    val audioOffset: String? = null
)

data class SessionResumptionUpdate(
    val newHandle: String? = null,
    val resumable: Boolean? = null
)

data class GoAway(
    val timeLeft: String? = null
)

data class ServerError(
    val code: Long? = null,
    val message: String? = null,
    val status: String? = null
)

data class ServerMessage(
    val setupComplete: Boolean = false,
    val serverContent: ServerContent? = null,
    val voiceActivity: VoiceActivity? = null,
    val sessionResumptionUpdate: SessionResumptionUpdate? = null,
    val goAway: GoAway? = null,
    val error: ServerError? = null
)

data class TranscriptUpdate(
    val fullFinalText: String,
    val interimText: String,
    val detectedLanguage: String?,
    val finalizedThisEvent: Boolean,
    val turnComplete: Boolean,
    val activityEnd: Boolean
)

/**
 * Manages `SMART` cumulative replacement vs `VERBATIM` segment appending,
 * plus multi-connection prefix snapshotting when failing over to a fresh session.
 */
class TranscriptAssembler(val mode: TranscriptionMode) {
    private var prefixText: String = ""
    private var currentSessionFinal: String = ""
    private var interimText: String = ""
    private var detectedLanguage: String? = null

    fun fullFinalText(): String = GeminiProtocol.joinSegments(prefixText, currentSessionFinal)

    fun interimText(): String = interimText

    fun displayText(): String = GeminiProtocol.joinSegments(fullFinalText(), interimText)

    fun detectedLanguage(): String? = detectedLanguage

    fun snapshotPrefixForFreshConnection() {
        prefixText = fullFinalText()
        currentSessionFinal = ""
        interimText = ""
    }

    fun applyServerMessage(msg: ServerMessage): TranscriptUpdate {
        var finalizedThisEvent = false
        var turnComplete = false
        var activityEnd = false

        if (msg.voiceActivity?.type == "ACTIVITY_END") {
            activityEnd = true
        }

        msg.serverContent?.let { sc ->
            sc.interimInputTranscription?.let { interim ->
                interim.languageCode?.takeIf { it.isNotBlank() }?.let {
                    detectedLanguage = it
                }
                interimText = (interim.text ?: "").trim()
            }

            sc.inputTranscription?.let { finalSeg ->
                finalizedThisEvent = true
                finalSeg.languageCode?.takeIf { it.isNotBlank() }?.let {
                    detectedLanguage = it
                }

                // Treat unset text (e.g. voice-edit "Delete everything") as empty string.
                val nextText = (finalSeg.text ?: "").trim()
                when (mode) {
                    TranscriptionMode.SMART -> {
                        // CRITICAL: In SMART mode, serverContent.inputTranscription.text
                        // is the ENTIRE cumulative session transcript so far — REPLACE, do not append!
                        currentSessionFinal = nextText
                    }
                    TranscriptionMode.VERBATIM -> {
                        if (nextText.isNotEmpty()) {
                            currentSessionFinal = GeminiProtocol.joinSegments(currentSessionFinal, nextText)
                        }
                    }
                }
                interimText = ""
            }

            if (sc.turnComplete) {
                turnComplete = true
                interimText = ""
            }
        }

        return TranscriptUpdate(
            fullFinalText = fullFinalText(),
            interimText = interimText,
            detectedLanguage = detectedLanguage,
            finalizedThisEvent = finalizedThisEvent,
            turnComplete = turnComplete,
            activityEnd = activityEnd
        )
    }
}

internal fun JSONObject.optNonNullObject(key: String): JSONObject? {
    if (!has(key) || isNull(key)) return null
    return optJSONObject(key)
}

internal fun JSONObject.optNullableString(key: String): String? {
    if (!has(key) || isNull(key)) return null
    return optString(key)
}

internal fun JSONObject.optNullableBoolean(key: String): Boolean? {
    if (!has(key) || isNull(key)) return null
    return optBoolean(key)
}
