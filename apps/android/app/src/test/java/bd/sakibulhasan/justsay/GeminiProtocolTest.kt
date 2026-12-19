package bd.sakibulhasan.justsay

import bd.sakibulhasan.justsay.core.GeminiProtocol
import bd.sakibulhasan.justsay.core.TranscriptAccumulator
import bd.sakibulhasan.justsay.core.TranscriptionMode
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class GeminiProtocolTest {

    @Test
    fun setupJsonUsesTranscribeLiveModel() {
        val json = JSONObject(GeminiProtocol.buildSetupJson(TranscriptionMode.SMART))
        val setup = json.getJSONObject("setup")
        assertEquals("models/gemini-transcribe-live-1", setup.getString("model"))
        assertEquals(
            "SMART",
            setup.getJSONObject("inputAudioTranscription").getString("mode")
        )
    }

    @Test
    fun verbatimAccumulatorAppendsFinishedTurns() {
        val acc = TranscriptAccumulator(TranscriptionMode.VERBATIM)
        assertEquals("hello", acc.onTranscript("hello", false))
        assertEquals("hello world", acc.onTranscript("hello world", true))
        assertEquals("hello world test", acc.onTranscript("test", true))
    }

    @Test
    fun smartAccumulatorReplacesCumulativeText() {
        val acc = TranscriptAccumulator(TranscriptionMode.SMART)
        assertEquals("I want coffee", acc.onTranscript("I want coffee", false))
        assertEquals("I want hot coffee.", acc.onTranscript("I want hot coffee.", true))
    }

    @Test
    fun parsesSetupAndTranscriptionMessages() {
        assertTrue(
            GeminiProtocol.parseServerMessage("""{"setupComplete":{}}""") is GeminiProtocol.ServerEvent.SetupComplete
        )
        val evt = GeminiProtocol.parseServerMessage(
            """{"serverContent":{"inputTranscription":{"text":"hi there","finished":true}}}"""
        )
        assertTrue(evt is GeminiProtocol.ServerEvent.Transcript)
        val tr = evt as GeminiProtocol.ServerEvent.Transcript
        assertEquals("hi there", tr.text)
        assertTrue(tr.isFinished)
    }
}
