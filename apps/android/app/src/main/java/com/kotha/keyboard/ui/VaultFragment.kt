package com.kotha.keyboard.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.media.MediaPlayer
import android.os.Bundle
import android.util.TypedValue
import android.view.Gravity
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.content.ContextCompat
import androidx.fragment.app.Fragment
import androidx.lifecycle.lifecycleScope
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.google.android.material.button.MaterialButton
import com.google.android.material.dialog.MaterialAlertDialogBuilder
import com.google.android.material.snackbar.Snackbar
import com.kotha.keyboard.KothaApp
import com.kotha.keyboard.R
import com.kotha.keyboard.core.SessionSetupOptions
import com.kotha.keyboard.core.VaultEntry
import kotlinx.coroutines.launch
import java.text.DateFormat
import java.util.Date
import java.util.Locale

class VaultFragment : Fragment(), MainActivity.RefreshableTab {

    private lateinit var summaryTv: TextView
    private lateinit var emptyTv: TextView
    private lateinit var recyclerView: RecyclerView
    private val adapter = VaultAdapter()

    private var entries: List<VaultEntry> = emptyList()
    private var playingId: String? = null
    private var mediaPlayer: MediaPlayer? = null
    private val retranscribingIds = mutableSetOf<String>()

    override fun onCreateView(
        inflater: LayoutInflater,
        container: ViewGroup?,
        savedInstanceState: Bundle?
    ): View {
        val ctx = requireContext()
        val pad = UiHelpers.dp(ctx, 16)

        val root = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, 0)
        }

        val headerRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 0, 0, UiHelpers.dp(ctx, 12))
        }
        val titleCol = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        }
        val titleTv = TextView(ctx).apply {
            text = "Local Audio Vault"
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 17f)
            typeface = Typeface.DEFAULT_BOLD
        }
        summaryTv = TextView(ctx).apply {
            text = "0 recordings saved locally"
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
        }
        titleCol.addView(titleTv)
        titleCol.addView(summaryTv)

        val refreshBtn = MaterialButton(ctx, null, com.google.android.material.R.attr.materialButtonOutlinedStyle).apply {
            text = "Refresh"
            setOnClickListener { refreshState() }
        }
        headerRow.addView(titleCol)
        headerRow.addView(refreshBtn)

        emptyTv = TextView(ctx).apply {
            text = "No dictation recordings yet.\nEvery Gemini Live dictation is safely recorded to 16 kHz WAV here so you can replay, copy, or re-transcribe anytime."
            gravity = Gravity.CENTER
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
            setPadding(UiHelpers.dp(ctx, 20), UiHelpers.dp(ctx, 48), UiHelpers.dp(ctx, 20), UiHelpers.dp(ctx, 20))
            visibility = View.GONE
        }

        recyclerView = RecyclerView(ctx).apply {
            layoutManager = LinearLayoutManager(ctx)
            adapter = this@VaultFragment.adapter
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                0,
                1f
            )
        }

        root.addView(headerRow)
        root.addView(emptyTv)
        root.addView(recyclerView)
        return root
    }

    override fun onResume() {
        super.onResume()
        refreshState()
    }

    override fun onDestroyView() {
        stopPlayback()
        super.onDestroyView()
    }

    override fun refreshState() {
        if (!isAdded || !::summaryTv.isInitialized) return
        val app = requireContext().applicationContext as KothaApp
        entries = app.vaultStore.listEntries()
        val totalSecs = entries.sumOf { it.durationMs } / 1000L
        summaryTv.text = "${entries.size} recordings • ${totalSecs}s total WAV audio"
        emptyTv.visibility = if (entries.isEmpty()) View.VISIBLE else View.GONE
        recyclerView.visibility = if (entries.isEmpty()) View.GONE else View.VISIBLE
        adapter.notifyDataSetChanged()
    }

    private fun togglePlay(entry: VaultEntry) {
        val ctx = context ?: return
        val app = ctx.applicationContext as KothaApp
        if (playingId == entry.id) {
            stopPlayback()
            adapter.notifyDataSetChanged()
            return
        }
        stopPlayback()
        val file = app.vaultStore.wavFile(entry.wavFilename)
        if (!file.exists()) {
            view?.let { Snackbar.make(it, "WAV file not found on disk", Snackbar.LENGTH_SHORT).show() }
            return
        }
        val mp = MediaPlayer()
        runCatching {
            mp.setDataSource(file.absolutePath)
            mp.setOnCompletionListener {
                stopPlayback()
                adapter.notifyDataSetChanged()
            }
            mp.prepare()
            mp.start()
            mediaPlayer = mp
            playingId = entry.id
            adapter.notifyDataSetChanged()
        }.onFailure { err ->
            runCatching { mp.release() }
            view?.let { Snackbar.make(it, "Playback error: ${err.message}", Snackbar.LENGTH_SHORT).show() }
        }
    }

    private fun stopPlayback() {
        playingId = null
        mediaPlayer?.let { mp ->
            runCatching { if (mp.isPlaying) mp.stop() }
            runCatching { mp.release() }
        }
        mediaPlayer = null
    }

    private fun copyTranscript(entry: VaultEntry) {
        val ctx = context ?: return
        val cm = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
        cm?.setPrimaryClip(ClipData.newPlainText("Kotha Transcript", entry.transcript))
        view?.let { Snackbar.make(it, "Transcript copied", Snackbar.LENGTH_SHORT).show() }
    }

    private fun retranscribeEntry(entry: VaultEntry) {
        val ctx = context ?: return
        val app = ctx.applicationContext as KothaApp
        val wavFile = app.vaultStore.wavFile(entry.wavFilename)
        if (!wavFile.exists()) {
            view?.let { Snackbar.make(it, "WAV file missing", Snackbar.LENGTH_SHORT).show() }
            return
        }
        if (app.keyPoolManager.configuredCount() == 0) {
            view?.let { Snackbar.make(it, "Add a Gemini API key first", Snackbar.LENGTH_SHORT).show() }
            return
        }

        retranscribingIds.add(entry.id)
        adapter.notifyDataSetChanged()

        val cfg = app.settingsStore.load()
        val setup = SessionSetupOptions(
            mode = cfg.transcriptionMode,
            vadMode = cfg.vadMode,
            customVocabulary = cfg.customVocabulary,
            languageCodes = cfg.languageCodes
        )

        viewLifecycleOwner.lifecycleScope.launch {
            val res = app.geminiLiveClient.transcribeSavedWav(wavFile, setup)
            retranscribingIds.remove(entry.id)
            res.onSuccess { replay ->
                val text = cfg.applySnippets(replay.transcript).trim()
                app.vaultStore.updateTranscript(
                    id = entry.id,
                    newTranscript = text,
                    detectedLanguage = replay.detectedLanguage,
                    apiKeySlot = replay.apiKeySlot
                )
                refreshState()
                view?.let {
                    Snackbar.make(
                        it,
                        "Re-transcribed via K${replay.apiKeySlot} (${replay.latencyMs} ms)",
                        Snackbar.LENGTH_SHORT
                    ).show()
                }
            }.onFailure { err ->
                adapter.notifyDataSetChanged()
                view?.let {
                    Snackbar.make(it, "Re-transcribe failed: ${err.message}", Snackbar.LENGTH_LONG).show()
                }
            }
        }
    }

    private fun confirmDelete(entry: VaultEntry) {
        val ctx = context ?: return
        MaterialAlertDialogBuilder(ctx)
            .setTitle("Delete Recording?")
            .setMessage("This permanently removes the local WAV audio file and transcript from the Vault.")
            .setNegativeButton("Cancel", null)
            .setPositiveButton("Delete") { _, _ ->
                if (playingId == entry.id) stopPlayback()
                (ctx.applicationContext as KothaApp).vaultStore.deleteEntry(entry.id)
                refreshState()
            }
            .show()
    }

    private inner class VaultAdapter : RecyclerView.Adapter<VaultAdapter.Holder>() {

        inner class Holder(val cardView: View) : RecyclerView.ViewHolder(cardView) {
            lateinit var metaTv: TextView
            lateinit var badgeRow: LinearLayout
            lateinit var transcriptTv: TextView
            lateinit var playBtn: MaterialButton
            lateinit var copyBtn: MaterialButton
            lateinit var retryBtn: MaterialButton
            lateinit var deleteBtn: MaterialButton
        }

        override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): Holder {
            val ctx = parent.context
            val card = UiHelpers.createCard(ctx, bottomMarginDp = 12)
            val pad = UiHelpers.dp(ctx, 14)
            val inner = LinearLayout(ctx).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(pad, pad, pad, pad)
            }

            val metaTv = TextView(ctx).apply {
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
                typeface = Typeface.DEFAULT_BOLD
            }
            val badgeRow = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                setPadding(0, UiHelpers.dp(ctx, 6), 0, UiHelpers.dp(ctx, 8))
            }
            val transcriptTv = TextView(ctx).apply {
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 14.5f)
                setPadding(0, 0, 0, UiHelpers.dp(ctx, 10))
            }

            val actionsRow = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.END
            }
            val playBtn = MaterialButton(ctx, null, com.google.android.material.R.attr.materialButtonOutlinedStyle).apply {
                text = "Play"
                setPadding(UiHelpers.dp(ctx, 10), 0, UiHelpers.dp(ctx, 10), 0)
            }
            val copyBtn = MaterialButton(ctx, null, com.google.android.material.R.attr.materialButtonOutlinedStyle).apply {
                text = "Copy"
                setPadding(UiHelpers.dp(ctx, 10), 0, UiHelpers.dp(ctx, 10), 0)
                layoutParams = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.WRAP_CONTENT,
                    LinearLayout.LayoutParams.WRAP_CONTENT
                ).apply { marginStart = UiHelpers.dp(ctx, 6) }
            }
            val retryBtn = MaterialButton(ctx).apply {
                text = "Re-transcribe"
                setPadding(UiHelpers.dp(ctx, 10), 0, UiHelpers.dp(ctx, 10), 0)
                layoutParams = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.WRAP_CONTENT,
                    LinearLayout.LayoutParams.WRAP_CONTENT
                ).apply { marginStart = UiHelpers.dp(ctx, 6) }
            }
            val deleteBtn = MaterialButton(ctx, null, com.google.android.material.R.attr.materialButtonOutlinedStyle).apply {
                text = "Del"
                setPadding(UiHelpers.dp(ctx, 10), 0, UiHelpers.dp(ctx, 10), 0)
                layoutParams = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.WRAP_CONTENT,
                    LinearLayout.LayoutParams.WRAP_CONTENT
                ).apply { marginStart = UiHelpers.dp(ctx, 6) }
            }

            actionsRow.addView(playBtn)
            actionsRow.addView(copyBtn)
            actionsRow.addView(retryBtn)
            actionsRow.addView(deleteBtn)

            inner.addView(metaTv)
            inner.addView(badgeRow)
            inner.addView(transcriptTv)
            inner.addView(actionsRow)
            card.addView(inner)

            return Holder(card).apply {
                this.metaTv = metaTv
                this.badgeRow = badgeRow
                this.transcriptTv = transcriptTv
                this.playBtn = playBtn
                this.copyBtn = copyBtn
                this.retryBtn = retryBtn
                this.deleteBtn = deleteBtn
            }
        }

        override fun getItemCount(): Int = entries.size

        override fun onBindViewHolder(holder: Holder, position: Int) {
            val ctx = holder.cardView.context
            val entry = entries[position]
            val dateStr = DateFormat.getDateTimeInstance(DateFormat.SHORT, DateFormat.SHORT)
                .format(Date(entry.createdAtEpochMs))
            val durSec = String.format(Locale.US, "%.1fs", entry.durationMs / 1000.0)
            val appName = entry.targetApp?.substringAfterLast('.') ?: "Kotha"
            holder.metaTv.text = "$dateStr  •  $durSec  •  ${entry.rmsDbfs.toInt()} dBFS  •  $appName"

            holder.badgeRow.removeAllViews()
            addPill(holder.badgeRow, ctx, entry.mode.wireValue, R.color.kotha_blue)
            entry.detectedLanguage?.let { addPill(holder.badgeRow, ctx, it.uppercase(), R.color.kotha_green) }
            entry.apiKeySlot?.let { addPill(holder.badgeRow, ctx, "K$it", R.color.kotha_vermilion) }
            if (entry.sessionRecovered) {
                addPill(holder.badgeRow, ctx, "Recovered", R.color.kotha_amber)
            }

            holder.transcriptTv.text = entry.transcript.ifBlank { "(Empty transcript — tap Re-transcribe to retry)" }

            val isPlaying = playingId == entry.id
            holder.playBtn.text = if (isPlaying) "Pause" else "Play"
            holder.playBtn.setOnClickListener { togglePlay(entry) }

            holder.copyBtn.isEnabled = entry.transcript.isNotBlank()
            holder.copyBtn.setOnClickListener { copyTranscript(entry) }

            val isRetrying = retranscribingIds.contains(entry.id)
            holder.retryBtn.isEnabled = !isRetrying
            holder.retryBtn.text = if (isRetrying) "Working…" else "Re-transcribe"
            holder.retryBtn.setOnClickListener { retranscribeEntry(entry) }

            holder.deleteBtn.setOnClickListener { confirmDelete(entry) }
        }

        private fun addPill(row: LinearLayout, ctx: Context, label: String, colorRes: Int) {
            val tv = TextView(ctx).apply {
                text = label
                setTextColor(Color.WHITE)
                typeface = Typeface.DEFAULT_BOLD
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 10.5f)
                background = UiHelpers.pillBg(ctx, ContextCompat.getColor(ctx, colorRes), 8)
                setPadding(UiHelpers.dp(ctx, 7), UiHelpers.dp(ctx, 2), UiHelpers.dp(ctx, 7), UiHelpers.dp(ctx, 2))
                layoutParams = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.WRAP_CONTENT,
                    LinearLayout.LayoutParams.WRAP_CONTENT
                ).apply { marginEnd = UiHelpers.dp(ctx, 6) }
            }
            row.addView(tv)
        }
    }
}
