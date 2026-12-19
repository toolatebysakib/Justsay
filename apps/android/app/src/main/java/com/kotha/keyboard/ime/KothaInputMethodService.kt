package com.kotha.keyboard.ime

import android.Manifest
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.inputmethodservice.InputMethodService
import android.os.Build
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.text.InputType
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.view.inputmethod.InputMethodSubtype
import android.widget.FrameLayout
import android.widget.LinearLayout
import androidx.core.content.ContextCompat
import com.kotha.keyboard.KothaApp
import com.kotha.keyboard.bangla.BanglaPhoneticEngine
import com.kotha.keyboard.core.AppConfig
import com.kotha.keyboard.core.AudioCaptureManager
import com.kotha.keyboard.core.LiveSessionEvent
import com.kotha.keyboard.core.LiveSessionHandle
import com.kotha.keyboard.core.SessionSetupOptions
import com.kotha.keyboard.core.TranscriptionMode
import com.kotha.keyboard.core.VaultEntry
import com.kotha.keyboard.ui.MainActivity
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import java.time.Instant
import kotlin.math.abs

class KothaInputMethodService : InputMethodService() {

    private enum class BodyMode {
        KEYBOARD,
        EMOJI,
        VOICE
    }

    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    private lateinit var app: KothaApp
    private var appConfig = AppConfig()
    private val audioCapture = AudioCaptureManager()

    private lateinit var rootView: LinearLayout
    private lateinit var toolbarView: ToolbarView
    private lateinit var bodyContainer: FrameLayout
    private lateinit var keyboardView: KeyboardView
    private lateinit var emojiPickerView: EmojiPickerView
    private lateinit var voicePanel: VoiceDictationPanel

    private var bodyMode = BodyMode.KEYBOARD
    private var banglaSelected = true
    private var forceAsciiField = false
    private var currentImeAction = EditorInfo.IME_ACTION_NONE
    private var currentPackageName: String? = null

    private val composingRoman = StringBuilder()
    private var currentPrimaryBangla = ""

    private var activeSession: LiveSessionHandle? = null
    private var dictationActive = false
    private var finishJob: Job? = null
    private var lastDictatedInsertedLength = 0

    override fun onCreate() {
        super.onCreate()
        app = applicationContext as KothaApp
        appConfig = app.settingsStore.load()
        banglaSelected = appConfig.banglaPhoneticEnabled
    }

    override fun onCreateInputView(): View {
        rootView = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            )
        }

        toolbarView = ToolbarView(this).apply {
            listener = object : ToolbarView.Listener {
                override fun onSuggestionClicked(candidate: String) {
                    performHaptic()
                    commitBanglaCandidate(candidate)
                }

                override fun onToggleLanguageClicked() {
                    performHaptic()
                    toggleLanguage()
                }

                override fun onToggleModeClicked() {
                    performHaptic()
                    toggleTranscriptionMode()
                }

                override fun onEmojiClicked() {
                    performHaptic()
                    if (bodyMode == BodyMode.EMOJI) {
                        switchBodyMode(BodyMode.KEYBOARD)
                    } else {
                        commitComposingIfNeeded()
                        switchBodyMode(BodyMode.EMOJI)
                    }
                }

                override fun onPasteClicked() {
                    performHaptic()
                    pasteFromClipboard()
                }

                override fun onSettingsClicked() {
                    performHaptic()
                    openCompanionApp(tab = "settings")
                }

                override fun onMicClicked() {
                    performHaptic()
                    if (dictationActive) {
                        stopAndInsertDictation()
                    } else if (bodyMode == BodyMode.VOICE) {
                        switchBodyMode(BodyMode.KEYBOARD)
                    } else {
                        startVoiceDictation()
                    }
                }
            }
        }

        bodyContainer = FrameLayout(this).apply {
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            )
        }

        keyboardView = KeyboardView(this).apply {
            listener = object : KeyboardView.Listener {
                override fun onCharacter(text: String) {
                    handleCharacterInput(text)
                }

                override fun onBackspace() {
                    handleBackspace()
                }

                override fun onDeleteWord() {
                    handleDeleteWord()
                }

                override fun onSpace() {
                    handleSpace()
                }

                override fun onCursorStep(delta: Int) {
                    handleCursorStep(delta)
                }

                override fun onActionKey() {
                    handleActionKey()
                }

                override fun onToggleLanguage() {
                    toggleLanguage()
                }

                override fun onSwitchInputMethod() {
                    val imm = getSystemService(INPUT_METHOD_SERVICE) as? InputMethodManager
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                        val switched = switchToNextInputMethod(false)
                        if (!switched) imm?.showInputMethodPicker()
                    } else {
                        imm?.showInputMethodPicker()
                    }
                }

                override fun onKeyPressHaptic() {
                    performHaptic()
                }
            }
        }

        emojiPickerView = EmojiPickerView(this).apply {
            visibility = View.GONE
            listener = object : EmojiPickerView.Listener {
                override fun onEmojiSelected(emoji: String) {
                    performHaptic()
                    currentInputConnection?.commitText(emoji, 1)
                }

                override fun onBackspaceClicked() {
                    performHaptic()
                    handleBackspace()
                }

                override fun onBackToKeyboardClicked() {
                    performHaptic()
                    switchBodyMode(BodyMode.KEYBOARD)
                }
            }
        }

        voicePanel = VoiceDictationPanel(this).apply {
            visibility = View.GONE
            listener = object : VoiceDictationPanel.Listener {
                override fun onStopAndInsertClicked() {
                    performHaptic()
                    if (dictationActive) {
                        stopAndInsertDictation()
                    } else {
                        startVoiceDictation()
                    }
                }

                override fun onCancelDictationClicked() {
                    performHaptic()
                    cancelActiveDictation()
                }

                override fun onUndoLastDictationClicked() {
                    performHaptic()
                    undoLastDictation()
                }

                override fun onBackToKeyboardClicked() {
                    performHaptic()
                    if (dictationActive) {
                        cancelActiveDictation()
                    } else {
                        switchBodyMode(BodyMode.KEYBOARD)
                    }
                }

                override fun onToggleModeClicked() {
                    performHaptic()
                    toggleTranscriptionMode()
                }

                override fun onFixBlockerClicked(needsPermission: Boolean) {
                    performHaptic()
                    if (needsPermission) {
                        openCompanionApp(tab = "setup", requestMic = true)
                    } else {
                        openCompanionApp(tab = "keys")
                    }
                }
            }
        }

        bodyContainer.addView(keyboardView)
        bodyContainer.addView(emojiPickerView)
        bodyContainer.addView(voicePanel)

        rootView.addView(toolbarView)
        rootView.addView(bodyContainer)

        applyCurrentConfigAndTheme()
        return rootView
    }

    override fun onStartInputView(info: EditorInfo?, restarting: Boolean) {
        super.onStartInputView(info, restarting)
        appConfig = app.settingsStore.load()
        app.keyPoolManager.reload()

        composingRoman.clear()
        currentPrimaryBangla = ""
        lastDictatedInsertedLength = 0
        currentPackageName = info?.packageName

        val inputType = info?.inputType ?: 0
        val cls = inputType and InputType.TYPE_MASK_CLASS
        val variation = inputType and InputType.TYPE_MASK_VARIATION

        forceAsciiField = cls == InputType.TYPE_CLASS_NUMBER ||
            cls == InputType.TYPE_CLASS_PHONE ||
            cls == InputType.TYPE_CLASS_DATETIME ||
            variation == InputType.TYPE_TEXT_VARIATION_PASSWORD ||
            variation == InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD ||
            variation == InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD ||
            variation == InputType.TYPE_NUMBER_VARIATION_PASSWORD ||
            variation == InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS ||
            variation == InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS ||
            variation == InputType.TYPE_TEXT_VARIATION_URI

        val imeOptions = info?.imeOptions ?: 0
        currentImeAction = if ((imeOptions and EditorInfo.IME_FLAG_NO_ENTER_ACTION) != 0) {
            EditorInfo.IME_ACTION_NONE
        } else {
            imeOptions and EditorInfo.IME_MASK_ACTION
        }

        if (::keyboardView.isInitialized) {
            applyCurrentConfigAndTheme()
            if (cls == InputType.TYPE_CLASS_NUMBER || cls == InputType.TYPE_CLASS_PHONE) {
                keyboardView.showSymbols()
            } else {
                keyboardView.showLetters()
            }
            updateAutoShiftForCursor()
            switchBodyMode(BodyMode.KEYBOARD)
        }
    }

    override fun onFinishInputView(finishingInput: Boolean) {
        commitComposingIfNeeded()
        if (dictationActive) {
            cancelActiveDictation()
        }
        super.onFinishInputView(finishingInput)
    }

    override fun onCurrentInputMethodSubtypeChanged(newSubtype: InputMethodSubtype?) {
        super.onCurrentInputMethodSubtypeChanged(newSubtype)
        @Suppress("DEPRECATION")
        val locale = newSubtype?.languageTag?.ifBlank { null } ?: newSubtype?.locale.orEmpty()
        if (locale.startsWith("bn", ignoreCase = true)) {
            banglaSelected = true
        } else if (locale.startsWith("en", ignoreCase = true)) {
            banglaSelected = false
        }
        if (::keyboardView.isInitialized) {
            commitComposingIfNeeded()
            applyCurrentConfigAndTheme()
        }
    }

    override fun onDestroy() {
        runCatching { audioCapture.stopCapture() }
        serviceScope.cancel()
        super.onDestroy()
    }

    private fun effectiveBangla(): Boolean =
        !forceAsciiField && banglaSelected && appConfig.banglaPhoneticEnabled

    private fun applyCurrentConfigAndTheme() {
        val colors = ImeColors.resolve(this, appConfig.theme)
        rootView.setBackgroundColor(colors.keyboardBg)

        val isBn = effectiveBangla()
        toolbarView.applyTheme(colors)
        toolbarView.setLanguage(isBn)
        toolbarView.setTranscriptionMode(appConfig.transcriptionMode)
        toolbarView.setSuggestions(emptyList())

        keyboardView.setThemeColors(colors)
        keyboardView.setLanguageBangla(isBn)
        keyboardView.setShowNumberRow(appConfig.numberRowEnabled)
        keyboardView.setImeAction(currentImeAction)

        emojiPickerView.applyTheme(colors)
        voicePanel.applyTheme(colors)
        voicePanel.setTranscriptionMode(appConfig.transcriptionMode)
    }

    private fun switchBodyMode(mode: BodyMode) {
        bodyMode = mode
        keyboardView.visibility = if (mode == BodyMode.KEYBOARD) View.VISIBLE else View.GONE
        emojiPickerView.visibility = if (mode == BodyMode.EMOJI) View.VISIBLE else View.GONE
        voicePanel.visibility = if (mode == BodyMode.VOICE) View.VISIBLE else View.GONE
        if (mode != BodyMode.VOICE) {
            toolbarView.setDictationState(false)
        }
    }

    private fun toggleLanguage() {
        commitComposingIfNeeded()
        banglaSelected = !banglaSelected
        if (banglaSelected && !appConfig.banglaPhoneticEnabled) {
            appConfig = app.settingsStore.update { it.copy(banglaPhoneticEnabled = true) }
        }
        val isBn = effectiveBangla()
        toolbarView.setLanguage(isBn)
        keyboardView.setLanguageBangla(isBn)
        keyboardView.showLetters()
        updateAutoShiftForCursor()
    }

    private fun toggleTranscriptionMode() {
        val next = if (appConfig.transcriptionMode == TranscriptionMode.SMART) {
            TranscriptionMode.VERBATIM
        } else {
            TranscriptionMode.SMART
        }
        appConfig = app.settingsStore.update { it.copy(transcriptionMode = next) }
        toolbarView.setTranscriptionMode(next)
        voicePanel.setTranscriptionMode(next)
    }

    private fun handleCharacterInput(text: String) {
        val ic = currentInputConnection ?: return
        lastDictatedInsertedLength = 0

        if (!effectiveBangla()) {
            ic.commitText(text, 1)
            updateAutoShiftAfterText(text)
            return
        }

        // Bangla Avro Phonetic composing logic
        val isWordChar = text.length == 1 && isBanglaComposingChar(text[0])
        if (isWordChar) {
            composingRoman.append(text)
            updateBanglaComposing()
        } else {
            commitComposingIfNeeded()
            ic.commitText(text, 1)
        }
    }

    private fun isBanglaComposingChar(ch: Char): Boolean =
        ch in 'a'..'z' || ch in 'A'..'Z' || ch in '0'..'9' || ch == '`' || ch == '^' || ch == '.'

    private fun updateBanglaComposing() {
        val ic = currentInputConnection ?: return
        val raw = composingRoman.toString()
        if (raw.isEmpty()) {
            currentPrimaryBangla = ""
            ic.setComposingText("", 1)
            ic.finishComposingText()
            toolbarView.setSuggestions(emptyList())
            return
        }
        val suggestions = BanglaPhoneticEngine.transliterateWord(raw)
        currentPrimaryBangla = suggestions.primary
        ic.setComposingText(suggestions.primary, 1)
        toolbarView.setSuggestions(suggestions.candidates)
    }

    private fun commitComposingIfNeeded() {
        if (composingRoman.isEmpty()) return
        val ic = currentInputConnection
        val toCommit = currentPrimaryBangla.ifEmpty {
            BanglaPhoneticEngine.transliterateWord(composingRoman.toString()).primary
        }
        ic?.commitText(toCommit, 1)
        composingRoman.clear()
        currentPrimaryBangla = ""
        toolbarView.setSuggestions(emptyList())
    }

    private fun commitBanglaCandidate(candidate: String) {
        val ic = currentInputConnection ?: return
        composingRoman.clear()
        currentPrimaryBangla = ""
        val suffix = if (candidate.endsWith("।") || candidate.endsWith(".")) "" else " "
        ic.commitText(candidate + suffix, 1)
        toolbarView.setSuggestions(emptyList())
    }

    private fun handleBackspace() {
        val ic = currentInputConnection ?: return
        lastDictatedInsertedLength = 0

        if (composingRoman.isNotEmpty()) {
            composingRoman.deleteCharAt(composingRoman.length - 1)
            updateBanglaComposing()
            return
        }

        val selected = ic.getSelectedText(0)
        if (!selected.isNullOrEmpty()) {
            ic.commitText("", 1)
        } else {
            val before = ic.getTextBeforeCursor(1, 0)
            if (before.isNullOrEmpty()) {
                sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL)
            } else {
                ic.deleteSurroundingText(1, 0)
            }
        }
        updateAutoShiftForCursor()
    }

    private fun handleDeleteWord() {
        val ic = currentInputConnection ?: return
        lastDictatedInsertedLength = 0

        if (composingRoman.isNotEmpty()) {
            composingRoman.clear()
            currentPrimaryBangla = ""
            ic.setComposingText("", 1)
            ic.finishComposingText()
            toolbarView.setSuggestions(emptyList())
            return
        }

        val before = ic.getTextBeforeCursor(64, 0)?.toString().orEmpty()
        if (before.isEmpty()) {
            sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL)
            return
        }
        var idx = before.length
        while (idx > 0 && before[idx - 1].isWhitespace()) {
            idx--
        }
        while (idx > 0 && !before[idx - 1].isWhitespace()) {
            idx--
        }
        val deleteCount = (before.length - idx).coerceAtLeast(1)
        ic.deleteSurroundingText(deleteCount, 0)
        updateAutoShiftForCursor()
    }

    private fun handleSpace() {
        val ic = currentInputConnection ?: return
        lastDictatedInsertedLength = 0
        if (composingRoman.isNotEmpty()) {
            commitComposingIfNeeded()
        }
        ic.commitText(" ", 1)
        updateAutoShiftForCursor()
    }

    private fun handleCursorStep(delta: Int) {
        commitComposingIfNeeded()
        val keyCode = if (delta < 0) KeyEvent.KEYCODE_DPAD_LEFT else KeyEvent.KEYCODE_DPAD_RIGHT
        repeat(abs(delta).coerceAtMost(8)) {
            sendDownUpKeyEvents(keyCode)
        }
    }

    private fun handleActionKey() {
        val ic = currentInputConnection ?: return
        commitComposingIfNeeded()
        lastDictatedInsertedLength = 0

        when (currentImeAction) {
            EditorInfo.IME_ACTION_SEARCH,
            EditorInfo.IME_ACTION_SEND,
            EditorInfo.IME_ACTION_DONE,
            EditorInfo.IME_ACTION_NEXT,
            EditorInfo.IME_ACTION_GO -> {
                if (!ic.performEditorAction(currentImeAction)) {
                    sendDownUpKeyEvents(KeyEvent.KEYCODE_ENTER)
                }
            }
            else -> {
                ic.commitText("\n", 1)
                updateAutoShiftForCursor()
            }
        }
    }

    private fun updateAutoShiftAfterText(text: String) {
        if (!appConfig.autoCapitalize || effectiveBangla()) return
        if (keyboardView.getShiftState() == ShiftState.CAPS_LOCK) return
        if (text == "." || text == "?" || text == "!" || text == "\n") {
            keyboardView.setShiftState(ShiftState.SHIFTED)
        }
    }

    private fun updateAutoShiftForCursor() {
        if (!appConfig.autoCapitalize || effectiveBangla()) {
            if (keyboardView.getShiftState() == ShiftState.SHIFTED) {
                keyboardView.setShiftState(ShiftState.NORMAL)
            }
            return
        }
        if (keyboardView.getShiftState() == ShiftState.CAPS_LOCK) return
        val ic = currentInputConnection ?: return
        val capsMode = ic.getCursorCapsMode(currentInputEditorInfo?.inputType ?: InputType.TYPE_CLASS_TEXT)
        val shouldCap = (capsMode and InputType.TYPE_TEXT_FLAG_CAP_SENTENCES) != 0 ||
            (capsMode and InputType.TYPE_TEXT_FLAG_CAP_WORDS) != 0 ||
            (capsMode and InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS) != 0
        keyboardView.setShiftState(if (shouldCap) ShiftState.SHIFTED else ShiftState.NORMAL)
    }

    private fun pasteFromClipboard() {
        val cm = getSystemService(CLIPBOARD_SERVICE) as? ClipboardManager ?: return
        val item: ClipData.Item? = cm.primaryClip?.getItemAt(0)
        val text = item?.coerceToText(this)?.toString().orEmpty()
        if (text.isNotEmpty()) {
            commitComposingIfNeeded()
            currentInputConnection?.commitText(text, 1)
        }
    }

    // -------------------------------------------------------------------------
    // Gemini Transcribe Live 1 Voice Dictation
    // -------------------------------------------------------------------------

    private fun startVoiceDictation() {
        appConfig = app.settingsStore.load()
        app.keyPoolManager.reload()
        switchBodyMode(BodyMode.VOICE)

        val hasMic = ContextCompat.checkSelfPermission(
            this,
            Manifest.permission.RECORD_AUDIO
        ) == PackageManager.PERMISSION_GRANTED
        if (!hasMic) {
            voicePanel.showBlocker(
                title = "Microphone Permission Needed",
                subtitle = "Grant RECORD_AUDIO permission in Kotha Setup to dictate with Gemini Transcribe Live 1.",
                actionLabel = "Grant Mic Permission",
                needsPermission = true
            )
            return
        }

        if (app.keyPoolManager.configuredCount() == 0) {
            voicePanel.showBlocker(
                title = "No Gemini API Key Configured",
                subtitle = "Add at least 1 Google AI Studio key (AQ. or AIza) in the 5-slot vault.",
                actionLabel = "Add API Key",
                needsPermission = false
            )
            return
        }

        commitComposingIfNeeded()

        val selectedSourceText = if (appConfig.transcriptionMode == TranscriptionMode.SMART) {
            currentInputConnection?.getSelectedText(0)?.toString()?.takeIf { it.isNotBlank() }
        } else {
            null
        }

        val setupOpts = SessionSetupOptions(
            mode = appConfig.transcriptionMode,
            vadMode = appConfig.vadMode,
            customVocabulary = appConfig.customVocabulary,
            languageCodes = appConfig.languageCodes,
            sourceText = selectedSourceText
        )

        val recordingId = java.util.UUID.randomUUID().toString()
        val (_, wavFile) = app.vaultStore.allocateRecordingFile(recordingId)

        val sessionRes = app.geminiLiveClient.startSession(
            setup = setupOpts,
            recordingId = recordingId,
            wavFileOverride = wavFile
        ) { event ->
            serviceScope.launch {
                handleLiveEvent(event)
            }
        }

        val session = sessionRes.getOrElse { err ->
            voicePanel.showBlocker(
                title = "Unable to Start Session",
                subtitle = err.message ?: "Check API keys and network connection.",
                actionLabel = "Open API Keys",
                needsPermission = false
            )
            return
        }

        activeSession = session
        dictationActive = true
        lastDictatedInsertedLength = 0

        val initialSlot = app.keyPoolManager.publicSummaries()
            .firstOrNull { it.hasKey && it.enabled }?.slot ?: 1
        voicePanel.showActiveDictation(
            slot = initialSlot,
            mode = appConfig.transcriptionMode,
            statusText = "Connecting K$initialSlot…"
        )
        voicePanel.setCanUndo(false)
        toolbarView.setDictationState(true, "Connecting K$initialSlot to Gemini Live…")

        try {
            audioCapture.startCapture(
                outputWavFile = wavFile,
                onChunk = { pcm16le, rmsNorm, bands24 ->
                    session.pushPcm16le(pcm16le)
                    serviceScope.launch {
                        if (dictationActive) {
                            voicePanel.updateAudioLevels(rmsNorm, bands24)
                        }
                    }
                },
                onError = { err ->
                    serviceScope.launch {
                        voicePanel.updateStatus("Mic error: ${err.message ?: "Audio failure"}")
                    }
                }
            )
        } catch (t: Throwable) {
            serviceScope.launch {
                activeSession?.cancel()
                activeSession = null
                dictationActive = false
                toolbarView.setDictationState(false)
                voicePanel.showBlocker(
                    title = "Microphone Unavailable",
                    subtitle = t.message ?: "Could not open AudioRecord at 16 kHz.",
                    actionLabel = "Check Setup",
                    needsPermission = true
                )
            }
        }
    }

    private fun handleLiveEvent(event: LiveSessionEvent) {
        if (!dictationActive && finishJob == null) return
        when (event) {
            is LiveSessionEvent.Connecting -> {
                val txt = if (event.reconnecting) {
                    "Reconnecting K${event.slot}…"
                } else {
                    "Connecting K${event.slot}…"
                }
                voicePanel.updateSlot(event.slot, txt, recovering = event.reconnecting)
                toolbarView.setDictationState(true, txt)
            }

            is LiveSessionEvent.Connected -> {
                val txt = if (event.reconnected) {
                    "Recovered • Listening (K${event.slot})"
                } else {
                    "Listening (K${event.slot})…"
                }
                voicePanel.updateSlot(event.slot, txt, recovering = false)
                toolbarView.setDictationState(true, txt)
            }

            is LiveSessionEvent.InterimTranscript -> {
                voicePanel.updateTranscriptPreview(event.text)
                toolbarView.setDictationState(true, event.text)
            }

            is LiveSessionEvent.FinalTranscript -> {
                voicePanel.updateTranscriptPreview(event.text)
                toolbarView.setDictationState(true, event.text)
            }

            is LiveSessionEvent.Recovering -> {
                val txt = "Failover K${event.fromSlot} → K${event.toSlot}…"
                voicePanel.updateSlot(event.toSlot, txt, recovering = true)
                toolbarView.setDictationState(true, txt)
            }

            is LiveSessionEvent.Warning -> {
                voicePanel.updateStatus(event.message)
            }
        }
    }

    private fun stopAndInsertDictation() {
        val session = activeSession ?: return
        if (finishJob != null) return
        dictationActive = false

        val summary = runCatching { audioCapture.stopCapture() }.getOrNull()
        voicePanel.updateStatus("Finalizing transcript…")
        toolbarView.setDictationState(true, "Finalizing with Gemini Transcribe Live 1…")

        finishJob = serviceScope.launch {
            val res = session.finish(
                durationMsOverride = summary?.durationMs,
                rmsDbfsOverride = summary?.rmsDbfs
            )
            activeSession = null
            finishJob = null
            toolbarView.setDictationState(false)

            val outcome = res.getOrNull()
            if (outcome == null) {
                val err = res.exceptionOrNull()?.message ?: "Transcription failed"
                voicePanel.setIdleAfterCompletion("Error: $err", "", allowUndo = false)
                return@launch
            }

            val rawTranscript = outcome.transcript.trim()
            val cleaned = appConfig.applySnippets(rawTranscript).trim()

            var insertionStatus = "Saved (Empty)"
            if (cleaned.isNotEmpty()) {
                val ic = currentInputConnection
                if (ic != null) {
                    val before = ic.getTextBeforeCursor(2, 0)?.toString().orEmpty()
                    val selected = ic.getSelectedText(0)?.toString().orEmpty()
                    val needsLeadingSpace = selected.isEmpty() &&
                        before.isNotEmpty() &&
                        !before.last().isWhitespace() &&
                        !startsWithPunctuation(cleaned[0])
                    val toCommit = if (needsLeadingSpace) " $cleaned" else cleaned
                    ic.commitText(toCommit, 1)
                    lastDictatedInsertedLength = toCommit.length
                    insertionStatus = "Inserted"
                } else {
                    insertionStatus = "Saved (No Editor)"
                }
            }

            app.vaultStore.upsertEntry(
                VaultEntry(
                    id = outcome.recordingId,
                    createdAtIso = Instant.now().toString(),
                    createdAtEpochMs = System.currentTimeMillis(),
                    wavFilename = outcome.wavFilename,
                    durationMs = outcome.durationMs,
                    rmsDbfs = outcome.rmsDbfs,
                    transcript = cleaned,
                    detectedLanguage = outcome.detectedLanguage,
                    mode = appConfig.transcriptionMode,
                    targetApp = currentPackageName,
                    insertionStatus = insertionStatus,
                    apiKeySlot = outcome.apiKeySlot,
                    sessionRecovered = outcome.sessionRecovered,
                    wordCount = VaultEntry.countWords(cleaned)
                )
            )

            val statusLabel = if (cleaned.isEmpty()) {
                "No speech detected (saved to Vault)"
            } else {
                val recoverTag = if (outcome.sessionRecovered) " • Recovered" else ""
                "Inserted via K${outcome.apiKeySlot}$recoverTag"
            }
            voicePanel.setIdleAfterCompletion(
                statusText = statusLabel,
                finalPreview = cleaned,
                allowUndo = lastDictatedInsertedLength > 0
            )
        }
    }

    private fun cancelActiveDictation() {
        finishJob?.cancel()
        finishJob = null
        dictationActive = false
        val session = activeSession
        activeSession = null
        val summary = runCatching { audioCapture.stopCapture() }.getOrNull()
        serviceScope.launch {
            session?.cancel()
            summary?.wavFile?.let { runCatching { if (it.exists()) it.delete() } }
        }
        toolbarView.setDictationState(false)
        switchBodyMode(BodyMode.KEYBOARD)
    }

    private fun undoLastDictation() {
        val len = lastDictatedInsertedLength
        if (len <= 0) return
        currentInputConnection?.deleteSurroundingText(len, 0)
        lastDictatedInsertedLength = 0
        voicePanel.setCanUndo(false)
        voicePanel.updateStatus("Dictation undone")
    }

    private fun startsWithPunctuation(ch: Char): Boolean =
        ch == '.' || ch == ',' || ch == '!' || ch == '?' || ch == ';' || ch == ':' ||
            ch == '।' || ch == ')' || ch == ']'

    private fun performHaptic() {
        if (!appConfig.hapticsEnabled) return
        val performed = if (::keyboardView.isInitialized) {
            keyboardView.performHapticFeedback(
                HapticFeedbackConstants.KEYBOARD_TAP,
                HapticFeedbackConstants.FLAG_IGNORE_VIEW_SETTING
            )
        } else {
            false
        }
        if (!performed) {
            runCatching {
                val vib = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                    (getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as? VibratorManager)?.defaultVibrator
                } else {
                    @Suppress("DEPRECATION")
                    getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
                }
                vib?.vibrate(VibrationEffect.createOneShot(10L, VibrationEffect.DEFAULT_AMPLITUDE))
            }
        }
    }

    private fun openCompanionApp(tab: String, requestMic: Boolean = false) {
        val intent = Intent(this, MainActivity::class.java).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            putExtra(MainActivity.EXTRA_TAB, tab)
            putExtra(MainActivity.EXTRA_REQUEST_MIC, requestMic)
        }
        startActivity(intent)
    }
}
