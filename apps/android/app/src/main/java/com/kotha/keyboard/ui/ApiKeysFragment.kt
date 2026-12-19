package com.kotha.keyboard.ui

import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.os.Bundle
import android.text.InputType
import android.util.TypedValue
import android.view.Gravity
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.core.content.ContextCompat
import androidx.fragment.app.Fragment
import androidx.lifecycle.lifecycleScope
import com.google.android.material.button.MaterialButton
import com.google.android.material.button.MaterialButtonToggleGroup
import com.google.android.material.dialog.MaterialAlertDialogBuilder
import com.google.android.material.materialswitch.MaterialSwitch
import com.google.android.material.snackbar.Snackbar
import com.google.android.material.textfield.TextInputEditText
import com.google.android.material.textfield.TextInputLayout
import com.kotha.keyboard.KothaApp
import com.kotha.keyboard.R
import com.kotha.keyboard.core.ApiKeyPublicInfo
import com.kotha.keyboard.core.KeyHealth
import com.kotha.keyboard.core.MAX_API_KEYS
import com.kotha.keyboard.core.RotationStrategy
import kotlinx.coroutines.launch

class ApiKeysFragment : Fragment(), MainActivity.RefreshableTab {

    private lateinit var rootContainer: LinearLayout
    private lateinit var summaryTv: TextView
    private lateinit var strategyGroup: MaterialButtonToggleGroup
    private lateinit var testAllBtn: MaterialButton
    private lateinit var slotsContainer: LinearLayout

    private var testingAll = false
    private val testingSlots = mutableSetOf<Int>()

    override fun onCreateView(
        inflater: LayoutInflater,
        container: ViewGroup?,
        savedInstanceState: Bundle?
    ): View {
        val ctx = requireContext()
        val pad = UiHelpers.dp(ctx, 16)

        val scroll = ScrollView(ctx).apply { isFillViewport = true }
        rootContainer = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
        }

        // Strategy + Test All Header Card
        val headerCard = UiHelpers.createCard(ctx, bottomMarginDp = 14)
        val headerInner = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
        }

        val topRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val titleCol = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        }
        val titleTv = TextView(ctx).apply {
            text = "5-Key Gemini Vault"
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 17f)
            typeface = Typeface.DEFAULT_BOLD
        }
        summaryTv = TextView(ctx).apply {
            text = "0/5 keys configured • Keystore AES-GCM encrypted"
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
            setPadding(0, UiHelpers.dp(ctx, 2), 0, 0)
        }
        titleCol.addView(titleTv)
        titleCol.addView(summaryTv)

        testAllBtn = MaterialButton(ctx).apply {
            text = "Test All 5"
            setOnClickListener { runTestAll() }
        }
        topRow.addView(titleCol)
        topRow.addView(testAllBtn)

        val stratLabel = TextView(ctx).apply {
            text = "Rotation Strategy (supports AQ. and AIza keys)"
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            typeface = Typeface.DEFAULT_BOLD
            setPadding(0, UiHelpers.dp(ctx, 12), 0, UiHelpers.dp(ctx, 6))
        }

        strategyGroup = MaterialButtonToggleGroup(ctx).apply {
            isSingleSelection = true
            isSelectionRequired = true
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            )
        }
        val btnHealth = createStrategyBtn(ctx, R.id.strat_healthiest, "Healthiest")
        val btnRr = createStrategyBtn(ctx, R.id.strat_round_robin, "Round Robin")
        val btnPrio = createStrategyBtn(ctx, R.id.strat_priority, "Priority")
        strategyGroup.addView(btnHealth)
        strategyGroup.addView(btnRr)
        strategyGroup.addView(btnPrio)

        strategyGroup.addOnButtonCheckedListener { _, checkedId, isChecked ->
            if (!isChecked) return@addOnButtonCheckedListener
            val strat = when (checkedId) {
                R.id.strat_round_robin -> RotationStrategy.ROUND_ROBIN
                R.id.strat_priority -> RotationStrategy.PRIORITY
                else -> RotationStrategy.HEALTHIEST
            }
            (ctx.applicationContext as KothaApp).keyPoolManager.setStrategy(strat)
        }

        headerInner.addView(topRow)
        headerInner.addView(stratLabel)
        headerInner.addView(strategyGroup)
        headerCard.addView(headerInner)
        rootContainer.addView(headerCard)

        slotsContainer = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
        }
        rootContainer.addView(slotsContainer)

        scroll.addView(rootContainer)
        return scroll
    }

    override fun onResume() {
        super.onResume()
        refreshState()
    }

    override fun refreshState() {
        if (!isAdded || !::slotsContainer.isInitialized) return
        val ctx = requireContext()
        val app = ctx.applicationContext as KothaApp
        val poolMgr = app.keyPoolManager
        val summaries = poolMgr.publicSummaries()
        val count = poolMgr.configuredCount()

        summaryTv.text = "$count/5 keys active • AES-256-GCM Keystore encrypted"
        testAllBtn.isEnabled = !testingAll && summaries.any { it.hasKey }
        testAllBtn.text = if (testingAll) "Testing…" else "Test All 5"

        val checkId = when (poolMgr.strategy()) {
            RotationStrategy.ROUND_ROBIN -> R.id.strat_round_robin
            RotationStrategy.PRIORITY -> R.id.strat_priority
            RotationStrategy.HEALTHIEST -> R.id.strat_healthiest
        }
        if (strategyGroup.checkedButtonId != checkId) {
            strategyGroup.check(checkId)
        }

        slotsContainer.removeAllViews()
        for (info in summaries) {
            slotsContainer.addView(buildSlotCard(ctx, info))
        }
    }

    private fun buildSlotCard(ctx: Context, info: ApiKeyPublicInfo): View {
        val card = UiHelpers.createCard(ctx, bottomMarginDp = 12)
        val pad = UiHelpers.dp(ctx, 14)
        val inner = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
        }

        // Top row: [K1] Label + Format + Health Pill + Switch
        val topRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }

        val slotBadge = TextView(ctx).apply {
            text = "K${info.slot}"
            typeface = Typeface.DEFAULT_BOLD
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            setTextColor(Color.WHITE)
            gravity = Gravity.CENTER
            background = UiHelpers.pillBg(
                ctx,
                ContextCompat.getColor(ctx, R.color.kotha_vermilion),
                10
            )
            setPadding(UiHelpers.dp(ctx, 8), UiHelpers.dp(ctx, 3), UiHelpers.dp(ctx, 8), UiHelpers.dp(ctx, 3))
        }

        val labelTv = TextView(ctx).apply {
            text = info.label
            typeface = Typeface.DEFAULT_BOLD
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
            setPadding(UiHelpers.dp(ctx, 10), 0, UiHelpers.dp(ctx, 8), 0)
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        }

        val healthPill = TextView(ctx).apply {
            val (txt, colorRes) = when {
                !info.hasKey -> "Empty" to android.R.color.darker_gray
                info.health == KeyHealth.HEALTHY -> "Healthy" to R.color.kotha_green
                info.health == KeyHealth.COOLDOWN -> "Cooldown ${info.cooldownRemainingSecs}s" to R.color.kotha_amber
                info.health == KeyHealth.INVALID -> "Invalid" to R.color.kotha_red
                else -> "Untested" to R.color.kotha_blue
            }
            text = txt
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 11.5f)
            typeface = Typeface.DEFAULT_BOLD
            setTextColor(Color.WHITE)
            background = UiHelpers.pillBg(ctx, ContextCompat.getColor(ctx, colorRes), 10)
            setPadding(UiHelpers.dp(ctx, 8), UiHelpers.dp(ctx, 3), UiHelpers.dp(ctx, 8), UiHelpers.dp(ctx, 3))
        }

        val enableSwitch = MaterialSwitch(ctx).apply {
            isChecked = info.enabled
            isEnabled = info.hasKey
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply {
                marginStart = UiHelpers.dp(ctx, 8)
            }
            setOnCheckedChangeListener { _, checked ->
                val app = ctx.applicationContext as KothaApp
                val raw = app.keyPoolManager.rawKeyForSlot(info.slot).orEmpty()
                app.keyPoolManager.setSlotKey(info.slot, raw, info.label, checked)
                refreshState()
            }
        }

        topRow.addView(slotBadge)
        topRow.addView(labelTv)
        topRow.addView(healthPill)
        topRow.addView(enableSwitch)

        // Masked key + metrics line
        val keyLine = TextView(ctx).apply {
            text = if (info.hasKey) {
                "${info.maskedKey}  •  ${info.keyFormat}"
            } else {
                "No API key configured in Slot #${info.slot}"
            }
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
            typeface = Typeface.MONOSPACE
            setPadding(0, UiHelpers.dp(ctx, 8), 0, UiHelpers.dp(ctx, 4))
        }

        val statsLine = TextView(ctx).apply {
            val rtt = info.latencyEmaMs?.let { "$it ms RTT" } ?: "No RTT yet"
            text = if (info.hasKey) {
                "$rtt  •  OK: ${info.successCount}  •  Err: ${info.errorCount}"
            } else {
                "Tap Add Key to paste an AQ. or AIza Google AI Studio key"
            }
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
        }

        inner.addView(topRow)
        inner.addView(keyLine)
        inner.addView(statsLine)

        if (!info.lastError.isNullOrBlank()) {
            val errTv = TextView(ctx).apply {
                text = "Last error: ${info.lastError}"
                setTextColor(ContextCompat.getColor(ctx, R.color.kotha_red))
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
                setPadding(0, UiHelpers.dp(ctx, 4), 0, 0)
            }
            inner.addView(errTv)
        }

        // Action Buttons row: Edit/Add, Test, Clear
        val btnRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.END
            setPadding(0, UiHelpers.dp(ctx, 10), 0, 0)
        }

        val clearBtn = MaterialButton(ctx, null, com.google.android.material.R.attr.materialButtonOutlinedStyle).apply {
            text = "Clear"
            isEnabled = info.hasKey
            setOnClickListener {
                (ctx.applicationContext as KothaApp).keyPoolManager.clearSlot(info.slot)
                refreshState()
            }
        }

        val testBtn = MaterialButton(ctx, null, com.google.android.material.R.attr.materialButtonOutlinedStyle).apply {
            val isTestingThis = testingSlots.contains(info.slot)
            text = if (isTestingThis) "Testing…" else "Test"
            isEnabled = info.hasKey && !isTestingThis
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply {
                marginStart = UiHelpers.dp(ctx, 8)
            }
            setOnClickListener { runSingleTest(info.slot) }
        }

        val editBtn = MaterialButton(ctx).apply {
            text = if (info.hasKey) "Edit" else "Add Key"
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply {
                marginStart = UiHelpers.dp(ctx, 8)
            }
            setOnClickListener { showEditKeyDialog(ctx, info) }
        }

        btnRow.addView(clearBtn)
        btnRow.addView(testBtn)
        btnRow.addView(editBtn)
        inner.addView(btnRow)

        card.addView(inner)
        return card
    }

    private fun showEditKeyDialog(ctx: Context, info: ApiKeyPublicInfo) {
        val app = ctx.applicationContext as KothaApp
        val pad = UiHelpers.dp(ctx, 16)
        val container = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, UiHelpers.dp(ctx, 8), pad, 0)
        }

        val labelLayout = TextInputLayout(ctx).apply {
            hint = "Slot Label (e.g. Primary AQ)"
            boxBackgroundMode = TextInputLayout.BOX_BACKGROUND_OUTLINE
        }
        val labelEt = TextInputEditText(ctx).apply {
            setText(info.label)
        }
        labelLayout.addView(labelEt)

        val keyLayout = TextInputLayout(ctx).apply {
            hint = "Gemini API Key (AQ. or AIza)"
            boxBackgroundMode = TextInputLayout.BOX_BACKGROUND_OUTLINE
            endIconMode = TextInputLayout.END_ICON_PASSWORD_TOGGLE
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply {
                topMargin = UiHelpers.dp(ctx, 12)
            }
        }
        val keyEt = TextInputEditText(ctx).apply {
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            setText(app.keyPoolManager.rawKeyForSlot(info.slot).orEmpty())
        }
        keyLayout.addView(keyEt)

        container.addView(labelLayout)
        container.addView(keyLayout)

        MaterialAlertDialogBuilder(ctx)
            .setTitle("Slot K${info.slot} API Key")
            .setView(container)
            .setNegativeButton("Cancel", null)
            .setPositiveButton("Save") { _, _ ->
                val rawKey = keyEt.text?.toString().orEmpty().trim()
                val label = labelEt.text?.toString().orEmpty().trim().ifEmpty { "Key #${info.slot}" }
                if (rawKey.isEmpty()) {
                    app.keyPoolManager.clearSlot(info.slot)
                } else {
                    app.keyPoolManager.setSlotKey(info.slot, rawKey, label, true)
                }
                refreshState()
            }
            .show()
    }

    private fun runSingleTest(slot: Int) {
        val ctx = context ?: return
        val app = ctx.applicationContext as KothaApp
        testingSlots.add(slot)
        refreshState()

        viewLifecycleOwner.lifecycleScope.launch {
            val res = app.keyPoolManager.testSlot(slot)
            testingSlots.remove(slot)
            refreshState()
            view?.let { v ->
                val prefix = if (res.ok) "K$slot ✓" else "K$slot ✕"
                Snackbar.make(v, "$prefix ${res.message}", Snackbar.LENGTH_LONG).show()
            }
        }
    }

    private fun runTestAll() {
        val ctx = context ?: return
        val app = ctx.applicationContext as KothaApp
        val activeSlots = app.keyPoolManager.publicSummaries().filter { it.hasKey }.map { it.slot }
        if (activeSlots.isEmpty()) return

        testingAll = true
        testingSlots.addAll(activeSlots)
        refreshState()

        viewLifecycleOwner.lifecycleScope.launch {
            var passed = 0
            for (slot in activeSlots) {
                val res = app.keyPoolManager.testSlot(slot)
                if (res.ok) passed++
                testingSlots.remove(slot)
                refreshState()
            }
            testingAll = false
            refreshState()
            view?.let { v ->
                Snackbar.make(
                    v,
                    "Tested ${activeSlots.size} keys: $passed verified on gemini-transcribe-live-1",
                    Snackbar.LENGTH_LONG
                ).show()
            }
        }
    }

    private fun createStrategyBtn(ctx: Context, btnId: Int, label: String): MaterialButton =
        MaterialButton(ctx, null, com.google.android.material.R.attr.materialButtonOutlinedStyle).apply {
            id = btnId
            text = label
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        }
}
