package bd.sakibulhasan.justsay.core

import org.json.JSONArray
import org.json.JSONObject
import java.net.URLEncoder
import java.nio.charset.StandardCharsets
import java.util.Base64

object GeminiProtocol {
    const val MODEL = "models/gemini-transcribe-live-1"
    const val SAMPLE_RATE_HZ = 16_000
    const val CHUNK_BYTES = 3_200 // 100ms of 16kHz mono 16-bit PCM

    fun buildLiveWsUrl(apiKey: String): String {
        val encoded = URLEncoder.encode(apiKey.trim(), StandardCharsets.UTF_8.name())
        return "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent?key=$encoded"
    }

    fun buildSetupJson(
        mode: TranscriptionMode,
        customVocabulary: List<String> = emptyList()
    ): String {
        val inputAudioTranscription = JSONObject().apply {
            put("mode", mode.wireValue)
            put("languageCodes", JSONArray())
            if (customVocabulary.isNotEmpty()) {
                val vocab = JSONArray()
                customVocabulary.take(1000).forEach { vocab.put(it) }
                put("customVocabulary", vocab)
            }
        }

        val setup = JSONObject().apply {
            put("model", MODEL)
            put(
                "generationConfig",
                JSONObject().put("responseModalities", JSONArray().put("TEXT"))
            )
            put("inputAudioTranscription", inputAudioTranscription)
            put(
                "realtimeInputConfig",
                JSONObject().put(
                    "automaticActivityDetection",
                    JSONObject().put("disabled", true)
                )
            )
        }

        return JSONObject().put("setup", setup).toString()
    }

    fun buildActivityStartJson(): String =
        JSONObject()
            .put("realtimeInput", JSONObject().put("activityStart", JSONObject()))
            .toString()

    fun buildActivityEndJson(): String =
        JSONObject()
            .put("realtimeInput", JSONObject().put("activityEnd", JSONObject()))
            .toString()

    fun buildAudioChunkJson(pcmBytes: ByteArray): String {
        val encoded = Base64.getEncoder().encodeToString(pcmBytes)
        val chunk = JSONObject()
            .put("mimeType", "audio/pcm;rate=$SAMPLE_RATE_HZ")
            .put("data", encoded)
        return JSONObject()
            .put("realtimeInput", JSONObject().put("mediaChunks", JSONArray().put(chunk)))
            .toString()
    }

    sealed class ServerEvent {
        data object SetupComplete : ServerEvent()
        data class Transcript(val text: String, val isFinished: Boolean) : ServerEvent()
        data object TurnComplete : ServerEvent()
        data class Error(val message: String) : ServerEvent()
        data object Ignored : ServerEvent()
    }

    fun parseServerMessage(rawJson: String): ServerEvent {
        val root = try {
            JSONObject(rawJson)
        } catch (_: Exception) {
            return ServerEvent.Ignored
        }

        root.optJSONObject("error")?.let { err ->
            val msg = err.optString("message", err.toString())
            return ServerEvent.Error(msg)
        }

        if (root.has("setupComplete")) {
            return ServerEvent.SetupComplete
        }

        val serverContent = root.optJSONObject("serverContent") ?: return ServerEvent.Ignored

        serverContent.optJSONObject("inputTranscription")?.let { tr ->
            val text = tr.optString("text", "")
            val finished = tr.optBoolean("finished", false)
            if (text.isNotEmpty() || finished) {
                return ServerEvent.Transcript(text, finished)
            }
        }

        // Fallback if model responds via modelTurn text part
        serverContent.optJSONObject("modelTurn")?.optJSONArray("parts")?.let { parts ->
            val sb = StringBuilder()
            for (i in 0 until parts.length()) {
                val part = parts.optJSONObject(i) ?: continue
                if (!part.optBoolean("thought", false)) {
                    sb.append(part.optString("text", ""))
                }
            }
            if (sb.isNotEmpty()) {
                return ServerEvent.Transcript(sb.toString(), false)
            }
        }

        if (serverContent.optBoolean("turnComplete", false)) {
            return ServerEvent.TurnComplete
        }

        return ServerEvent.Ignored
    }
}

class TranscriptAccumulator(private val mode: TranscriptionMode) {
    private val committed = StringBuilder()
    private var currentTurn: String = ""

    fun onTranscript(text: String, finished: Boolean): String {
        val clean = text.trim()
        if (mode == TranscriptionMode.SMART) {
            if (clean.isNotEmpty()) {
                currentTurn = clean
            }
            if (finished && currentTurn.isNotEmpty()) {
                committed.setLength(0)
                committed.append(currentTurn)
                currentTurn = ""
            }
            return snapshot()
        }

        if (clean.isNotEmpty()) {
            currentTurn = clean
        }
        if (finished && currentTurn.isNotEmpty()) {
            if (committed.isNotEmpty()) committed.append(' ')
            committed.append(currentTurn)
            currentTurn = ""
        }
        return snapshot()
    }

    fun snapshot(): String {
        if (mode == TranscriptionMode.SMART) {
            return currentTurn.ifEmpty { committed.toString() }.trim()
        }
        val base = committed.toString().trim()
        val tail = currentTurn.trim()
        return when {
            base.isEmpty() -> tail
            tail.isEmpty() -> base
            else -> "$base $tail"
        }
    }
}
