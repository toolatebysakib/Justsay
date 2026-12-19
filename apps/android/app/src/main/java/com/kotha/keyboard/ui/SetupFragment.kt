package com.kotha.keyboard.ui

import android.Manifest
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.Typeface
import android.os.Bundle
import android.provider.Settings
import android.util.TypedValue
import android.view.Gravity
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.InputMethodManager
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.core.content.ContextCompat
import androidx.fragment.app.Fragment
import com.google.android.material.button.MaterialButton
import com.google.android.material.chip.Chip
import com.google.android.material.chip.ChipGroup
import com.google.android.material.snackbar.Snackbar
import com.google.android.material.textfield.TextInputEditText
import com.google.android.material.textfield.TextInputLayout
import com.kotha.keyboard.KothaApp
import com.kotha.keyboard.R

class SetupFragment : Fragment(), MainActivity.RefreshableTab {

    private lateinit var statusBanner: TextView
    private lateinit var step1Badge: TextView
    private lateinit var step1Btn: MaterialButton
    private lateinit var step2Badge: TextView
    private lateinit var step2Btn: MaterialButton
    private lateinit var step3Badge: TextView
    private lateinit var step3Btn: MaterialButton
    private lateinit var keyStatusChip: TextView
    private lateinit var playgroundInput: TextInputEditText

    override fun onCreateView(
        inflater: LayoutInflater,
        container: ViewGroup?,
        savedInstanceState: Bundle?
    ): View {
        val ctx = requireContext()
        val pad = UiHelpers.dp(ctx, 16)

        val scroll = ScrollView(ctx).apply {
            isFillViewport = true
        }
        val root = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
        }

        // Status Hero Banner
        val heroCard = UiHelpers.createCard(ctx, bottomMarginDp = 14)
        val heroInner = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
        }
        val titleRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val heroTitle = TextView(ctx).apply {
            text = "Kotha Keyboard Setup"
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 18f)
            typeface = Typeface.DEFAULT_BOLD
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        }
        keyStatusChip = TextView(ctx).apply {
            text = "0/5 Keys"
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            typeface = Typeface.DEFAULT_BOLD
            setPadding(UiHelpers.dp(ctx, 10), UiHelpers.dp(ctx, 4), UiHelpers.dp(ctx, 10), UiHelpers.dp(ctx, 4))
            setOnClickListener {
                (activity as? MainActivity)?.navigateToTab(R.id.nav_keys)
            }
        }
        titleRow.addView(heroTitle)
        titleRow.addView(keyStatusChip)

        statusBanner = TextView(ctx).apply {
            text = "Complete the 3 quick steps below to enable Avro Bangla & Gemini Voice Dictation."
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13.5f)
            setPadding(0, UiHelpers.dp(ctx, 6), 0, 0)
        }
        heroInner.addView(titleRow)
        heroInner.addView(statusBanner)
        heroCard.addView(heroInner)
        root.addView(heroCard)

        // Interactive 3-Step Setup Card
        val stepsCard = UiHelpers.createCard(ctx, bottomMarginDp = 14)
        val stepsInner = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
        }

        val step1Row = createStepRow(
            ctx,
            stepNum = "1",
            title = "Enable Kotha Keyboard",
            subtitle = "Turn on Kotha Keyboard in Android Language & Input settings.",
            buttonText = "Enable",
            onClick = {
                startActivity(Intent(Settings.ACTION_INPUT_METHOD_SETTINGS))
            }
        )
        step1Badge = step1Row.first
        step1Btn = step1Row.second
        stepsInner.addView(step1Row.third)
        stepsInner.addView(UiHelpers.spacer(ctx, 12))

        val step2Row = createStepRow(
            ctx,
            stepNum = "2",
            title = "Switch Input Method to Kotha",
            subtitle = "Select Kotha Keyboard as your active Android keyboard.",
            buttonText = "Switch",
            onClick = {
                val imm = ctx.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
                imm?.showInputMethodPicker()
            }
        )
        step2Badge = step2Row.first
        step2Btn = step2Row.second
        stepsInner.addView(step2Row.third)
        stepsInner.addView(UiHelpers.spacer(ctx, 12))

        val step3Row = createStepRow(
            ctx,
            stepNum = "3",
            title = "Grant Microphone Permission",
            subtitle = "Allow RECORD_AUDIO for Gemini Transcribe Live 1 dictation.",
            buttonText = "Allow Mic",
            onClick = {
                (activity as? MainActivity)?.requestMicPermission()
            }
        )
        step3Badge = step3Row.first
        step3Btn = step3Row.second
        stepsInner.addView(step3Row.third)

        stepsCard.addView(stepsInner)
        root.addView(stepsCard)

        // Test Dictation & Bangla Typing Playground
        val playCard = UiHelpers.createCard(ctx, bottomMarginDp = 16)
        val playInner = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
        }
        val playTitle = TextView(ctx).apply {
            text = "Dictation & Bangla Avro Playground"
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 16f)
            typeface = Typeface.DEFAULT_BOLD
        }
        val playDesc = TextView(ctx).apply {
            text = "Tap below to open Kotha Keyboard. Try typing \"ami banglay kotha boli\" or tap the vermilion Gemini Mic!"
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
            setPadding(0, UiHelpers.dp(ctx, 4), 0, UiHelpers.dp(ctx, 10))
        }

        val inputLayout = TextInputLayout(ctx).apply {
            hint = "Test Bangla Avro typing or live voice dictation…"
            boxBackgroundMode = TextInputLayout.BOX_BACKGROUND_OUTLINE
        }
        playgroundInput = TextInputEditText(ctx).apply {
            minLines = 3
            maxLines = 6
            gravity = Gravity.TOP or Gravity.START
        }
        inputLayout.addView(playgroundInput)

        val btnRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.END
            setPadding(0, UiHelpers.dp(ctx, 10), 0, UiHelpers.dp(ctx, 6))
        }
        val clearBtn = MaterialButton(ctx, null, com.google.android.material.R.attr.materialButtonOutlinedStyle).apply {
            text = "Clear"
            setOnClickListener { playgroundInput.setText("") }
        }
        val copyBtn = MaterialButton(ctx).apply {
            text = "Copy Text"
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply {
                marginStart = UiHelpers.dp(ctx, 8)
            }
            setOnClickListener {
                val txt = playgroundInput.text?.toString().orEmpty()
                val cm = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
                cm?.setPrimaryClip(ClipData.newPlainText("Kotha Playground", txt))
                Snackbar.make(root, "Copied playground text", Snackbar.LENGTH_SHORT).show()
            }
        }
        btnRow.addView(clearBtn)
        btnRow.addView(copyBtn)

        val cheatLabel = TextView(ctx).apply {
            text = "Quick Avro Examples"
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            typeface = Typeface.DEFAULT_BOLD
            setPadding(0, UiHelpers.dp(ctx, 4), 0, UiHelpers.dp(ctx, 4))
        }
        val cheatGroup = ChipGroup(ctx).apply {
            isSingleSelection = false
        }
        listOf(
            "ami → আমি",
            "bangla → বাংলা",
            "kotha → কথা",
            "prothom → প্রথম",
            "kShoma → ক্ষমা",
            "bangladesh → বাংলাদেশ"
        ).forEach { sample ->
            val chip = Chip(ctx).apply {
                text = sample
                isClickable = false
                setEnsureMinTouchTargetSize(false)
            }
            cheatGroup.addView(chip)
        }

        playInner.addView(playTitle)
        playInner.addView(playDesc)
        playInner.addView(inputLayout)
        playInner.addView(btnRow)
        playInner.addView(cheatLabel)
        playInner.addView(cheatGroup)
        playCard.addView(playInner)
        root.addView(playCard)

        scroll.addView(root)
        return scroll
    }

    override fun onResume() {
        super.onResume()
        refreshState()
    }

    override fun refreshState() {
        if (!isAdded || !::step1Badge.isInitialized) return
        val ctx = requireContext()
        val app = ctx.applicationContext as KothaApp

        val enabled = isKothaEnabled(ctx)
        val selected = isKothaSelected(ctx)
        val micGranted = ContextCompat.checkSelfPermission(
            ctx,
            Manifest.permission.RECORD_AUDIO
        ) == PackageManager.PERMISSION_GRANTED
        val keysReady = app.keyPoolManager.configuredCount()

        updateStepBadge(step1Badge, step1Btn, enabled, doneLabel = "Enabled", todoLabel = "Enable")
        updateStepBadge(step2Badge, step2Btn, selected, doneLabel = "Active", todoLabel = "Switch")
        updateStepBadge(step3Badge, step3Btn, micGranted, doneLabel = "Granted", todoLabel = "Allow Mic")

        val green = ContextCompat.getColor(ctx, R.color.kotha_green)
        val amber = ContextCompat.getColor(ctx, R.color.kotha_amber)

        keyStatusChip.text = "$keysReady/5 Keys"
        keyStatusChip.setTextColor(Color.WHITE)
        keyStatusChip.background = UiHelpers.pillBg(ctx, if (keysReady > 0) green else amber, 12)

        statusBanner.text = when {
            enabled && selected && micGranted && keysReady > 0 ->
                "All set! Kotha Keyboard is active and ready with $keysReady/5 Gemini keys."
            enabled && selected && micGranted ->
                "Keyboard & mic ready! Add at least 1 Google AI Studio key in the API Keys tab."
            else ->
                "Complete the steps below so you can use Bangla Avro & Gemini Live in any app."
        }
    }

    private fun updateStepBadge(
        badge: TextView,
        btn: MaterialButton,
        done: Boolean,
        doneLabel: String,
        todoLabel: String
    ) {
        val ctx = requireContext()
        val green = ContextCompat.getColor(ctx, R.color.kotha_green)
        val outline = UiHelpers.attrColor(ctx, com.google.android.material.R.attr.colorOutline, Color.GRAY)
        if (done) {
            badge.text = "✓"
            badge.setTextColor(Color.WHITE)
            badge.background = UiHelpers.pillBg(ctx, green, 14)
            btn.text = doneLabel
            btn.alpha = 0.75f
        } else {
            badge.text = badge.tag?.toString() ?: "•"
            badge.setTextColor(Color.WHITE)
            badge.background = UiHelpers.pillBg(ctx, outline, 14)
            btn.text = todoLabel
            btn.alpha = 1f
        }
    }

    private fun isKothaEnabled(ctx: Context): Boolean {
        val imm = ctx.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager ?: return false
        return imm.enabledInputMethodList.any { it.packageName == ctx.packageName }
    }

    private fun isKothaSelected(ctx: Context): Boolean {
        val current = Settings.Secure.getString(
            ctx.contentResolver,
            Settings.Secure.DEFAULT_INPUT_METHOD
        ).orEmpty()
        return current.startsWith("${ctx.packageName}/")
    }

    private fun createStepRow(
        ctx: Context,
        stepNum: String,
        title: String,
        subtitle: String,
        buttonText: String,
        onClick: () -> Unit
    ): Triple<TextView, MaterialButton, LinearLayout> {
        val row = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }

        val badge = TextView(ctx).apply {
            tag = stepNum
            text = stepNum
            gravity = Gravity.CENTER
            typeface = Typeface.DEFAULT_BOLD
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
            setTextColor(Color.WHITE)
            layoutParams = LinearLayout.LayoutParams(
                UiHelpers.dp(ctx, 28),
                UiHelpers.dp(ctx, 28)
            )
        }

        val textCol = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(UiHelpers.dp(ctx, 12), 0, UiHelpers.dp(ctx, 8), 0)
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        }
        val titleTv = TextView(ctx).apply {
            text = title
            typeface = Typeface.DEFAULT_BOLD
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 14.5f)
        }
        val subTv = TextView(ctx).apply {
            text = subtitle
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
        }
        textCol.addView(titleTv)
        textCol.addView(subTv)

        val btn = MaterialButton(ctx).apply {
            text = buttonText
            setOnClickListener { onClick() }
        }

        row.addView(badge)
        row.addView(textCol)
        row.addView(btn)
        return Triple(badge, btn, row)
    }
}
