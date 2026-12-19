package bd.sakibulhasan.justsay.ui

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.text.InputType
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.Switch
import android.widget.TextView
import android.widget.Toast
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import bd.sakibulhasan.justsay.JustsayApp
import bd.sakibulhasan.justsay.core.ApiKeyPool
import bd.sakibulhasan.justsay.core.TranscriptionMode
import bd.sakibulhasan.justsay.service.FloatingBallService
import bd.sakibulhasan.justsay.service.JustsayAccessibilityService

class MainActivity : AppCompatActivity() {

    private val app: JustsayApp
        get() = application as JustsayApp

    private lateinit var toggleBallBtn: Button
    private lateinit var micStatusText: TextView
    private lateinit var overlayStatusText: TextView
    private lateinit var accessStatusText: TextView
    private lateinit var modeSmartBtn: Button
    private lateinit var modeVerbatimBtn: Button
    private lateinit var lastTranscriptText: TextView

    private val micPermissionLauncher =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) {
            refreshStatus()
        }

    private val notifPermissionLauncher =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) {
            refreshStatus()
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val root = ScrollView(this).apply {
            setBackgroundColor(Color.parseColor("#F8F9FB"))
            isFillViewport = true
        }

        val container = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            val pad = dp(20)
            setPadding(pad, dp(28), pad, dp(36))
        }

        // Header: Justsay + subtle "by Sakib"
        val header = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = lpMatchWrap(bottom = 18)
        }
        header.addView(TextView(this).apply {
            text = "Justsay"
            textSize = 28f
            setTypeface(typeface, Typeface.BOLD)
            setTextColor(Color.parseColor("#111827"))
        })
        header.addView(TextView(this).apply {
            text = "by Sakib"
            textSize = 13f
            setTextColor(Color.parseColor("#6B7280"))
        })
        container.addView(header)

        // Primary Start / Stop Floating Ball button
        toggleBallBtn = Button(this).apply {
            isAllCaps = false
            textSize = 15f
            setTextColor(Color.WHITE)
            background = roundedRect("#111827", radiusDp = 14)
            layoutParams = lpMatchWrap(bottom = 20).apply { height = dp(52) }
            setOnClickListener { onToggleBallClicked() }
        }
        container.addView(toggleBallBtn)

        // Permissions Card
        val permCard = makeCard("Permissions")
        val micRow = makePermissionRow("Microphone") {
            micPermissionLauncher.launch(Manifest.permission.RECORD_AUDIO)
        }
        micStatusText = micRow.second
        permCard.addView(micRow.first)

        val overlayRow = makePermissionRow("Display over other apps") {
            val intent = Intent(
                Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                Uri.parse("package:$packageName")
            )
            startActivity(intent)
        }
        overlayStatusText = overlayRow.second
        permCard.addView(overlayRow.first)

        val accessRow = makePermissionRow("Auto-paste (Accessibility)") {
            startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS))
        }
        accessStatusText = accessRow.second
        permCard.addView(accessRow.first)
        container.addView(permCard)

        // Mode & Feedback Card
        val modeCard = makeCard("Dictation")
        val modeRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            layoutParams = lpMatchWrap(bottom = 12)
        }
        modeSmartBtn = Button(this).apply {
            text = "Smart"
            isAllCaps = false
            layoutParams = LinearLayout.LayoutParams(0, dp(42), 1f).apply { rightMargin = dp(8) }
            setOnClickListener {
                app.settings.transcriptionMode = TranscriptionMode.SMART
                refreshModeButtons()
            }
        }
        modeVerbatimBtn = Button(this).apply {
            text = "Verbatim"
            isAllCaps = false
            layoutParams = LinearLayout.LayoutParams(0, dp(42), 1f)
            setOnClickListener {
                app.settings.transcriptionMode = TranscriptionMode.VERBATIM
                refreshModeButtons()
            }
        }
        modeRow.addView(modeSmartBtn)
        modeRow.addView(modeVerbatimBtn)
        modeCard.addView(modeRow)

        modeCard.addView(makeSwitchRow("Sound cues (Minimal Bubbly)", app.settings.soundCuesEnabled) {
            app.settings.soundCuesEnabled = it
        })
        modeCard.addView(makeSwitchRow("Haptic tick on hold", app.settings.hapticsEnabled) {
            app.settings.hapticsEnabled = it
        })
        container.addView(modeCard)

        // API Keys Card (1..5 slots, stored locally only)
        val keysCard = makeCard("API Keys (1–5)")
        for (slot in 0 until ApiKeyPool.SLOT_COUNT) {
            keysCard.addView(makeKeySlotRow(slot))
        }
        container.addView(keysCard)

        // Last Transcript Card
        val lastCard = makeCard("Last Dictation")
        lastTranscriptText = TextView(this).apply {
            textSize = 13f
            setTextColor(Color.parseColor("#374151"))
            text = app.settings.lastTranscript.ifEmpty { "Hold the floating ball to speak." }
        }
        lastCard.addView(lastTranscriptText)
        container.addView(lastCard)

        // About / Developer Card
        val aboutCard = makeCard("About")
        aboutCard.addView(TextView(this).apply {
            text = "Sakibul Hasan Sakib"
            textSize = 14f
            setTypeface(typeface, Typeface.BOLD)
            setTextColor(Color.parseColor("#111827"))
            layoutParams = lpMatchWrap(bottom = 6)
        })
        aboutCard.addView(makeLinkRow("Email", "realsakibulhasan@gmail.com", "mailto:realsakibulhasan@gmail.com"))
        aboutCard.addView(makeLinkRow("Website", "developer.sakibulhasan.bd", "https://developer.sakibulhasan.bd"))
        aboutCard.addView(makeLinkRow("LinkedIn", "linkedin.com/in/sakibulhasanbd", "https://www.linkedin.com/in/sakibulhasanbd"))
        aboutCard.addView(makeLinkRow("GitHub", "github.com/toolatebysakib/Justsay", "https://github.com/toolatebysakib/Justsay"))
        container.addView(aboutCard)

        root.addView(container)
        setContentView(root)

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            notifPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }

    override fun onResume() {
        super.onResume()
        refreshStatus()
        refreshModeButtons()
        lastTranscriptText.text = app.settings.lastTranscript.ifEmpty { "Hold the floating ball to speak." }
    }

    private fun onToggleBallClicked() {
        if (FloatingBallService.isRunning) {
            FloatingBallService.stop(this)
            toggleBallBtn.postDelayed({ refreshStatus() }, 180)
            return
        }

        if (!hasMicPermission()) {
            micPermissionLauncher.launch(Manifest.permission.RECORD_AUDIO)
            return
        }
        if (!Settings.canDrawOverlays(this)) {
            startActivity(
                Intent(
                    Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                    Uri.parse("package:$packageName")
                )
            )
            return
        }
        if (!app.keyPool.hasAnyKey()) {
            Toast.makeText(this, "Add at least one Gemini API key first.", Toast.LENGTH_SHORT).show()
            return
        }

        FloatingBallService.start(this)
        toggleBallBtn.postDelayed({ refreshStatus() }, 250)
    }

    private fun hasMicPermission(): Boolean =
        ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

    private fun refreshStatus() {
        val micOk = hasMicPermission()
        val overlayOk = Settings.canDrawOverlays(this)
        val accessOk = JustsayAccessibilityService.isConnected()

        applyBadge(micStatusText, micOk, if (micOk) "Ready" else "Grant")
        applyBadge(overlayStatusText, overlayOk, if (overlayOk) "Ready" else "Grant")
        applyBadge(accessStatusText, accessOk, if (accessOk) "Ready" else "Enable")

        if (FloatingBallService.isRunning) {
            toggleBallBtn.text = "Stop Floating Ball"
            toggleBallBtn.background = roundedRect("#DC2626", radiusDp = 14)
        } else {
            toggleBallBtn.text = "Start Floating Ball"
            toggleBallBtn.background = roundedRect("#111827", radiusDp = 14)
        }
    }

    private fun refreshModeButtons() {
        val isSmart = app.settings.transcriptionMode == TranscriptionMode.SMART
        modeSmartBtn.background = roundedRect(if (isSmart) "#111827" else "#F1F3F6", radiusDp = 10)
        modeSmartBtn.setTextColor(Color.parseColor(if (isSmart) "#FFFFFF" else "#374151"))

        modeVerbatimBtn.background = roundedRect(if (!isSmart) "#111827" else "#F1F3F6", radiusDp = 10)
        modeVerbatimBtn.setTextColor(Color.parseColor(if (!isSmart) "#FFFFFF" else "#374151"))
    }

    private fun applyBadge(view: TextView, ok: Boolean, label: String) {
        view.text = label
        view.setTextColor(Color.parseColor(if (ok) "#15803D" else "#374151"))
        view.background = roundedRect(if (ok) "#DCFCE7" else "#F1F3F6", radiusDp = 999)
    }

    private fun makeCard(title: String): LinearLayout {
        val card = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = roundedRect("#FFFFFF", radiusDp = 16, borderHex = "#E2E6EC")
            val pad = dp(16)
            setPadding(pad, pad, pad, pad)
            layoutParams = lpMatchWrap(bottom = 14)
        }
        card.addView(TextView(this).apply {
            text = title
            textSize = 13f
            setTypeface(typeface, Typeface.BOLD)
            setTextColor(Color.parseColor("#6B7280"))
            layoutParams = lpMatchWrap(bottom = 10)
        })
        return card
    }

    private fun makePermissionRow(label: String, onClick: () -> Unit): Pair<View, TextView> {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            layoutParams = lpMatchWrap(bottom = 8)
            setPadding(0, dp(4), 0, dp(4))
            setOnClickListener { onClick() }
        }
        row.addView(TextView(this).apply {
            text = label
            textSize = 14f
            setTextColor(Color.parseColor("#111827"))
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        })
        val badge = TextView(this).apply {
            textSize = 12f
            setPadding(dp(12), dp(5), dp(12), dp(5))
        }
        row.addView(badge)
        return row to badge
    }

    private fun makeSwitchRow(label: String, checked: Boolean, onChanged: (Boolean) -> Unit): View {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            layoutParams = lpMatchWrap(bottom = 6)
        }
        row.addView(TextView(this).apply {
            text = label
            textSize = 14f
            setTextColor(Color.parseColor("#111827"))
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        })
        val sw = Switch(this).apply {
            isChecked = checked
            setOnCheckedChangeListener { _, isChecked -> onChanged(isChecked) }
        }
        row.addView(sw)
        return row
    }

    private fun makeKeySlotRow(slot: Int): View {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            layoutParams = lpMatchWrap(bottom = 8)
        }
        val existing = app.keyPool.getKey(slot)
        val input = EditText(this).apply {
            hint = "Key ${slot + 1}"
            textSize = 13f
            setSingleLine(true)
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            setText(existing)
            setPadding(dp(10), dp(8), dp(10), dp(8))
            background = roundedRect("#F8F9FB", radiusDp = 10, borderHex = "#E2E6EC")
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply {
                rightMargin = dp(8)
            }
        }
        val saveBtn = Button(this).apply {
            text = if (existing.isEmpty()) "Save" else "Clear"
            isAllCaps = false
            textSize = 12f
            minimumWidth = dp(64)
            background = roundedRect("#F1F3F6", radiusDp = 10)
            setTextColor(Color.parseColor("#111827"))
            setOnClickListener {
                val valText = input.text.toString().trim()
                if (text == "Clear") {
                    app.keyPool.clearKey(slot)
                    input.setText("")
                    text = "Save"
                } else if (valText.isNotEmpty()) {
                    app.keyPool.setKey(slot, valText)
                    text = "Clear"
                    Toast.makeText(this@MainActivity, "Key ${slot + 1} saved", Toast.LENGTH_SHORT).show()
                }
            }
        }
        row.addView(input)
        row.addView(saveBtn)
        return row
    }

    private fun makeLinkRow(label: String, display: String, url: String): View {
        return LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(4), 0, dp(4))
            setOnClickListener {
                try {
                    startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
                } catch (_: Exception) {
                }
            }
            addView(TextView(this@MainActivity).apply {
                text = "$label:"
                textSize = 13f
                setTextColor(Color.parseColor("#6B7280"))
                layoutParams = LinearLayout.LayoutParams(dp(72), LinearLayout.LayoutParams.WRAP_CONTENT)
            })
            addView(TextView(this@MainActivity).apply {
                text = display
                textSize = 13f
                setTextColor(Color.parseColor("#111827"))
            })
        }
    }

    private fun roundedRect(fillHex: String, radiusDp: Int, borderHex: String? = null): GradientDrawable =
        GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = dp(radiusDp).toFloat()
            setColor(Color.parseColor(fillHex))
            if (borderHex != null) setStroke(dp(1), Color.parseColor(borderHex))
        }

    private fun lpMatchWrap(bottom: Int = 0): LinearLayout.LayoutParams =
        LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT,
            LinearLayout.LayoutParams.WRAP_CONTENT
        ).apply { bottomMargin = dp(bottom) }

    private fun dp(value: Int): Int =
        TypedValue.applyDimension(
            TypedValue.COMPLEX_UNIT_DIP,
            value.toFloat(),
            resources.displayMetrics
        ).toInt()
}
