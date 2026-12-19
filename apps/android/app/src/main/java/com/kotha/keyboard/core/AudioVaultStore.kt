package com.kotha.keyboard.core

import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.time.Instant

data class VaultEntry(
    val id: String,
    val createdAtIso: String,
    val createdAtEpochMs: Long,
    val wavFilename: String,
    val durationMs: Long,
    val rmsDbfs: Float,
    val transcript: String,
    val detectedLanguage: String? = null,
    val mode: TranscriptionMode = TranscriptionMode.SMART,
    val targetApp: String? = null,
    val insertionStatus: String = "Inserted",
    val apiKeySlot: Int? = null,
    val sessionRecovered: Boolean = false,
    val wordCount: Int = 0
) {
    fun toJson(): JSONObject = JSONObject().apply {
        put("id", id)
        put("createdAt", createdAtIso)
        put("createdAtEpochMs", createdAtEpochMs)
        put("wavFilename", wavFilename)
        put("durationMs", durationMs)
        put("rmsDbfs", rmsDbfs.toDouble())
        put("transcript", transcript)
        if (detectedLanguage != null) put("detectedLanguage", detectedLanguage)
        put("mode", mode.wireValue)
        if (targetApp != null) put("targetApp", targetApp)
        put("insertionStatus", insertionStatus)
        if (apiKeySlot != null) put("apiKeySlot", apiKeySlot)
        put("sessionRecovered", sessionRecovered)
        put("wordCount", wordCount)
    }

    companion object {
        fun fromJson(obj: JSONObject): VaultEntry {
            val createdAtStr = obj.optNullableString("createdAt") ?: Instant.now().toString()
            val epochMs = if (obj.has("createdAtEpochMs") && !obj.isNull("createdAtEpochMs")) {
                obj.optLong("createdAtEpochMs")
            } else {
                runCatching { Instant.parse(createdAtStr).toEpochMilli() }.getOrElse { System.currentTimeMillis() }
            }
            val transcript = obj.optString("transcript", "")
            return VaultEntry(
                id = obj.optString("id"),
                createdAtIso = createdAtStr,
                createdAtEpochMs = epochMs,
                wavFilename = obj.optString("wavFilename"),
                durationMs = obj.optLong("durationMs", 0L),
                rmsDbfs = obj.optDouble("rmsDbfs", -96.0).toFloat(),
                transcript = transcript,
                detectedLanguage = obj.optNullableString("detectedLanguage"),
                mode = TranscriptionMode.fromString(obj.optNullableString("mode")),
                targetApp = obj.optNullableString("targetApp"),
                insertionStatus = obj.optString("insertionStatus", "Inserted"),
                apiKeySlot = if (obj.has("apiKeySlot") && !obj.isNull("apiKeySlot")) obj.optInt("apiKeySlot") else null,
                sessionRecovered = obj.optBoolean("sessionRecovered", false),
                wordCount = obj.optInt("wordCount", countWords(transcript))
            )
        }

        fun countWords(text: String): Int =
            text.trim().split(Regex("\\s+")).count { it.isNotBlank() }
    }
}

/**
 * Persistent local Audio Vault storing 16kHz mono PCM WAV recordings in `filesDir/recordings/`
 * and structured metadata in `filesDir/vault.json`.
 */
class AudioVaultStore(private val rootDir: File) {
    private val recordingsDir = File(rootDir, "recordings")
    private val indexFile = File(rootDir, "vault.json")
    private val lock = Any()

    init {
        recordingsDir.mkdirs()
    }

    fun recordingsDirectory(): File {
        recordingsDir.mkdirs()
        return recordingsDir
    }

    fun allocateRecordingFile(id: String): Pair<String, File> {
        recordingsDir.mkdirs()
        val filename = "$id.wav"
        return filename to File(recordingsDir, filename)
    }

    fun wavFile(wavFilename: String): File = File(recordingsDir, wavFilename)

    fun listEntries(): List<VaultEntry> = synchronized(lock) {
        if (!indexFile.exists()) return emptyList()
        return runCatching {
            val root = JSONObject(indexFile.readText())
            val arr = root.optJSONArray("entries") ?: JSONArray()
            val list = ArrayList<VaultEntry>(arr.length())
            for (i in 0 until arr.length()) {
                arr.optJSONObject(i)?.let { list.add(VaultEntry.fromJson(it)) }
            }
            list.sortedByDescending { it.createdAtEpochMs }
        }.getOrElse { emptyList() }
    }

    fun upsertEntry(entry: VaultEntry) = synchronized(lock) {
        val current = listEntries().toMutableList()
        val idx = current.indexOfFirst { it.id == entry.id }
        if (idx >= 0) {
            current[idx] = entry
        } else {
            current.add(0, entry)
        }
        saveEntriesLocked(current)
    }

    fun getEntry(id: String): VaultEntry? = synchronized(lock) {
        listEntries().firstOrNull { it.id == id }
    }

    fun updateTranscript(
        id: String,
        newTranscript: String,
        detectedLanguage: String?,
        apiKeySlot: Int
    ): VaultEntry? = synchronized(lock) {
        val current = listEntries().toMutableList()
        val idx = current.indexOfFirst { it.id == id }
        if (idx < 0) return null
        val old = current[idx]
        val updated = old.copy(
            transcript = newTranscript,
            detectedLanguage = detectedLanguage ?: old.detectedLanguage,
            apiKeySlot = apiKeySlot,
            sessionRecovered = true,
            wordCount = VaultEntry.countWords(newTranscript)
        )
        current[idx] = updated
        saveEntriesLocked(current)
        updated
    }

    fun deleteEntry(id: String): Boolean = synchronized(lock) {
        val current = listEntries().toMutableList()
        val target = current.firstOrNull { it.id == id } ?: return false
        current.removeAll { it.id == id }
        val wav = wavFile(target.wavFilename)
        if (wav.exists()) {
            wav.delete()
        }
        saveEntriesLocked(current)
        true
    }

    fun pruneOlderThanDays(retentionDays: Int, nowEpochMs: Long = System.currentTimeMillis()): Int =
        synchronized(lock) {
            if (retentionDays <= 0) return 0
            val cutoffMs = nowEpochMs - retentionDays.toLong() * 86_400_000L
            val current = listEntries()
            val kept = ArrayList<VaultEntry>(current.size)
            var removed = 0
            for (entry in current) {
                if (entry.createdAtEpochMs < cutoffMs) {
                    val wav = wavFile(entry.wavFilename)
                    if (wav.exists()) wav.delete()
                    removed++
                } else {
                    kept.add(entry)
                }
            }
            if (removed > 0) {
                saveEntriesLocked(kept)
            }
            removed
        }

    private fun saveEntriesLocked(entries: List<VaultEntry>) {
        rootDir.mkdirs()
        val arr = JSONArray()
        for (e in entries) {
            arr.put(e.toJson())
        }
        val payload = JSONObject().put("entries", arr).toString(2)
        indexFile.writeText(payload)
    }
}
