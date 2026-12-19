package com.kotha.keyboard.ime

import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.text.TextUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.widget.HorizontalScrollView
import android.widget.ImageButton
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import com.kotha.keyboard.R
import com.kotha.keyboard.core.TranscriptionMode

class ToolbarView(context: Context) : LinearLayout(context) {

    interface Listener {
        fun onSuggestionClicked(candidate: String)
        fun onToggleLanguageClicked()
        fun onToggleModeClicked()
        fun onEmojiClicked()
        fun onPasteClicked()
        fun onSettingsClicked()
        fun onMicClicked()
    }

    var listener: Listener? = null

    private var colors: ImeColors = ImeColors.LIGHT
    private var isBangla: Boolean = true
    private var mode: TranscriptionMode = TranscriptionMode.SMART
    private var isDictating: Boolean = false
    private var currentCandidates: List<String> = emptyList()

    private val leftContainer: LinearLayout
    private val utilityStrip: HorizontalScrollView
    private val utilityRow: LinearLayout
    private val suggestionsRow: LinearLayout
    private val tickerText: TextView

    private val langChip: TextView
    private val modeChip: TextView
    private val emojiBtn: ImageButton
    private val pasteBtn: ImageButton
    private val settingsBtn: ImageButton
    private val micBtn: ImageButton

    init {
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        val padH = dp(8)
        val padV = dp(4)
        setPadding(padH, padV, padH, padV)
        layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, dp(48))

        leftContainer = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            layoutParams = LayoutParams(0, LayoutParams.MATCH_PARENT, 1f)
        }

        // 1) Utility strip (shown when not typing a composing Bangla word and not dictating)
        utilityStrip = HorizontalScrollView(context).apply {
            isHorizontalScrollBarEnabled = false
            layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT)
        }
        utilityRow = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }

        langChip = createChipView("বাংলা") {
            listener?.onToggleLanguageClicked()
        }
        modeChip = createChipView("SMART") {
            listener?.onToggleModeClicked()
        }
        emojiBtn = createIconButton(R.drawable.ic_emoji, "Emoji") {
            listener?.onEmojiClicked()
        }
        pasteBtn = createIconButton(R.drawable.ic_paste, "Paste") {
            listener?.onPasteClicked()
        }
        settingsBtn = createIconButton(R.drawable.ic_settings, "Settings") {
            listener?.onSettingsClicked()
        }

        utilityRow.addView(langChip)
        utilityRow.addView(space(dp(6)))
        utilityRow.addView(modeChip)
        utilityRow.addView(space(dp(6)))
        utilityRow.addView(emojiBtn)
        utilityRow.addView(space(dp(4)))
        utilityRow.addView(pasteBtn)
        utilityRow.addView(space(dp(4)))
        utilityRow.addView(settingsBtn)
        utilityStrip.addView(utilityRow)

        // 2) Suggestions strip (shown during Bangla phonetic composing)
        suggestionsRow = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            visibility = View.GONE
            layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT)
        }

        // 3) Live interim dictation ticker
        tickerText = TextView(context).apply {
            visibility = View.GONE
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.START
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13.5f)
            setPadding(dp(8), 0, dp(8), 0)
            gravity = Gravity.CENTER_VERTICAL
            layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT)
        }

        leftContainer.addView(utilityStrip)
        leftContainer.addView(suggestionsRow)
        leftContainer.addView(tickerText)

        micBtn = ImageButton(context).apply {
            setImageResource(R.drawable.ic_mic)
            scaleType = ImageView.ScaleType.CENTER_INSIDE
            contentDescription = "Kotha Gemini Voice Dictation"
            setPadding(dp(8), dp(8), dp(8), dp(8))
            layoutParams = LayoutParams(dp(40), dp(36)).apply {
                marginStart = dp(6)
            }
            setOnClickListener { listener?.onMicClicked() }
        }

        addView(leftContainer)
        addView(micBtn)
        applyTheme(ImeColors.LIGHT)
    }

    fun applyTheme(theme: ImeColors) {
        colors = theme
        setBackgroundColor(theme.toolbarBg)

        styleChip(langChip, highlighted = isBangla)
        styleChip(modeChip, highlighted = mode == TranscriptionMode.SMART)

        emojiBtn.setColorFilter(theme.hintText)
        pasteBtn.setColorFilter(theme.hintText)
        settingsBtn.setColorFilter(theme.hintText)

        tickerText.setTextColor(theme.keyText)

        micBtn.background = GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = dp(18).toFloat()
            setColor(if (isDictating) theme.vermilion else theme.vermilion)
        }
        micBtn.setColorFilter(Color.WHITE)

        renderSuggestions()
    }

    fun setLanguage(bangla: Boolean) {
        isBangla = bangla
        langChip.text = if (bangla) "বাং • Avro" else "EN"
        styleChip(langChip, highlighted = bangla)
    }

    fun setTranscriptionMode(transcriptionMode: TranscriptionMode) {
        mode = transcriptionMode
        modeChip.text = transcriptionMode.wireValue
        styleChip(modeChip, highlighted = transcriptionMode == TranscriptionMode.SMART)
    }

    fun setSuggestions(candidates: List<String>) {
        currentCandidates = candidates.take(3)
        if (isDictating) return
        if (currentCandidates.isEmpty()) {
            suggestionsRow.visibility = View.GONE
            utilityStrip.visibility = View.VISIBLE
            tickerText.visibility = View.GONE
        } else {
            utilityStrip.visibility = View.GONE
            tickerText.visibility = View.GONE
            suggestionsRow.visibility = View.VISIBLE
            renderSuggestions()
        }
    }

    fun setDictationState(dictating: Boolean, ticker: String = "") {
        isDictating = dictating
        if (dictating) {
            utilityStrip.visibility = View.GONE
            suggestionsRow.visibility = View.GONE
            tickerText.visibility = View.VISIBLE
            tickerText.text = ticker.ifBlank { "Listening with Gemini Live…" }
        } else {
            tickerText.visibility = View.GONE
            setSuggestions(currentCandidates)
        }
    }

    private fun renderSuggestions() {
        suggestionsRow.removeAllViews()
        if (currentCandidates.isEmpty()) return

        currentCandidates.forEachIndexed { idx, cand ->
            if (idx > 0) {
                val div = View(context).apply {
                    setBackgroundColor(colors.divider)
                    layoutParams = LayoutParams(dp(1), dp(20)).apply {
                        marginStart = dp(2)
                        marginEnd = dp(2)
                    }
                }
                suggestionsRow.addView(div)
            }
            val pill = TextView(context).apply {
                text = cand
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
                gravity = Gravity.CENTER
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
                typeface = if (idx == 0) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
                setTextColor(colors.keyText)
                setPadding(dp(10), dp(4), dp(10), dp(4))
                background = GradientDrawable().apply {
                    cornerRadius = dp(12).toFloat()
                    setColor(if (idx == 0) this@ToolbarView.colors.chipActiveBg else Color.TRANSPARENT)
                }
                layoutParams = LayoutParams(0, dp(34), 1f)
                setOnClickListener { listener?.onSuggestionClicked(cand) }
            }
            suggestionsRow.addView(pill)
        }
    }

    private fun createChipView(initialText: String, onClick: () -> Unit): TextView =
        TextView(context).apply {
            text = initialText
            gravity = Gravity.CENTER
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            typeface = Typeface.DEFAULT_BOLD
            setPadding(dp(10), dp(4), dp(10), dp(4))
            layoutParams = LayoutParams(LayoutParams.WRAP_CONTENT, dp(30))
            setOnClickListener { onClick() }
        }

    private fun styleChip(view: TextView, highlighted: Boolean) {
        view.setTextColor(colors.chipText)
        view.background = GradientDrawable().apply {
            cornerRadius = dp(15).toFloat()
            setColor(if (highlighted) this@ToolbarView.colors.chipActiveBg else this@ToolbarView.colors.chipBg)
        }
    }

    private fun createIconButton(iconRes: Int, desc: String, onClick: () -> Unit): ImageButton =
        ImageButton(context).apply {
            setImageResource(iconRes)
            contentDescription = desc
            scaleType = ImageView.ScaleType.CENTER_INSIDE
            setBackgroundColor(Color.TRANSPARENT)
            setPadding(dp(6), dp(6), dp(6), dp(6))
            layoutParams = LayoutParams(dp(34), dp(34))
            setOnClickListener { onClick() }
        }

    private fun space(widthPx: Int): View = View(context).apply {
        layoutParams = LayoutParams(widthPx, 1)
    }

    private fun dp(value: Int): Int =
        (value * resources.displayMetrics.density).toInt()
}
