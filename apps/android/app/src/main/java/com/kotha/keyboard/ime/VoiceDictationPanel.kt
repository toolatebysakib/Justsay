package com.kotha.keyboard.ime

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.text.method.ScrollingMovementMethod
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import com.kotha.keyboard.R
import com.kotha.keyboard.core.TranscriptionMode
import kotlin.math.sin

class VoiceDictationPanel(context: Context) : LinearLayout(context) {

    interface Listener {
        fun onStopAndInsertClicked()
        fun onCancelDictationClicked()
        fun onUndoLastDictationClicked()
        fun onBackToKeyboardClicked()
        fun onToggleModeClicked()
        fun onFixBlockerClicked(needsPermission: Boolean)
    }

    var listener: Listener? = null

    private var colors = ImeColors.LIGHT
    private var currentMode = TranscriptionMode.SMART
    private var activeSlot = 1
    private var isListening = false
    private var canUndo = false
    private var blockerRequiresPermission = false

    private val keySlotBadge: TextView
    private val statusLabel: TextView
    private val modeToggleChip: TextView
    private val closeBtn: ImageButton

    private val contentStack: FrameLayout
    private val activeLayout: LinearLayout
    private val blockerLayout: LinearLayout
    private val blockerTitle: TextView
    private val blockerSubtitle: TextView
    private val blockerActionBtn: TextView

    private val waveformView: WaveformView
    private val transcriptPreview: TextView
    private val micOrbView: MicOrbView

    private val cancelBtn: TextView
    private val undoBtn: TextView
    private val doneBtn: TextView
    private val keyboardBtn: ImageButton

    init {
        orientation = VERTICAL
        layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, dp(256))
        setPadding(dp(12), dp(8), dp(12), dp(8))

        // Header bar
        val header = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, dp(34))
        }

        keySlotBadge = TextView(context).apply {
            text = "K1"
            typeface = Typeface.DEFAULT_BOLD
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 11.5f)
            setPadding(dp(8), dp(3), dp(8), dp(3))
            gravity = Gravity.CENTER
            layoutParams = LayoutParams(LayoutParams.WRAP_CONTENT, dp(24))
        }

        statusLabel = TextView(context).apply {
            text = "Listening…"
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
            typeface = Typeface.DEFAULT_BOLD
            setPadding(dp(8), 0, dp(8), 0)
            maxLines = 1
            layoutParams = LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f)
        }

        modeToggleChip = TextView(context).apply {
            text = "SMART"
            typeface = Typeface.DEFAULT_BOLD
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 11.5f)
            setPadding(dp(10), dp(3), dp(10), dp(3))
            gravity = Gravity.CENTER
            layoutParams = LayoutParams(LayoutParams.WRAP_CONTENT, dp(26)).apply {
                marginEnd = dp(6)
            }
            setOnClickListener { listener?.onToggleModeClicked() }
        }

        closeBtn = ImageButton(context).apply {
            setImageResource(R.drawable.ic_close)
            scaleType = ImageView.ScaleType.CENTER_INSIDE
            setBackgroundColor(Color.TRANSPARENT)
            contentDescription = "Back to Keyboard"
            setPadding(dp(6), dp(6), dp(6), dp(6))
            layoutParams = LayoutParams(dp(32), dp(32))
            setOnClickListener { listener?.onBackToKeyboardClicked() }
        }

        header.addView(keySlotBadge)
        header.addView(statusLabel)
        header.addView(modeToggleChip)
        header.addView(closeBtn)

        // Center area (active dictation vs permission/key blocker)
        contentStack = FrameLayout(context).apply {
            layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f)
        }

        activeLayout = LinearLayout(context).apply {
            orientation = VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            layoutParams = FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT
            )
        }

        waveformView = WaveformView(context).apply {
            layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, dp(42)).apply {
                topMargin = dp(4)
            }
        }

        transcriptPreview = TextView(context).apply {
            text = "Speak in Bangla or English…"
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
            gravity = Gravity.CENTER
            maxLines = 3
            movementMethod = ScrollingMovementMethod()
            setPadding(dp(10), dp(6), dp(10), dp(6))
            layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f).apply {
                topMargin = dp(4)
                bottomMargin = dp(4)
            }
        }

        micOrbView = MicOrbView(context).apply {
            layoutParams = LayoutParams(dp(72), dp(72))
            setOnClickListener { listener?.onStopAndInsertClicked() }
        }

        activeLayout.addView(waveformView)
        activeLayout.addView(transcriptPreview)
        activeLayout.addView(micOrbView)

        blockerLayout = LinearLayout(context).apply {
            orientation = VERTICAL
            gravity = Gravity.CENTER
            visibility = View.GONE
            setPadding(dp(16), dp(12), dp(16), dp(12))
            layoutParams = FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT
            )
        }
        blockerTitle = TextView(context).apply {
            text = "Setup needed"
            typeface = Typeface.DEFAULT_BOLD
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
            gravity = Gravity.CENTER
        }
        blockerSubtitle = TextView(context).apply {
            text = ""
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
            gravity = Gravity.CENTER
            setPadding(0, dp(6), 0, dp(12))
        }
        blockerActionBtn = TextView(context).apply {
            text = "Open Setup"
            typeface = Typeface.DEFAULT_BOLD
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13.5f)
            setPadding(dp(18), dp(9), dp(18), dp(9))
            gravity = Gravity.CENTER
            setOnClickListener { listener?.onFixBlockerClicked(blockerRequiresPermission) }
        }
        blockerLayout.addView(blockerTitle)
        blockerLayout.addView(blockerSubtitle)
        blockerLayout.addView(blockerActionBtn)

        contentStack.addView(activeLayout)
        contentStack.addView(blockerLayout)

        // Bottom controls
        val bottomRow = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, dp(42)).apply {
                topMargin = dp(4)
            }
        }

        cancelBtn = createFooterButton("Cancel") { listener?.onCancelDictationClicked() }
        undoBtn = createFooterButton("Undo") { listener?.onUndoLastDictationClicked() }
        doneBtn = createFooterButton("Done • Insert") { listener?.onStopAndInsertClicked() }
        keyboardBtn = ImageButton(context).apply {
            setImageResource(R.drawable.ic_keyboard)
            scaleType = ImageView.ScaleType.CENTER_INSIDE
            contentDescription = "Keyboard"
            setPadding(dp(8), dp(8), dp(8), dp(8))
            layoutParams = LayoutParams(dp(42), dp(36)).apply {
                marginStart = dp(6)
            }
            setOnClickListener { listener?.onBackToKeyboardClicked() }
        }

        bottomRow.addView(cancelBtn, LayoutParams(0, dp(36), 1f).apply { marginEnd = dp(6) })
        bottomRow.addView(undoBtn, LayoutParams(0, dp(36), 0.9f).apply { marginEnd = dp(6) })
        bottomRow.addView(doneBtn, LayoutParams(0, dp(36), 1.4f))
        bottomRow.addView(keyboardBtn)

        addView(header)
        addView(contentStack)
        addView(bottomRow)

        applyTheme(ImeColors.LIGHT)
    }

    fun applyTheme(theme: ImeColors) {
        colors = theme
        setBackgroundColor(theme.keyboardBg)

        keySlotBadge.setTextColor(Color.WHITE)
        keySlotBadge.background = pillDrawable(theme.green)

        statusLabel.setTextColor(theme.keyText)
        modeToggleChip.setTextColor(theme.chipText)
        modeToggleChip.background = pillDrawable(theme.chipActiveBg)
        closeBtn.setColorFilter(theme.hintText)

        waveformView.applyTheme(theme)
        transcriptPreview.setTextColor(theme.keyText)
        transcriptPreview.background = pillDrawable(theme.keyBg, radiusDp = 12)
        micOrbView.applyTheme(theme)

        blockerTitle.setTextColor(theme.keyText)
        blockerSubtitle.setTextColor(theme.hintText)
        blockerActionBtn.setTextColor(Color.WHITE)
        blockerActionBtn.background = pillDrawable(theme.vermilion)

        cancelBtn.setTextColor(theme.keyText)
        cancelBtn.background = pillDrawable(theme.modifierKeyBg)

        updateUndoStyle()

        doneBtn.setTextColor(Color.WHITE)
        doneBtn.background = pillDrawable(theme.vermilion)

        keyboardBtn.setColorFilter(theme.keyText)
        keyboardBtn.background = pillDrawable(theme.modifierKeyBg)
    }

    fun showBlocker(title: String, subtitle: String, actionLabel: String, needsPermission: Boolean) {
        blockerRequiresPermission = needsPermission
        activeLayout.visibility = View.GONE
        blockerLayout.visibility = View.VISIBLE
        blockerTitle.text = title
        blockerSubtitle.text = subtitle
        blockerActionBtn.text = actionLabel
        statusLabel.text = "Setup Required"
        doneBtn.isEnabled = false
        doneBtn.alpha = 0.45f
    }

    fun showActiveDictation(slot: Int, mode: TranscriptionMode, statusText: String) {
        blockerLayout.visibility = View.GONE
        activeLayout.visibility = View.VISIBLE
        activeSlot = slot
        currentMode = mode
        isListening = true
        keySlotBadge.text = "K$slot"
        keySlotBadge.background = pillDrawable(colors.green)
        modeToggleChip.text = mode.wireValue
        statusLabel.text = statusText
        transcriptPreview.text = "Speak naturally in Bangla or English…"
        waveformView.reset()
        micOrbView.setListening(true)
        doneBtn.isEnabled = true
        doneBtn.alpha = 1f
    }

    fun updateSlot(slot: Int, statusText: String, recovering: Boolean = false) {
        activeSlot = slot
        keySlotBadge.text = "K$slot"
        keySlotBadge.background = pillDrawable(if (recovering) colors.amber else colors.green)
        statusLabel.text = statusText
    }

    fun updateStatus(statusText: String) {
        statusLabel.text = statusText
    }

    fun updateTranscriptPreview(text: String) {
        transcriptPreview.text = if (text.isBlank()) "Speak naturally in Bangla or English…" else text
    }

    fun updateAudioLevels(rmsNormalized: Float, bands24: FloatArray) {
        waveformView.updateLevels(bands24)
        micOrbView.setRms(rmsNormalized)
    }

    fun setIdleAfterCompletion(statusText: String, finalPreview: String, allowUndo: Boolean) {
        isListening = false
        canUndo = allowUndo
        statusLabel.text = statusText
        if (finalPreview.isNotBlank()) {
            transcriptPreview.text = finalPreview
        }
        micOrbView.setListening(false)
        waveformView.reset()
        updateUndoStyle()
    }

    fun setCanUndo(allowUndo: Boolean) {
        canUndo = allowUndo
        updateUndoStyle()
    }

    fun setTranscriptionMode(mode: TranscriptionMode) {
        currentMode = mode
        modeToggleChip.text = mode.wireValue
    }

    private fun updateUndoStyle() {
        undoBtn.isEnabled = canUndo
        undoBtn.alpha = if (canUndo) 1f else 0.4f
        undoBtn.setTextColor(colors.keyText)
        undoBtn.background = pillDrawable(colors.modifierKeyBg)
    }

    private fun createFooterButton(label: String, onClick: () -> Unit): TextView =
        TextView(context).apply {
            text = label
            gravity = Gravity.CENTER
            typeface = Typeface.DEFAULT_BOLD
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
            setOnClickListener { onClick() }
        }

    private fun pillDrawable(color: Int, radiusDp: Int = 18) = GradientDrawable().apply {
        cornerRadius = dp(radiusDp).toFloat()
        setColor(color)
    }

    private fun dp(value: Int): Int =
        (value * resources.displayMetrics.density).toInt()

    private inner class MicOrbView(context: Context) : View(context) {
        private val ringPaint = Paint(Paint.ANTI_ALIAS_FLAG)
        private val corePaint = Paint(Paint.ANTI_ALIAS_FLAG)
        private val iconPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.WHITE
            style = Paint.Style.FILL
        }

        private var vermilionColor = Color.parseColor("#D94E34")
        private var rms = 0f
        private var listening = false
        private var phase = 0f

        private val pulseRunnable = object : Runnable {
            override fun run() {
                if (!listening) return
                phase += 0.14f
                invalidate()
                postDelayed(this, 33L)
            }
        }

        fun applyTheme(theme: ImeColors) {
            vermilionColor = theme.vermilion
            invalidate()
        }

        fun setRms(value: Float) {
            rms = rms * 0.4f + value.coerceIn(0f, 1f) * 0.6f
            invalidate()
        }

        fun setListening(active: Boolean) {
            listening = active
            removeCallbacks(pulseRunnable)
            if (active) {
                post(pulseRunnable)
            } else {
                rms = 0f
                invalidate()
            }
        }

        override fun onDetachedFromWindow() {
            removeCallbacks(pulseRunnable)
            super.onDetachedFromWindow()
        }

        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            val cx = width / 2f
            val cy = height / 2f
            val maxR = (minOf(width, height) / 2f) - dp(2)
            val coreR = maxR * 0.68f

            if (listening) {
                val breath = ((sin(phase.toDouble()).toFloat() + 1f) * 0.5f) * 0.15f
                val pulseFactor = (rms * 0.35f + breath).coerceIn(0f, 0.32f)
                val ringR = coreR + (maxR - coreR) * (0.4f + pulseFactor * 1.8f)
                ringPaint.color = Color.argb(
                    (75 + (rms * 110).toInt()).coerceIn(40, 180),
                    Color.red(vermilionColor),
                    Color.green(vermilionColor),
                    Color.blue(vermilionColor)
                )
                canvas.drawCircle(cx, cy, ringR.coerceAtMost(maxR), ringPaint)
            }

            corePaint.color = vermilionColor
            canvas.drawCircle(cx, cy, coreR, corePaint)

            if (listening) {
                // Draw clean white rounded stop square inside vermilion orb
                val half = coreR * 0.34f
                canvas.drawRoundRect(
                    cx - half,
                    cy - half,
                    cx + half,
                    cy + half,
                    dp(4).toFloat(),
                    dp(4).toFloat(),
                    iconPaint
                )
            } else {
                // Draw simple mic capsule
                val w = coreR * 0.24f
                val h = coreR * 0.42f
                canvas.drawRoundRect(cx - w, cy - h, cx + w, cy + h * 0.55f, w, w, iconPaint)
            }
        }
    }
}
