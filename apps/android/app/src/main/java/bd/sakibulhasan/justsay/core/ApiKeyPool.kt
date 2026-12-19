package bd.sakibulhasan.justsay.core

import android.content.Context
import android.content.SharedPreferences

/**
 * Stores 1..5 user-provided Google AI Studio API keys locally on device
 * and handles safe masking plus simple cooldown/failover rotation.
 * Zero API keys are ever bundled in source code.
 */
class ApiKeyPool(
    private val prefs: SharedPreferences?
) {
    constructor(context: Context) : this(
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
    )

    private val cooldownUntilMs = LongArray(SLOT_COUNT)

    fun getKey(slot: Int): String {
        require(slot in 0 until SLOT_COUNT)
        return prefs?.getString(slotKeyName(slot), "")?.trim() ?: ""
    }

    fun setKey(slot: Int, apiKey: String) {
        require(slot in 0 until SLOT_COUNT)
        prefs?.edit()?.putString(slotKeyName(slot), apiKey.trim())?.apply()
        cooldownUntilMs[slot] = 0L
    }

    fun clearKey(slot: Int) {
        require(slot in 0 until SLOT_COUNT)
        prefs?.edit()?.remove(slotKeyName(slot))?.apply()
        cooldownUntilMs[slot] = 0L
    }

    fun hasAnyKey(): Boolean = (0 until SLOT_COUNT).any { getKey(it).isNotEmpty() }

    fun activeKeyCount(): Int = (0 until SLOT_COUNT).count { getKey(it).isNotEmpty() }

    fun pickAvailableKey(nowMs: Long = System.currentTimeMillis()): Pair<Int, String>? {
        var firstNonEmpty: Pair<Int, String>? = null
        for (slot in 0 until SLOT_COUNT) {
            val value = getKey(slot)
            if (value.isEmpty()) continue
            if (firstNonEmpty == null) firstNonEmpty = slot to value
            if (cooldownUntilMs[slot] <= nowMs) return slot to value
        }
        return firstNonEmpty
    }

    fun markFailed(slot: Int, cooldownMs: Long = DEFAULT_COOLDOWN_MS, nowMs: Long = System.currentTimeMillis()) {
        if (slot in 0 until SLOT_COUNT) {
            cooldownUntilMs[slot] = nowMs + cooldownMs
        }
    }

    fun markHealthy(slot: Int) {
        if (slot in 0 until SLOT_COUNT) {
            cooldownUntilMs[slot] = 0L
        }
    }

    fun configuredKeys(): List<Pair<Int, String>> {
        val list = mutableListOf<Pair<Int, String>>()
        for (slot in 0 until SLOT_COUNT) {
            val value = getKey(slot)
            if (value.isNotEmpty()) list.add(slot to value)
        }
        return list
    }

    companion object {
        const val SLOT_COUNT = 5
        private const val PREFS_NAME = "justsay_api_keys"
        private const val DEFAULT_COOLDOWN_MS = 30_000L

        private fun slotKeyName(slot: Int): String = "slot_${slot + 1}"

        fun maskKey(raw: String): String {
            val trimmed = raw.trim()
            if (trimmed.isEmpty()) return ""
            if (trimmed.length <= 10) return "••••" + trimmed.takeLast(2)
            val prefix = when {
                trimmed.startsWith("AIzaSy") -> "AIzaSy"
                trimmed.startsWith("AQ.") -> trimmed.take(6)
                else -> trimmed.take(4)
            }
            return "$prefix••••${trimmed.takeLast(4)}"
        }
    }
}
