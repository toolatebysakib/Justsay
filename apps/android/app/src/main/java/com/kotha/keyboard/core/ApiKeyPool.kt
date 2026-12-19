package com.kotha.keyboard.core

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.security.KeyStore
import java.util.concurrent.TimeUnit
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

const val MAX_API_KEYS = 5

enum class RotationStrategy(val configValue: String) {
    HEALTHIEST("healthiest"),
    ROUND_ROBIN("round_robin"),
    PRIORITY("priority");

    companion object {
        fun fromString(value: String?): RotationStrategy =
            entries.firstOrNull { it.configValue.equals(value?.trim(), ignoreCase = true) } ?: HEALTHIEST
    }
}

enum class KeyHealth(val configValue: String) {
    UNTESTED("untested"),
    HEALTHY("healthy"),
    COOLDOWN("cooldown"),
    INVALID("invalid");

    companion object {
        fun fromString(value: String?): KeyHealth =
            entries.firstOrNull { it.configValue.equals(value?.trim(), ignoreCase = true) } ?: UNTESTED
    }
}

enum class KeyFailureKind(val configValue: String) {
    RATE_LIMITED("rate_limited"),
    TRANSIENT("transient"),
    INVALID_AUTH("invalid_auth");

    companion object {
        fun fromString(value: String?): KeyFailureKind? =
            entries.firstOrNull { it.configValue.equals(value?.trim(), ignoreCase = true) }
    }
}

data class ApiKeySlot(
    val slot: Int,
    val label: String = "Key #$slot",
    val key: String = "",
    val enabled: Boolean = true,
    val health: KeyHealth = KeyHealth.UNTESTED,
    val latencyEmaMs: Long? = null,
    val successCount: Long = 0,
    val errorCount: Long = 0,
    val consecutiveFailures: Int = 0,
    val cooldownUntilEpochMs: Long? = null,
    val lastUsedAtEpochMs: Long? = null,
    val lastTestedAtEpochMs: Long? = null,
    val lastError: String? = null
) {
    fun toJson(): JSONObject = JSONObject().apply {
        put("slot", slot)
        put("label", label)
        put("key", key)
        put("enabled", enabled)
        put("health", health.configValue)
        if (latencyEmaMs != null) put("latencyEmaMs", latencyEmaMs)
        put("successCount", successCount)
        put("errorCount", errorCount)
        put("consecutiveFailures", consecutiveFailures)
        if (cooldownUntilEpochMs != null) put("cooldownUntilEpochMs", cooldownUntilEpochMs)
        if (lastUsedAtEpochMs != null) put("lastUsedAtEpochMs", lastUsedAtEpochMs)
        if (lastTestedAtEpochMs != null) put("lastTestedAtEpochMs", lastTestedAtEpochMs)
        if (lastError != null) put("lastError", lastError)
    }

    companion object {
        fun fromJson(obj: JSONObject): ApiKeySlot = ApiKeySlot(
            slot = obj.optInt("slot", 1),
            label = obj.optString("label", "Key #${obj.optInt("slot", 1)}"),
            key = obj.optString("key", ""),
            enabled = obj.optBoolean("enabled", true),
            health = KeyHealth.fromString(obj.optNullableString("health")),
            latencyEmaMs = if (obj.has("latencyEmaMs") && !obj.isNull("latencyEmaMs")) obj.optLong("latencyEmaMs") else null,
            successCount = obj.optLong("successCount", 0L),
            errorCount = obj.optLong("errorCount", 0L),
            consecutiveFailures = obj.optInt("consecutiveFailures", 0),
            cooldownUntilEpochMs = if (obj.has("cooldownUntilEpochMs") && !obj.isNull("cooldownUntilEpochMs")) obj.optLong("cooldownUntilEpochMs") else null,
            lastUsedAtEpochMs = if (obj.has("lastUsedAtEpochMs") && !obj.isNull("lastUsedAtEpochMs")) obj.optLong("lastUsedAtEpochMs") else null,
            lastTestedAtEpochMs = if (obj.has("lastTestedAtEpochMs") && !obj.isNull("lastTestedAtEpochMs")) obj.optLong("lastTestedAtEpochMs") else null,
            lastError = obj.optNullableString("lastError")
        )
    }
}

data class ApiKeyPublicInfo(
    val slot: Int,
    val label: String,
    val maskedKey: String,
    val keyFormat: String,
    val hasKey: Boolean,
    val enabled: Boolean,
    val health: KeyHealth,
    val latencyEmaMs: Long?,
    val successCount: Long,
    val errorCount: Long,
    val cooldownRemainingSecs: Long,
    val lastUsedAtEpochMs: Long?,
    val lastTestedAtEpochMs: Long?,
    val lastError: String?
)

data class KeyTestResult(
    val slot: Int?,
    val ok: Boolean,
    val model: String = GeminiProtocol.GEMINI_TRANSCRIBE_LIVE_MODEL_ID,
    val latencyMs: Long? = null,
    val httpOk: Boolean = false,
    val wsSetupOk: Boolean = false,
    val failureKind: KeyFailureKind? = null,
    val message: String = ""
)

class NoApiKeysException : IllegalStateException("No Gemini API keys configured.")
class AllKeysExhaustedException(message: String) : IllegalStateException(message)

interface KeyPoolStorage {
    fun load(): String?
    fun save(json: String)
}

class InMemoryKeyPoolStorage(private var data: String? = null) : KeyPoolStorage {
    override fun load(): String? = data
    override fun save(json: String) {
        data = json
    }
}

/**
 * Encrypts the 5-slot API key vault JSON at rest using Android Keystore AES-256-GCM.
 */
class AndroidKeystoreStorage(
    private val context: Context,
    private val fileName: String = "kotha_key_pool.enc"
) : KeyPoolStorage {

    private val vaultFile: File
        get() = File(context.filesDir, fileName)

    override fun load(): String? {
        val file = vaultFile
        if (!file.exists()) return null
        return runCatching {
            val raw = file.readBytes()
            if (raw.size < 3 || raw[0].toInt() != FORMAT_VERSION) return null
            val ivLen = raw[1].toInt() and 0xFF
            if (raw.size <= 2 + ivLen) return null
            val iv = raw.copyOfRange(2, 2 + ivLen)
            val ciphertext = raw.copyOfRange(2 + ivLen, raw.size)
            val cipher = Cipher.getInstance(AES_GCM_TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, getOrCreateSecretKey(), GCMParameterSpec(128, iv))
            String(cipher.doFinal(ciphertext), Charsets.UTF_8)
        }.getOrNull()
    }

    override fun save(json: String) {
        val cipher = Cipher.getInstance(AES_GCM_TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, getOrCreateSecretKey())
        val iv = cipher.iv
        val ciphertext = cipher.doFinal(json.toByteArray(Charsets.UTF_8))

        val out = ByteArray(2 + iv.size + ciphertext.size)
        out[0] = FORMAT_VERSION.toByte()
        out[1] = iv.size.toByte()
        System.arraycopy(iv, 0, out, 2, iv.size)
        System.arraycopy(ciphertext, 0, out, 2 + iv.size, ciphertext.size)

        context.filesDir.mkdirs()
        vaultFile.writeBytes(out)
    }

    private fun getOrCreateSecretKey(): SecretKey {
        val ks = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        val existing = ks.getKey(KEY_ALIAS, null) as? SecretKey
        if (existing != null) return existing

        val keyGen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, ANDROID_KEYSTORE)
        val spec = KeyGenParameterSpec.Builder(
            KEY_ALIAS,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
        )
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        keyGen.init(spec)
        return keyGen.generateKey()
    }

    companion object {
        private const val ANDROID_KEYSTORE = "AndroidKeyStore"
        private const val KEY_ALIAS = "kotha_api_key_vault_aes_v1"
        private const val AES_GCM_TRANSFORMATION = "AES/GCM/NoPadding"
        private const val FORMAT_VERSION = 1
    }
}

class ApiKeyPool(
    var strategy: RotationStrategy = RotationStrategy.HEALTHIEST,
    var roundRobinCursor: Int = 0,
    slots: List<ApiKeySlot> = defaultSlots()
) {
    val slots: MutableList<ApiKeySlot> = normalizeSlots(slots).toMutableList()

    fun setSlotKey(
        slot: Int,
        key: String,
        label: String? = null,
        enabled: Boolean? = null
    ) {
        require(slot in 1..MAX_API_KEYS) { "Slot must be 1..$MAX_API_KEYS" }
        val existing = slots[slot - 1]
        val trimmed = key.trim()
        val changed = existing.key != trimmed
        val nextLabel = label?.trim()?.takeIf { it.isNotEmpty() } ?: existing.label
        val nextEnabled = enabled ?: existing.enabled
        slots[slot - 1] = if (changed) {
            existing.copy(
                label = nextLabel,
                key = trimmed,
                enabled = nextEnabled,
                health = KeyHealth.UNTESTED,
                consecutiveFailures = 0,
                cooldownUntilEpochMs = null,
                lastError = null,
                latencyEmaMs = null
            )
        } else {
            existing.copy(label = nextLabel, enabled = nextEnabled)
        }
    }

    fun clearSlot(slot: Int) {
        require(slot in 1..MAX_API_KEYS) { "Slot must be 1..$MAX_API_KEYS" }
        val existing = slots[slot - 1]
        slots[slot - 1] = existing.copy(
            key = "",
            health = KeyHealth.UNTESTED,
            latencyEmaMs = null,
            consecutiveFailures = 0,
            cooldownUntilEpochMs = null,
            lastError = null
        )
    }

    fun rawKeyForSlot(slot: Int): String? =
        slots.getOrNull(slot - 1)?.key?.trim()?.takeIf { it.isNotEmpty() }

    fun configuredCount(): Int =
        slots.count { it.enabled && it.key.trim().isNotEmpty() }

    fun refreshCooldowns(nowMs: Long = System.currentTimeMillis()) {
        for (i in slots.indices) {
            val s = slots[i]
            if (s.health == KeyHealth.COOLDOWN) {
                val until = s.cooldownUntilEpochMs
                if (until == null || nowMs >= until) {
                    slots[i] = s.copy(health = KeyHealth.HEALTHY, cooldownUntilEpochMs = null)
                }
            }
        }
    }

    fun selectNext(
        excludeSlots: Set<Int> = emptySet(),
        nowMs: Long = System.currentTimeMillis()
    ): Result<Pair<Int, String>> {
        if (configuredCount() == 0) {
            return Result.failure(NoApiKeysException())
        }
        refreshCooldowns(nowMs)

        val candidates = slots.filter { s ->
            s.enabled &&
                s.key.trim().isNotEmpty() &&
                !excludeSlots.contains(s.slot) &&
                s.health != KeyHealth.INVALID &&
                (s.cooldownUntilEpochMs == null || nowMs >= s.cooldownUntilEpochMs)
        }

        if (candidates.isEmpty()) {
            val fallback = slots.filter { s ->
                s.enabled &&
                    s.key.trim().isNotEmpty() &&
                    !excludeSlots.contains(s.slot) &&
                    s.health != KeyHealth.INVALID
            }.sortedBy { it.cooldownUntilEpochMs ?: nowMs }

            if (fallback.isEmpty()) {
                return Result.failure(
                    AllKeysExhaustedException(
                        "All configured keys are disabled, invalid, or already failed in this session."
                    )
                )
            }
            val picked = fallback.first()
            return Result.success(picked.slot to picked.key)
        }

        val chosenSlot = when (strategy) {
            RotationStrategy.PRIORITY -> candidates.minBy { it.slot }.slot
            RotationStrategy.ROUND_ROBIN -> {
                val ordered = candidates.map { it.slot }.sorted()
                val next = ordered.firstOrNull { it > roundRobinCursor } ?: ordered.first()
                roundRobinCursor = next
                next
            }
            RotationStrategy.HEALTHIEST -> {
                candidates.sortedWith(
                    compareBy<ApiKeySlot>(
                        {
                            when (it.health) {
                                KeyHealth.HEALTHY -> 0
                                KeyHealth.UNTESTED -> 1
                                KeyHealth.COOLDOWN -> 2
                                KeyHealth.INVALID -> 3
                            }
                        },
                        { it.consecutiveFailures },
                        { it.latencyEmaMs ?: 250L },
                        { it.slot }
                    )
                ).first().slot
            }
        }

        val existing = slots[chosenSlot - 1]
        slots[chosenSlot - 1] = existing.copy(lastUsedAtEpochMs = nowMs)
        return Result.success(existing.slot to existing.key)
    }

    fun recordSuccess(slot: Int, latencyMs: Long, nowMs: Long = System.currentTimeMillis()) {
        if (slot !in 1..MAX_API_KEYS) return
        val s = slots[slot - 1]
        val nextEma = s.latencyEmaMs?.let { prev -> (prev * 7 + latencyMs * 3) / 10 } ?: latencyMs
        slots[slot - 1] = s.copy(
            health = KeyHealth.HEALTHY,
            consecutiveFailures = 0,
            cooldownUntilEpochMs = null,
            lastError = null,
            successCount = s.successCount + 1,
            lastUsedAtEpochMs = nowMs,
            latencyEmaMs = nextEma
        )
    }

    fun recordFailure(
        slot: Int,
        kind: KeyFailureKind,
        reason: String,
        nowMs: Long = System.currentTimeMillis()
    ) {
        if (slot !in 1..MAX_API_KEYS) return
        val s = slots[slot - 1]
        val nextFailures = s.consecutiveFailures + 1
        val nextErrorCount = s.errorCount + 1
        when (kind) {
            KeyFailureKind.INVALID_AUTH -> {
                slots[slot - 1] = s.copy(
                    errorCount = nextErrorCount,
                    consecutiveFailures = nextFailures,
                    lastError = reason,
                    health = KeyHealth.INVALID,
                    cooldownUntilEpochMs = null
                )
            }
            KeyFailureKind.RATE_LIMITED, KeyFailureKind.TRANSIENT -> {
                val backoffMs = when (nextFailures) {
                    1 -> 30_000L
                    2 -> 120_000L
                    else -> 300_000L
                }
                slots[slot - 1] = s.copy(
                    errorCount = nextErrorCount,
                    consecutiveFailures = nextFailures,
                    lastError = reason,
                    health = KeyHealth.COOLDOWN,
                    cooldownUntilEpochMs = nowMs + backoffMs
                )
            }
        }
    }

    fun recordTestResult(
        slot: Int,
        ok: Boolean,
        latencyMs: Long?,
        failureKind: KeyFailureKind?,
        errorMsg: String?,
        nowMs: Long = System.currentTimeMillis()
    ) {
        if (slot !in 1..MAX_API_KEYS) return
        val s = slots[slot - 1]
        slots[slot - 1] = s.copy(lastTestedAtEpochMs = nowMs)
        if (ok) {
            slots[slot - 1] = slots[slot - 1].copy(
                health = KeyHealth.HEALTHY,
                consecutiveFailures = 0,
                cooldownUntilEpochMs = null,
                lastError = null,
                latencyEmaMs = latencyMs ?: s.latencyEmaMs
            )
        } else {
            recordFailure(
                slot = slot,
                kind = failureKind ?: KeyFailureKind.TRANSIENT,
                reason = errorMsg ?: "Verification failed",
                nowMs = nowMs
            )
        }
    }

    fun publicSummaries(nowMs: Long = System.currentTimeMillis()): List<ApiKeyPublicInfo> =
        slots.map { s ->
            val remainingSecs = s.cooldownUntilEpochMs?.let { ((it - nowMs) / 1000L).coerceAtLeast(0L) } ?: 0L
            val effectiveHealth = if (s.health == KeyHealth.COOLDOWN && remainingSecs == 0L) {
                KeyHealth.HEALTHY
            } else {
                s.health
            }
            ApiKeyPublicInfo(
                slot = s.slot,
                label = s.label,
                maskedKey = maskApiKey(s.key),
                keyFormat = detectKeyFormat(s.key),
                hasKey = s.key.trim().isNotEmpty(),
                enabled = s.enabled,
                health = effectiveHealth,
                latencyEmaMs = s.latencyEmaMs,
                successCount = s.successCount,
                errorCount = s.errorCount,
                cooldownRemainingSecs = remainingSecs,
                lastUsedAtEpochMs = s.lastUsedAtEpochMs,
                lastTestedAtEpochMs = s.lastTestedAtEpochMs,
                lastError = s.lastError
            )
        }

    fun toJsonString(): String {
        val arr = JSONArray()
        for (s in slots) {
            arr.put(s.toJson())
        }
        return JSONObject()
            .put("strategy", strategy.configValue)
            .put("roundRobinCursor", roundRobinCursor)
            .put("slots", arr)
            .toString()
    }

    companion object {
        fun defaultSlots(): List<ApiKeySlot> =
            (1..MAX_API_KEYS).map { ApiKeySlot(slot = it) }

        private fun normalizeSlots(raw: List<ApiKeySlot>): List<ApiKeySlot> {
            val base = defaultSlots().toMutableList()
            for (item in raw) {
                if (item.slot in 1..MAX_API_KEYS) {
                    base[item.slot - 1] = item
                }
            }
            return base
        }

        fun fromJsonString(json: String): ApiKeyPool {
            val root = JSONObject(json)
            val strategy = RotationStrategy.fromString(root.optNullableString("strategy"))
            val cursor = root.optInt("roundRobinCursor", 0)
            val arr = root.optJSONArray("slots") ?: JSONArray()
            val parsed = (0 until arr.length()).mapNotNull { i ->
                arr.optJSONObject(i)?.let { ApiKeySlot.fromJson(it) }
            }
            return ApiKeyPool(strategy = strategy, roundRobinCursor = cursor, slots = parsed)
        }

        fun maskApiKey(key: String): String {
            val trimmed = key.trim()
            if (trimmed.isEmpty()) return ""
            if (trimmed.length <= 10) return "••••••••"
            return "${trimmed.take(6)}••••${trimmed.takeLast(4)}"
        }

        fun detectKeyFormat(key: String): String {
            val t = key.trim()
            return when {
                t.isEmpty() -> "Empty"
                t.startsWith("AQ.") -> "AI Studio (AQ)"
                t.startsWith("AIza") -> "AI Studio (AIza)"
                else -> "Custom Key"
            }
        }

        fun classifyHttpStatus(code: Int, body: String): KeyFailureKind = when {
            code == 401 || code == 403 -> KeyFailureKind.INVALID_AUTH
            code == 400 && (body.contains("API_KEY_INVALID") || body.contains("API key not valid")) ->
                KeyFailureKind.INVALID_AUTH
            code == 429 -> KeyFailureKind.RATE_LIMITED
            else -> KeyFailureKind.TRANSIENT
        }

        fun classifyErrorText(text: String): KeyFailureKind {
            val lower = text.lowercase()
            return when {
                lower.contains("403") ||
                    lower.contains("401") ||
                    lower.contains("api_key_invalid") ||
                    lower.contains("api key not valid") ||
                    lower.contains("permission_denied") ||
                    lower.contains("unauthenticated") -> KeyFailureKind.INVALID_AUTH
                lower.contains("429") ||
                    lower.contains("resource_exhausted") ||
                    lower.contains("quota") ||
                    lower.contains("rate limit") -> KeyFailureKind.RATE_LIMITED
                else -> KeyFailureKind.TRANSIENT
            }
        }

        fun summarizeApiError(body: String): String {
            runCatching {
                val root = JSONObject(body)
                val msg = root.optJSONObject("error")?.optNullableString("message")
                if (!msg.isNullOrBlank()) return msg
            }
            return body.take(180)
        }
    }
}

/**
 * Thread-safe, Keystore-persisted manager for the 5-slot Gemini API key vault plus live verification.
 */
class ApiKeyPoolManager(
    private val storage: KeyPoolStorage,
    private val httpClient: OkHttpClient = defaultHttpClient()
) {
    private val lock = Any()
    private var pool: ApiKeyPool = loadInternal()

    private fun loadInternal(): ApiKeyPool {
        val raw = storage.load() ?: return ApiKeyPool()
        return runCatching { ApiKeyPool.fromJsonString(raw) }.getOrElse { ApiKeyPool() }
    }

    private fun persistLocked() {
        storage.save(pool.toJsonString())
    }

    fun reload() = synchronized(lock) {
        pool = loadInternal()
    }

    fun strategy(): RotationStrategy = synchronized(lock) { pool.strategy }

    fun setStrategy(strategy: RotationStrategy) = synchronized(lock) {
        pool.strategy = strategy
        persistLocked()
    }

    fun setSlotKey(slot: Int, key: String, label: String? = null, enabled: Boolean? = null) =
        synchronized(lock) {
            pool.setSlotKey(slot, key, label, enabled)
            persistLocked()
        }

    fun clearSlot(slot: Int) = synchronized(lock) {
        pool.clearSlot(slot)
        persistLocked()
    }

    fun configuredCount(): Int = synchronized(lock) { pool.configuredCount() }

    fun publicSummaries(): List<ApiKeyPublicInfo> = synchronized(lock) {
        pool.publicSummaries(System.currentTimeMillis())
    }

    fun rawKeyForSlot(slot: Int): String? = synchronized(lock) {
        pool.rawKeyForSlot(slot)
    }

    fun slotLabel(slot: Int): String = synchronized(lock) {
        pool.slots.getOrNull(slot - 1)?.label ?: "Key #$slot"
    }

    fun selectNext(excludeSlots: Set<Int> = emptySet()): Result<Pair<Int, String>> =
        synchronized(lock) {
            val res = pool.selectNext(excludeSlots, System.currentTimeMillis())
            if (res.isSuccess) persistLocked()
            res
        }

    fun recordSuccess(slot: Int, latencyMs: Long) = synchronized(lock) {
        pool.recordSuccess(slot, latencyMs, System.currentTimeMillis())
        persistLocked()
    }

    fun recordFailure(slot: Int, kind: KeyFailureKind, reason: String) = synchronized(lock) {
        pool.recordFailure(slot, kind, reason, System.currentTimeMillis())
        persistLocked()
    }

    fun recordTestResult(result: KeyTestResult) = synchronized(lock) {
        val slot = result.slot ?: return@synchronized
        pool.recordTestResult(
            slot = slot,
            ok = result.ok,
            latencyMs = result.latencyMs,
            failureKind = result.failureKind,
            errorMsg = if (result.ok) null else result.message,
            nowMs = System.currentTimeMillis()
        )
        persistLocked()
    }

    /**
     * Live verification against both HTTP model metadata endpoint and real
     * `gemini-transcribe-live-1` WebSocket `setupComplete` handshake.
     * Supports both `AQ.*` and `AIza*` keys identically.
     */
    suspend fun testKey(apiKey: String, slot: Int? = null): KeyTestResult =
        withContext(Dispatchers.IO) {
            val trimmed = apiKey.trim()
            if (trimmed.isEmpty()) {
                return@withContext KeyTestResult(
                    slot = slot,
                    ok = false,
                    failureKind = KeyFailureKind.INVALID_AUTH,
                    message = "API key is empty."
                )
            }

            val t0 = System.nanoTime()

            // 1) HTTP check on /v1beta/models/gemini-transcribe-live-1?key=...
            val httpReq = Request.Builder()
                .url(GeminiProtocol.buildModelInfoUrl(trimmed))
                .get()
                .build()

            val httpResp = try {
                httpClient.newCall(httpReq).execute()
            } catch (t: Throwable) {
                val msg = t.message ?: t.javaClass.simpleName
                val res = KeyTestResult(
                    slot = slot,
                    ok = false,
                    httpOk = false,
                    wsSetupOk = false,
                    failureKind = KeyFailureKind.TRANSIENT,
                    message = "Network error reaching Gemini API: $msg"
                )
                if (slot != null) recordTestResult(res)
                return@withContext res
            }

            httpResp.use { resp ->
                val bodyText = resp.body?.string().orEmpty()
                if (!resp.isSuccessful) {
                    val kind = ApiKeyPool.classifyHttpStatus(resp.code, bodyText)
                    val res = KeyTestResult(
                        slot = slot,
                        ok = false,
                        httpOk = false,
                        wsSetupOk = false,
                        failureKind = kind,
                        message = "HTTP ${resp.code}: ${ApiKeyPool.summarizeApiError(bodyText)}"
                    )
                    if (slot != null) recordTestResult(res)
                    return@withContext res
                }
            }

            // 2) WebSocket setupComplete check against gemini-transcribe-live-1
            val deferred = CompletableDeferred<KeyTestResult>()
            val wsReq = Request.Builder()
                .url(GeminiProtocol.buildLiveWsUrl(trimmed))
                .build()

            val ws = httpClient.newWebSocket(wsReq, object : WebSocketListener() {
                override fun onOpen(webSocket: WebSocket, response: Response) {
                    val setupMsg = GeminiProtocol.buildSetupMessage(SessionSetupOptions())
                    if (!webSocket.send(setupMsg)) {
                        deferred.complete(
                            KeyTestResult(
                                slot = slot,
                                ok = false,
                                httpOk = true,
                                wsSetupOk = false,
                                failureKind = KeyFailureKind.TRANSIENT,
                                message = "Failed to send WebSocket setup message"
                            )
                        )
                    }
                }

                override fun onMessage(webSocket: WebSocket, text: String) {
                    runCatching { GeminiProtocol.parseServerMessage(text) }.onSuccess { parsed ->
                        parsed.error?.let { err ->
                            val msg = err.message ?: "API error"
                            deferred.complete(
                                KeyTestResult(
                                    slot = slot,
                                    ok = false,
                                    httpOk = true,
                                    wsSetupOk = false,
                                    failureKind = ApiKeyPool.classifyErrorText(msg),
                                    message = msg
                                )
                            )
                            webSocket.close(1000, "done")
                            return
                        }
                        if (parsed.setupComplete) {
                            val rttMs = TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - t0)
                            deferred.complete(
                                KeyTestResult(
                                    slot = slot,
                                    ok = true,
                                    latencyMs = rttMs,
                                    httpOk = true,
                                    wsSetupOk = true,
                                    failureKind = null,
                                    message = "Verified (${rttMs} ms RTT)"
                                )
                            )
                            webSocket.close(1000, "verified")
                        }
                    }
                }

                override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                    if (!deferred.isCompleted) {
                        deferred.complete(
                            KeyTestResult(
                                slot = slot,
                                ok = false,
                                httpOk = true,
                                wsSetupOk = false,
                                failureKind = KeyFailureKind.TRANSIENT,
                                message = "WebSocket closed before setupComplete ($code: $reason)"
                            )
                        )
                    }
                }

                override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                    if (!deferred.isCompleted) {
                        val msg = buildString {
                            if (response != null) append("HTTP ${response.code}: ")
                            append(t.message ?: t.javaClass.simpleName)
                        }
                        deferred.complete(
                            KeyTestResult(
                                slot = slot,
                                ok = false,
                                httpOk = true,
                                wsSetupOk = false,
                                failureKind = ApiKeyPool.classifyErrorText(msg),
                                message = "WebSocket error: $msg"
                            )
                        )
                    }
                }
            })

            val finalRes = withTimeoutOrNull(10_000L) { deferred.await() }
                ?: run {
                    ws.cancel()
                    KeyTestResult(
                        slot = slot,
                        ok = false,
                        httpOk = true,
                        wsSetupOk = false,
                        failureKind = KeyFailureKind.TRANSIENT,
                        message = "Timed out waiting for setupComplete"
                    )
                }

            if (slot != null) {
                recordTestResult(finalRes)
            }
            finalRes
        }

    suspend fun testSlot(slot: Int): KeyTestResult {
        val raw = rawKeyForSlot(slot) ?: return KeyTestResult(
            slot = slot,
            ok = false,
            failureKind = KeyFailureKind.INVALID_AUTH,
            message = "Slot #$slot is empty."
        )
        return testKey(raw, slot)
    }

    companion object {
        fun defaultHttpClient(): OkHttpClient = OkHttpClient.Builder()
            .connectTimeout(10, TimeUnit.SECONDS)
            .readTimeout(15, TimeUnit.SECONDS)
            .writeTimeout(15, TimeUnit.SECONDS)
            .pingInterval(20, TimeUnit.SECONDS)
            .build()
    }
}
