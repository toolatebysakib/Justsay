package com.kotha.keyboard

import android.app.Application
import androidx.appcompat.app.AppCompatDelegate
import com.kotha.keyboard.core.AndroidKeystoreStorage
import com.kotha.keyboard.core.ApiKeyPoolManager
import com.kotha.keyboard.core.AppTheme
import com.kotha.keyboard.core.AudioVaultStore
import com.kotha.keyboard.core.GeminiLiveClient
import com.kotha.keyboard.core.SettingsStore
import okhttp3.OkHttpClient

class KothaApp : Application() {
    lateinit var httpClient: OkHttpClient
        private set
    lateinit var settingsStore: SettingsStore
        private set
    lateinit var keyPoolManager: ApiKeyPoolManager
        private set
    lateinit var vaultStore: AudioVaultStore
        private set
    lateinit var geminiLiveClient: GeminiLiveClient
        private set

    override fun onCreate() {
        super.onCreate()
        httpClient = ApiKeyPoolManager.defaultHttpClient()
        settingsStore = SettingsStore(filesDir)
        keyPoolManager = ApiKeyPoolManager(AndroidKeystoreStorage(this), httpClient)
        vaultStore = AudioVaultStore(filesDir)
        geminiLiveClient = GeminiLiveClient(keyPoolManager, vaultStore, httpClient)

        val cfg = settingsStore.load()
        applyAppTheme(cfg.theme)
        if (cfg.audioVaultRetentionDays > 0) {
            vaultStore.pruneOlderThanDays(cfg.audioVaultRetentionDays)
        }
    }

    fun applyAppTheme(theme: AppTheme) {
        val mode = when (theme) {
            AppTheme.SYSTEM -> AppCompatDelegate.MODE_NIGHT_FOLLOW_SYSTEM
            AppTheme.LIGHT -> AppCompatDelegate.MODE_NIGHT_NO
            AppTheme.DARK -> AppCompatDelegate.MODE_NIGHT_YES
        }
        AppCompatDelegate.setDefaultNightMode(mode)
    }
}
