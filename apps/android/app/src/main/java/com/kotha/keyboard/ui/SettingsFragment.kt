package com.kotha.keyboard.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Typeface
import android.os.Bundle
import android.util.TypedValue
import android.view.Gravity
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.fragment.app.Fragment
import com.google.android.material.button.MaterialButton
import com.google.android.material.button.MaterialButtonToggleGroup
import com.google.android.material.dialog.MaterialAlertDialogBuilder
import com.google.android.material.materialswitch.MaterialSwitch
import com.google.android.material.snackbar.Snackbar
import com.google.android.material.textfield.TextInputEditText
import com.google.android.material.textfield.TextInputLayout
import com.kotha.keyboard.KothaApp
import com.kotha.keyboard.R
import com.kotha.keyboard.core.AppConfig
import com.kotha.keyboard.core.AppTheme
import com.kotha.keyboard.core.GeminiProtocol
import com.kotha.keyboard.core.TextSnippet
import com.kotha.keyboard.core.TranscriptionMode
import com.kotha.keyboard.core.VadMode

class SettingsFragment : Fragment(), MainActivity.RefreshableTab {

    private lateinit var rootView: LinearLayout
    private lateinit var modeGroup: MaterialButtonToggleGroup
    private lateinit var vadGroup: MaterialButtonToggleGroup
    private lateinit var themeGroup: MaterialButtonToggleGroup
    private lateinit var banglaSwitch: MaterialSwitch
    private lateinit var numberRowSwitch: MaterialSwitch
    private lateinit var hapticsSwitch: MaterialSwitch
    private lateinit var autoCapsSwitch: MaterialSwitch
    private lateinit var vocabCountTv: TextView
    private lateinit var vocabEditText: TextInputEditText
    private lateinit var snippetsContainer: LinearLayout

    private var bindingState = false

    private val exportLauncher =
        registerForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { uri ->
            val ctx = context ?: return@registerForActivityResult
            if (uri == null) return@registerForActivityResult
            val app = ctx.applicationContext as KothaApp
            runCatching {
                val json = app.settingsStore.exportPortableBundleJson()
                ctx.contentResolver.openOutputStream(uri)?.use { out ->
                    out.write(json.toByteArray(Charsets.UTF_8))
                }
            }.onSuccess {
                view?.let { Snackbar.make(it, "Exported Portable Config JSON", Snackbar.LENGTH_SHORT).show() }
            }.onFailure { err ->
                view?.let { Snackbar.make(it, "Export failed: ${err.message}", Snackbar.LENGTH_LONG).show() }
            }
        }

    private val importLauncher =
        registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
            val ctx = context ?: return@registerForActivityResult
            if (uri == null) return@registerForActivityResult
            val app = ctx.applicationContext as KothaApp
            runCatching {
                val raw = ctx.contentResolver.openInputStream(uri)?.bufferedReader()?.use { it.readText() }
                    ?: error("Empty file")
                val cfg = app.settingsStore.importPortableBundleJson(raw)
                app.applyAppTheme(cfg.theme)
                refreshState()
            }.onSuccess {
                view?.let { Snackbar.make(it, "Imported Portable Config JSON", Snackbar.LENGTH_SHORT).show() }
            }.onFailure { err ->
                view?.let { Snackbar.make(it, "Import failed: ${err.message}", Snackbar.LENGTH_LONG).show() }
            }
        }

    override fun onCreateView(
        inflater: LayoutInflater,
        container: ViewGroup?,
        savedInstanceState: Bundle?
    ): View {
        val ctx = requireContext()
        val pad = UiHelpers.dp(ctx, 16)
        val scroll = ScrollView(ctx).apply { isFillViewport = true }
        rootView = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
        }

        // 1) Gemini Live Dictation Settings
        val modelCard = UiHelpers.createCard(ctx, bottomMarginDp = 14)
        val modelInner = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
        }
        modelInner.addView(sectionTitle(ctx, "Gemini Transcribe Live 1"))

        modelInner.addView(subLabel(ctx, "Transcription Mode"))
        modeGroup = createToggleGroup(ctx)
        modeGroup.addView(createToggleBtn(ctx, R.id.mode_smart, "SMART"))
        modeGroup.addView(createToggleBtn(ctx, R.id.mode_verbatim, "VERBATIM"))
        modeGroup.addOnButtonCheckedListener { _, checkedId, isChecked ->
            if (!isChecked || bindingState) return@addOnButtonCheckedListener
            val next = if (checkedId == R.id.mode_verbatim) TranscriptionMode.VERBATIM else TranscriptionMode.SMART
            updateConfig { it.copy(transcriptionMode = next) }
        }
        modelInner.addView(modeGroup)

        modelInner.addView(subLabel(ctx, "Voice Activity Detection (VAD)"))
        vadGroup = createToggleGroup(ctx)
        vadGroup.addView(createToggleBtn(ctx, R.id.vad_manual, "Manual (Recommended)"))
        vadGroup.addView(createToggleBtn(ctx, R.id.vad_auto, "Auto"))
        vadGroup.addOnButtonCheckedListener { _, checkedId, isChecked ->
            if (!isChecked || bindingState) return@addOnButtonCheckedListener
            val next = if (checkedId == R.id.vad_auto) VadMode.AUTO else VadMode.MANUAL
            updateConfig { it.copy(vadMode = next) }
        }
        modelInner.addView(vadGroup)
        modelCard.addView(modelInner)
        rootView.addView(modelCard)

        // 2) Keyboard & Appearance
        val kbCard = UiHelpers.createCard(ctx, bottomMarginDp = 14)
        val kbInner = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
        }
        kbInner.addView(sectionTitle(ctx, "Keyboard & Appearance"))

        banglaSwitch = addSwitchRow(kbInner, ctx, "Bangla Avro Phonetic", "Roman-to-Bangla phonetic composing") { on ->
            updateConfig { it.copy(banglaPhoneticEnabled = on) }
        }
        numberRowSwitch = addSwitchRow(kbInner, ctx, "Show Number Row", "Dedicated 1–0 row above QWERTY") { on ->
            updateConfig { it.copy(numberRowEnabled = on) }
        }
        hapticsSwitch = addSwitchRow(kbInner, ctx, "Haptic Feedback", "Subtle tactile vibration on keypress") { on ->
            updateConfig { it.copy(hapticsEnabled = on) }
        }
        autoCapsSwitch = addSwitchRow(kbInner, ctx, "Auto-Capitalization", "Capitalize sentence starts in English") { on ->
            updateConfig { it.copy(autoCapitalize = on) }
        }

        kbInner.addView(subLabel(ctx, "Theme"))
        themeGroup = createToggleGroup(ctx)
        themeGroup.addView(createToggleBtn(ctx, R.id.theme_system, "System"))
        themeGroup.addView(createToggleBtn(ctx, R.id.theme_light, "Light"))
        themeGroup.addView(createToggleBtn(ctx, R.id.theme_dark, "Dark"))
        themeGroup.addOnButtonCheckedListener { _, checkedId, isChecked ->
            if (!isChecked || bindingState) return@addOnButtonCheckedListener
            val nextTheme = when (checkedId) {
                R.id.theme_light -> AppTheme.LIGHT
                R.id.theme_dark -> AppTheme.DARK
                else -> AppTheme.SYSTEM
            }
            val cfg = updateConfig { it.copy(theme = nextTheme) }
            (ctx.applicationContext as KothaApp).applyAppTheme(cfg.theme)
        }
        kbInner.addView(themeGroup)
        kbCard.addView(kbInner)
        rootView.addView(kbCard)

        // 3) Custom Vocabulary Dictionary
        val vocabCard = UiHelpers.createCard(ctx, bottomMarginDp = 14)
        val vocabInner = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
        }
        val vocabHeader = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val vocabTitle = TextView(ctx).apply {
            text = "Custom Vocabulary"
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 16f)
            typeface = Typeface.DEFAULT_BOLD
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        }
        vocabCountTv = TextView(ctx).apply {
            text = "0 / 1000"
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
        }
        vocabHeader.addView(vocabTitle)
        vocabHeader.addView(vocabCountTv)

        val vocabHint = TextView(ctx).apply {
            text = "Comma or newline-separated names, Banglish terms, or domain words sent to Gemini Live."
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            setPadding(0, UiHelpers.dp(ctx, 4), 0, UiHelpers.dp(ctx, 8))
        }

        val vocabLayout = TextInputLayout(ctx).apply {
            hint = "Kotha, Gemini, WhatsApp, ..."
            boxBackgroundMode = TextInputLayout.BOX_BACKGROUND_OUTLINE
        }
        vocabEditText = TextInputEditText(ctx).apply {
            minLines = 3
            maxLines = 6
        }
        vocabLayout.addView(vocabEditText)

        val saveVocabBtn = MaterialButton(ctx).apply {
            text = "Save Vocabulary"
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply {
                gravity = Gravity.END
                topMargin = UiHelpers.dp(ctx, 8)
            }
            setOnClickListener {
                val terms = vocabEditText.text?.toString().orEmpty()
                    .split(',', '\n')
                    .map { it.trim() }
                    .filter { it.isNotEmpty() }
                    .distinct()
                    .take(GeminiProtocol.MAX_CUSTOM_VOCABULARY)
                val updated = updateConfig { it.copy(customVocabulary = terms) }
                refreshState()
                Snackbar.make(rootView, "Saved ${updated.customVocabulary.size} vocabulary terms", Snackbar.LENGTH_SHORT).show()
            }
        }

        vocabInner.addView(vocabHeader)
        vocabInner.addView(vocabHint)
        vocabInner.addView(vocabLayout)
        vocabInner.addView(saveVocabBtn)
        vocabCard.addView(vocabInner)
        rootView.addView(vocabCard)

        // 4) Snippets
        val snipCard = UiHelpers.createCard(ctx, bottomMarginDp = 14)
        val snipInner = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
        }
        val snipHeader = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val snipTitle = TextView(ctx).apply {
            text = "Voice Text Snippets"
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 16f)
            typeface = Typeface.DEFAULT_BOLD
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        }
        val addSnipBtn = MaterialButton(ctx, null, com.google.android.material.R.attr.materialButtonOutlinedStyle).apply {
            text = "Add Snippet"
            setOnClickListener { showAddSnippetDialog(ctx) }
        }
        snipHeader.addView(snipTitle)
        snipHeader.addView(addSnipBtn)
        snippetsContainer = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, UiHelpers.dp(ctx, 8), 0, 0)
        }
        snipInner.addView(snipHeader)
        snipInner.addView(snippetsContainer)
        snipCard.addView(snipInner)
        rootView.addView(snipCard)

        // 5) Portable JSON Config (Desktop Sync)
        val jsonCard = UiHelpers.createCard(ctx, bottomMarginDp = 16)
        val jsonInner = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
        }
        jsonInner.addView(sectionTitle(ctx, "Portable JSON Config (Desktop Sync)"))
        val jsonDesc = TextView(ctx).apply {
            text = "Compatible with Kotha Desktop PortableConfigBundle (raw API keys are excluded)."
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
            setPadding(0, UiHelpers.dp(ctx, 4), 0, UiHelpers.dp(ctx, 10))
        }
        val jsonBtnRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
        }
        val exportBtn = MaterialButton(ctx).apply {
            text = "Export JSON"
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply {
                marginEnd = UiHelpers.dp(ctx, 8)
            }
            setOnClickListener { exportLauncher.launch("kotha-config.json") }
        }
        val importBtn = MaterialButton(ctx, null, com.google.android.material.R.attr.materialButtonOutlinedStyle).apply {
            text = "Import JSON"
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
            setOnClickListener { importLauncher.launch(arrayOf("application/json", "text/*")) }
        }
        jsonBtnRow.addView(exportBtn)
        jsonBtnRow.addView(importBtn)

        val clipBtnRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, UiHelpers.dp(ctx, 8), 0, 0)
        }
        val copyJsonBtn = MaterialButton(ctx, null, com.google.android.material.R.attr.materialButtonOutlinedStyle).apply {
            text = "Copy JSON"
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply {
                marginEnd = UiHelpers.dp(ctx, 8)
            }
            setOnClickListener {
                val json = (ctx.applicationContext as KothaApp).settingsStore.exportPortableBundleJson()
                val cm = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
                cm?.setPrimaryClip(ClipData.newPlainText("Kotha Config JSON", json))
                Snackbar.make(rootView, "Portable config JSON copied", Snackbar.LENGTH_SHORT).show()
            }
        }
        val pasteJsonBtn = MaterialButton(ctx, null, com.google.android.material.R.attr.materialButtonOutlinedStyle).apply {
            text = "Paste JSON"
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
            setOnClickListener { showPasteJsonDialog(ctx) }
        }
        clipBtnRow.addView(copyJsonBtn)
        clipBtnRow.addView(pasteJsonBtn)

        jsonInner.addView(jsonDesc)
        jsonInner.addView(jsonBtnRow)
        jsonInner.addView(clipBtnRow)
        jsonCard.addView(jsonInner)
        rootView.addView(jsonCard)

        scroll.addView(rootView)
        return scroll
    }

    override fun onResume() {
        super.onResume()
        refreshState()
    }

    override fun refreshState() {
        if (!isAdded || !::modeGroup.isInitialized) return
        val ctx = requireContext()
        val app = ctx.applicationContext as KothaApp
        val cfg = app.settingsStore.load()

        bindingState = true
        try {
            modeGroup.check(if (cfg.transcriptionMode == TranscriptionMode.VERBATIM) R.id.mode_verbatim else R.id.mode_smart)
            vadGroup.check(if (cfg.vadMode == VadMode.AUTO) R.id.vad_auto else R.id.vad_manual)
            themeGroup.check(
                when (cfg.theme) {
                    AppTheme.LIGHT -> R.id.theme_light
                    AppTheme.DARK -> R.id.theme_dark
                    AppTheme.SYSTEM -> R.id.theme_system
                }
            )

            banglaSwitch.isChecked = cfg.banglaPhoneticEnabled
            numberRowSwitch.isChecked = cfg.numberRowEnabled
            hapticsSwitch.isChecked = cfg.hapticsEnabled
            autoCapsSwitch.isChecked = cfg.autoCapitalize

            vocabCountTv.text = "${cfg.customVocabulary.size} / ${GeminiProtocol.MAX_CUSTOM_VOCABULARY}"
            vocabEditText.setText(cfg.customVocabulary.joinToString(", "))

            renderSnippets(ctx, cfg)
        } finally {
            bindingState = false
        }
    }

    private fun renderSnippets(ctx: Context, cfg: AppConfig) {
        snippetsContainer.removeAllViews()
        if (cfg.snippets.isEmpty()) {
            snippetsContainer.addView(
                TextView(ctx).apply {
                    text = "No snippets configured (e.g. \"my email\" → \"you@example.com\")."
                    setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
                }
            )
            return
        }
        cfg.snippets.forEachIndexed { idx, snip ->
            val row = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(0, UiHelpers.dp(ctx, 4), 0, UiHelpers.dp(ctx, 4))
            }
            val tv = TextView(ctx).apply {
                text = "\"${snip.trigger}\"  →  \"${snip.replacement}\""
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
                layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
            }
            val delBtn = MaterialButton(ctx, null, com.google.android.material.R.attr.materialButtonOutlinedStyle).apply {
                text = "Remove"
                setOnClickListener {
                    updateConfig { current ->
                        val next = current.snippets.toMutableList()
                        if (idx in next.indices) next.removeAt(idx)
                        current.copy(snippets = next)
                    }
                    refreshState()
                }
            }
            row.addView(tv)
            row.addView(delBtn)
            snippetsContainer.addView(row)
        }
    }

    private fun showAddSnippetDialog(ctx: Context) {
        val pad = UiHelpers.dp(ctx, 16)
        val col = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, UiHelpers.dp(ctx, 8), pad, 0)
        }
        val trigLayout = TextInputLayout(ctx).apply {
            hint = "Spoken trigger (e.g. my email)"
            boxBackgroundMode = TextInputLayout.BOX_BACKGROUND_OUTLINE
        }
        val trigEt = TextInputEditText(ctx)
        trigLayout.addView(trigEt)

        val replLayout = TextInputLayout(ctx).apply {
            hint = "Replacement text"
            boxBackgroundMode = TextInputLayout.BOX_BACKGROUND_OUTLINE
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply { topMargin = UiHelpers.dp(ctx, 10) }
        }
        val replEt = TextInputEditText(ctx)
        replLayout.addView(replEt)

        col.addView(trigLayout)
        col.addView(replLayout)

        MaterialAlertDialogBuilder(ctx)
            .setTitle("Add Text Snippet")
            .setView(col)
            .setNegativeButton("Cancel", null)
            .setPositiveButton("Add") { _, _ ->
                val trig = trigEt.text?.toString().orEmpty().trim()
                val repl = replEt.text?.toString().orEmpty().trim()
                if (trig.isNotEmpty() && repl.isNotEmpty()) {
                    updateConfig { it.copy(snippets = it.snippets + TextSnippet(trig, repl)) }
                    refreshState()
                }
            }
            .show()
    }

    private fun showPasteJsonDialog(ctx: Context) {
        val pad = UiHelpers.dp(ctx, 16)
        val inputLayout = TextInputLayout(ctx).apply {
            hint = "Paste PortableConfigBundle JSON"
            boxBackgroundMode = TextInputLayout.BOX_BACKGROUND_OUTLINE
            setPadding(pad, UiHelpers.dp(ctx, 8), pad, 0)
        }
        val et = TextInputEditText(ctx).apply {
            minLines = 4
            maxLines = 8
        }
        inputLayout.addView(et)

        MaterialAlertDialogBuilder(ctx)
            .setTitle("Import Config JSON")
            .setView(inputLayout)
            .setNegativeButton("Cancel", null)
            .setPositiveButton("Import") { _, _ ->
                val raw = et.text?.toString().orEmpty().trim()
                val app = ctx.applicationContext as KothaApp
                runCatching {
                    val cfg = app.settingsStore.importPortableBundleJson(raw)
                    app.applyAppTheme(cfg.theme)
                    refreshState()
                }.onSuccess {
                    Snackbar.make(rootView, "Config JSON imported", Snackbar.LENGTH_SHORT).show()
                }.onFailure { err ->
                    Snackbar.make(rootView, "Invalid JSON: ${err.message}", Snackbar.LENGTH_LONG).show()
                }
            }
            .show()
    }

    private fun updateConfig(transform: (AppConfig) -> AppConfig): AppConfig {
        val app = requireContext().applicationContext as KothaApp
        return app.settingsStore.update(transform)
    }

    private fun sectionTitle(ctx: Context, title: String): TextView = TextView(ctx).apply {
        text = title
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 16f)
        typeface = Typeface.DEFAULT_BOLD
    }

    private fun subLabel(ctx: Context, title: String): TextView = TextView(ctx).apply {
        text = title
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
        typeface = Typeface.DEFAULT_BOLD
        setPadding(0, UiHelpers.dp(ctx, 10), 0, UiHelpers.dp(ctx, 6))
    }

    private fun createToggleGroup(ctx: Context): MaterialButtonToggleGroup =
        MaterialButtonToggleGroup(ctx).apply {
            isSingleSelection = true
            isSelectionRequired = true
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            )
        }

    private fun createToggleBtn(ctx: Context, btnId: Int, label: String): MaterialButton =
        MaterialButton(ctx, null, com.google.android.material.R.attr.materialButtonOutlinedStyle).apply {
            id = btnId
            text = label
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        }

    private fun addSwitchRow(
        parent: LinearLayout,
        ctx: Context,
        title: String,
        subtitle: String,
        onToggle: (Boolean) -> Unit
    ): MaterialSwitch {
        val row = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, UiHelpers.dp(ctx, 8), 0, UiHelpers.dp(ctx, 4))
        }
        val textCol = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        }
        textCol.addView(TextView(ctx).apply {
            text = title
            typeface = Typeface.DEFAULT_BOLD
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
        })
        textCol.addView(TextView(ctx).apply {
            text = subtitle
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
        })
        val sw = MaterialSwitch(ctx).apply {
            setOnCheckedChangeListener { _, isChecked ->
                if (!bindingState) onToggle(isChecked)
            }
        }
        row.addView(textCol)
        row.addView(sw)
        parent.addView(row)
        return sw
    }
}
