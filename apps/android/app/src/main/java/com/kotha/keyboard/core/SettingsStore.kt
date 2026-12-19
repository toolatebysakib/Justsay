package com.kotha.keyboard.core

import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.time.Instant

enum class AppTheme(val configValue: String) {
    SYSTEM("system"),
    LIGHT("light"),
    DARK("dark");

    companion object {
        fun fromString(value: String?): AppTheme =
            entries.firstOrNull { it.configValue.equals(value?.trim(), ignoreCase = true) } ?: SYSTEM
    }
}

data class TextSnippet(
    val trigger: String,
    val replacement: String
) {
    fun toJson(): JSONObject = JSONObject()
        .put("trigger", trigger)
        .put("replacement", replacement)

    companion object {
        fun fromJson(obj: JSONObject): TextSnippet = TextSnippet(
            trigger = obj.optString("trigger", ""),
            replacement = obj.optString("replacement", "")
        )
    }
}

data class AppConfig(
    val schemaVersion: Int = 2,
    val transcriptionMode: TranscriptionMode = TranscriptionMode.SMART,
    val vadMode: VadMode = VadMode.MANUAL,
    val languageCodes: List<String> = emptyList(),
    val customVocabulary: List<String> = defaultVocabulary(),
    val snippets: List<TextSnippet> = emptyList(),
    val audioVaultRetentionDays: Int = 30,
    val theme: AppTheme = AppTheme.SYSTEM,
    val banglaPhoneticEnabled: Boolean = true,
    val numberRowEnabled: Boolean = false,
    val hapticsEnabled: Boolean = true,
    val autoCapitalize: Boolean = true
) {
    fun sanitized(): AppConfig {
        val cleanVocab = customVocabulary
            .asSequence()
            .map { it.trim() }
            .filter { it.isNotEmpty() }
            .distinct()
            .take(GeminiProtocol.MAX_CUSTOM_VOCABULARY)
            .toList()
        val cleanLangs = languageCodes
            .asSequence()
            .map { it.trim() }
            .filter { it.isNotEmpty() }
            .distinct()
            .toList()
        return copy(
            customVocabulary = cleanVocab,
            languageCodes = cleanLangs,
            audioVaultRetentionDays = audioVaultRetentionDays.coerceAtLeast(0)
        )
    }

    fun applySnippets(input: String): String {
        var out = input
        for (snip in snippets) {
            val trig = snip.trigger.trim()
            val repl = snip.replacement.trim()
            if (trig.isEmpty() || repl.isEmpty()) continue
            if (out.equals(trig, ignoreCase = true)) return repl

            val regex = Regex("(?i)(?<=^|\\W)" + Regex.escape(trig) + "(?=$|\\W)")
            out = regex.replace(out, Regex.escapeReplacement(repl))
        }
        return out
    }

    fun toJson(): JSONObject = JSONObject().apply {
        val s = sanitized()
        put("schemaVersion", s.schemaVersion)
        put("transcriptionMode", s.transcriptionMode.wireValue)
        put("vadMode", s.vadMode.configValue)
        put("languageCodes", JSONArray(s.languageCodes))
        put("customVocabulary", JSONArray(s.customVocabulary))
        put("snippets", JSONArray(s.snippets.map { it.toJson() }))
        put("audioVaultRetentionDays", s.audioVaultRetentionDays)
        put("theme", s.theme.configValue)
        put("banglaPhoneticEnabled", s.banglaPhoneticEnabled)
        put("numberRowEnabled", s.numberRowEnabled)
        put("hapticsEnabled", s.hapticsEnabled)
        put("autoCapitalize", s.autoCapitalize)
    }

    companion object {
        fun defaultVocabulary(): List<String> = listOf(
            "Kotha",
            "Gemini",
            "WhatsApp",
            "Instagram",
            "Claude"
        )

        fun fromJson(obj: JSONObject): AppConfig {
            val langs = obj.optJSONArray("languageCodes")?.let { arr ->
                (0 until arr.length()).mapNotNull { arr.optString(it)?.takeIf { s -> s.isNotBlank() } }
            } ?: emptyList()

            val vocab = obj.optJSONArray("customVocabulary")?.let { arr ->
                (0 until arr.length()).mapNotNull { arr.optString(it)?.takeIf { s -> s.isNotBlank() } }
            } ?: defaultVocabulary()

            val snips = obj.optJSONArray("snippets")?.let { arr ->
                (0 until arr.length()).mapNotNull { i ->
                    arr.optJSONObject(i)?.let { TextSnippet.fromJson(it) }
                }
            } ?: emptyList()

            return AppConfig(
                schemaVersion = obj.optInt("schemaVersion", 2),
                transcriptionMode = TranscriptionMode.fromString(obj.optNullableString("transcriptionMode")),
                vadMode = VadMode.fromString(obj.optNullableString("vadMode")),
                languageCodes = langs,
                customVocabulary = vocab,
                snippets = snips,
                audioVaultRetentionDays = obj.optInt("audioVaultRetentionDays", 30),
                theme = AppTheme.fromString(obj.optNullableString("theme")),
                banglaPhoneticEnabled = obj.optBoolean("banglaPhoneticEnabled", true),
                numberRowEnabled = obj.optBoolean("numberRowEnabled", false),
                hapticsEnabled = obj.optBoolean("hapticsEnabled", true),
                autoCapitalize = obj.optBoolean("autoCapitalize", true)
            ).sanitized()
        }
    }
}

/**
 * Portable configuration bundle shared between Kotha Desktop and Kotha Android
 * (intentionally excludes raw API keys).
 */
data class PortableConfigBundle(
    val exportedAt: String,
    val config: AppConfig
) {
    fun toJsonString(): String = JSONObject()
        .put("exportedAt", exportedAt)
        .put("config", config.sanitized().toJson())
        .toString(2)

    companion object {
        fun fromJsonString(raw: String): PortableConfigBundle {
            val root = JSONObject(raw)
            val cfgObj = root.optJSONObject("config") ?: root
            val exportedAt = root.optNullableString("exportedAt") ?: Instant.now().toString()
            return PortableConfigBundle(
                exportedAt = exportedAt,
                config = AppConfig.fromJson(cfgObj)
            )
        }
    }
}

class SettingsStore(private val rootDir: File) {
    private val configFile = File(rootDir, "config.json")
    private val lock = Any()

    fun load(): AppConfig = synchronized(lock) {
        if (!configFile.exists()) return AppConfig()
        return runCatching {
            AppConfig.fromJson(JSONObject(configFile.readText()))
        }.getOrElse { AppConfig() }
    }

    fun save(config: AppConfig): AppConfig = synchronized(lock) {
        rootDir.mkdirs()
        val clean = config.sanitized()
        configFile.writeText(clean.toJson().toString(2))
        clean
    }

    fun update(transform: (AppConfig) -> AppConfig): AppConfig = synchronized(lock) {
        val updated = transform(load()).sanitized()
        save(updated)
    }

    fun exportPortableBundleJson(): String = synchronized(lock) {
        PortableConfigBundle(
            exportedAt = Instant.now().toString(),
            config = load()
        ).toJsonString()
    }

    fun importPortableBundleJson(rawJson: String): AppConfig = synchronized(lock) {
        val bundle = PortableConfigBundle.fromJsonString(rawJson)
        save(bundle.config)
    }
}
