package com.kotha.keyboard

import com.kotha.keyboard.core.AppConfig
import com.kotha.keyboard.core.GeminiProtocol
import com.kotha.keyboard.core.PortableConfigBundle
import com.kotha.keyboard.core.SessionSetupOptions
import com.kotha.keyboard.core.TranscriptAssembler
import com.kotha.keyboard.core.TranscriptionMode
import com.kotha.keyboard.core.VadMode
import com.kotha.keyboard.core.WavUtils
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class GeminiProtocolTest {

    @Test
    fun setupJsonUsesTranscribeLive1AndHandlesManualVsAutoAndSourceText() {
        val verbatimJson = GeminiProtocol.buildSetupJson(
            SessionSetupOptions(
                mode = TranscriptionMode.VERBATIM,
                vadMode = VadMode.MANUAL,
                customVocabulary = listOf("Kotha", "  ", "WhatsApp"),
                languageCodes = emptyList(),
                sourceText = "Must be omitted in VERBATIM mode",
                resumptionHandle = null
            )
        )
        val setup = verbatimJson.getJSONObject("setup")
        assertEquals("models/gemini-transcribe-live-1", setup.getString("model"))
        assertEquals("TEXT", setup.getJSONObject("generationConfig").getJSONArray("responseModalities").getString(0))

        val inputTx = setup.getJSONObject("inputAudioTranscription")
        assertEquals("VERBATIM", inputTx.getString("mode"))
        assertFalse(inputTx.has("sourceText"))
        assertEquals(2, inputTx.getJSONArray("customVocabulary").length())
        assertEquals("Kotha", inputTx.getJSONArray("customVocabulary").getString(0))
        assertEquals("WhatsApp", inputTx.getJSONArray("customVocabulary").getString(1))
        assertTrue(
            setup.getJSONObject("realtimeInputConfig")
                .getJSONObject("automaticActivityDetection")
                .getBoolean("disabled")
        )
        assertTrue(setup.has("sessionResumption"))

        // SMART mode + AUTO VAD includes sourceText and omits realtimeInputConfig
        val smartJson = GeminiProtocol.buildSetupJson(
            SessionSetupOptions(
                mode = TranscriptionMode.SMART,
                vadMode = VadMode.AUTO,
                sourceText = "Selected text to edit",
                resumptionHandle = "resume_tok_123"
            )
        )
        val smartSetup = smartJson.getJSONObject("setup")
        assertEquals("SMART", smartSetup.getJSONObject("inputAudioTranscription").getString("mode"))
        assertEquals("Selected text to edit", smartSetup.getJSONObject("inputAudioTranscription").getString("sourceText"))
        assertFalse(smartSetup.has("realtimeInputConfig"))
        assertEquals("resume_tok_123", smartSetup.getJSONObject("sessionResumption").getString("handle"))
    }

    @Test
    fun smartModeReplacesCumulativeTranscriptAndClearsOnUnsetText() {
        val asm = TranscriptAssembler(TranscriptionMode.SMART)

        val m1 = GeminiProtocol.parseServerMessage(
            """{"serverContent":{"interimInputTranscription":{"text":"Hello world"}}}"""
        )
        val u1 = asm.applyServerMessage(m1)
        assertEquals("Hello world", u1.interimText)
        assertEquals("", u1.fullFinalText)

        val m2 = GeminiProtocol.parseServerMessage(
            """{"serverContent":{"inputTranscription":{"text":"Hello world.","languageCode":"en"},"turnComplete":true}}"""
        )
        val u2 = asm.applyServerMessage(m2)
        assertEquals("Hello world.", u2.fullFinalText)
        assertEquals("en", u2.detectedLanguage)

        // Second SMART turn emits cumulative session text — must replace, not append
        val m3 = GeminiProtocol.parseServerMessage(
            """{"serverContent":{"inputTranscription":{"text":"Hello world. Actually make that good morning!","languageCode":"en"}}}"""
        )
        val u3 = asm.applyServerMessage(m3)
        assertEquals("Hello world. Actually make that good morning!", u3.fullFinalText)

        // Unset inputTranscription.text (voice command "Delete everything") clears transcript
        val m4 = GeminiProtocol.parseServerMessage(
            """{"serverContent":{"inputTranscription":{}}}"""
        )
        val u4 = asm.applyServerMessage(m4)
        assertEquals("", u4.fullFinalText)
    }

    @Test
    fun verbatimModeAppendsAndPreservesPrefixAcrossFreshReconnects() {
        val asm = TranscriptAssembler(TranscriptionMode.VERBATIM)

        val m1 = GeminiProtocol.parseServerMessage(
            """{"serverContent":{"inputTranscription":{"text":"আমি এখন","languageCode":"bn"}}}"""
        )
        asm.applyServerMessage(m1)
        assertEquals("আমি এখন", asm.fullFinalText())

        asm.snapshotPrefixForFreshConnection()

        val m2 = GeminiProtocol.parseServerMessage(
            """{"serverContent":{"inputTranscription":{"text":"কোড লিখছি।","languageCode":"bn"}}}"""
        )
        asm.applyServerMessage(m2)
        assertEquals("আমি এখন কোড লিখছি।", asm.fullFinalText())
    }

    @Test
    fun urlsAndPortableBundleAndWavHelpersWorkCleanly() {
        val wsAq = GeminiProtocol.buildLiveWsUrl("AQ.Ab8_example_key")
        val wsAiza = GeminiProtocol.buildLiveWsUrl("AIza_example_key")
        assertTrue(wsAq.startsWith("wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent?key="))
        assertTrue(wsAiza.startsWith("wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent?key="))

        val httpUrl = GeminiProtocol.buildModelInfoUrl("AQ.Ab8_example_key")
        assertTrue(httpUrl.startsWith("https://generativelanguage.googleapis.com/v1beta/models/gemini-transcribe-live-1?key="))

        val bundle = PortableConfigBundle(
            exportedAt = "2026-12-17T00:00:00Z",
            config = AppConfig(transcriptionMode = TranscriptionMode.VERBATIM, banglaPhoneticEnabled = true)
        )
        val parsed = PortableConfigBundle.fromJsonString(bundle.toJsonString())
        assertEquals(TranscriptionMode.VERBATIM, parsed.config.transcriptionMode)
        assertTrue(parsed.config.banglaPhoneticEnabled)

        val hdr = WavUtils.buildWavHeader(16_000, 1, 3200L)
        assertEquals(44, hdr.size)
        assertEquals('R'.code.toByte(), hdr[0])
        assertEquals('W'.code.toByte(), hdr[8])
    }
}
