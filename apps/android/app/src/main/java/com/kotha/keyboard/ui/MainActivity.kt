package com.kotha.keyboard.ui

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Bundle
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import androidx.fragment.app.Fragment
import com.google.android.material.bottomnavigation.BottomNavigationView
import com.google.android.material.snackbar.Snackbar
import com.kotha.keyboard.KothaApp
import com.kotha.keyboard.R

class MainActivity : AppCompatActivity() {

    private lateinit var bottomNav: BottomNavigationView
    private var currentTabId: Int = R.id.nav_setup

    private val requestMicLauncher =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
            val msg = if (granted) {
                "Microphone permission granted for Gemini Live dictation."
            } else {
                "Microphone permission denied. Grant it to use voice dictation."
            }
            Snackbar.make(findViewById(android.R.id.content), msg, Snackbar.LENGTH_SHORT).show()
            refreshCurrentFragment()
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        val app = applicationContext as KothaApp
        app.applyAppTheme(app.settingsStore.load().theme)

        bottomNav = findViewById(R.id.bottomNav)
        bottomNav.setOnItemSelectedListener { item ->
            switchTab(item.itemId)
            true
        }

        if (savedInstanceState == null) {
            val initialTab = tabIdFromIntent(intent)
            currentTabId = initialTab
            bottomNav.selectedItemId = initialTab
            showFragmentForTab(initialTab)
        } else {
            currentTabId = savedInstanceState.getInt(KEY_CURRENT_TAB, R.id.nav_setup)
        }

        handleIntentExtras(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        val tabId = tabIdFromIntent(intent)
        if (::bottomNav.isInitialized) {
            bottomNav.selectedItemId = tabId
        }
        handleIntentExtras(intent)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putInt(KEY_CURRENT_TAB, currentTabId)
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) {
            // Immediately refresh SetupFragment when returning from Android IME picker or Settings
            refreshCurrentFragment()
        }
    }

    fun requestMicPermission() {
        val granted = ContextCompat.checkSelfPermission(
            this,
            Manifest.permission.RECORD_AUDIO
        ) == PackageManager.PERMISSION_GRANTED
        if (!granted) {
            requestMicLauncher.launch(Manifest.permission.RECORD_AUDIO)
        } else {
            refreshCurrentFragment()
        }
    }

    fun navigateToTab(tabId: Int) {
        if (::bottomNav.isInitialized) {
            bottomNav.selectedItemId = tabId
        }
    }

    private fun handleIntentExtras(intent: Intent?) {
        if (intent?.getBooleanExtra(EXTRA_REQUEST_MIC, false) == true) {
            requestMicPermission()
        }
    }

    private fun tabIdFromIntent(intent: Intent?): Int = when (intent?.getStringExtra(EXTRA_TAB)) {
        "keys" -> R.id.nav_keys
        "vault" -> R.id.nav_vault
        "settings" -> R.id.nav_settings
        else -> R.id.nav_setup
    }

    private fun switchTab(itemId: Int) {
        currentTabId = itemId
        showFragmentForTab(itemId)
    }

    private fun showFragmentForTab(itemId: Int) {
        val tag = "tab_$itemId"
        val existing = supportFragmentManager.findFragmentByTag(tag)
        val fragment: Fragment = existing ?: when (itemId) {
            R.id.nav_keys -> ApiKeysFragment()
            R.id.nav_vault -> VaultFragment()
            R.id.nav_settings -> SettingsFragment()
            else -> SetupFragment()
        }
        supportFragmentManager.beginTransaction()
            .replace(R.id.fragmentContainer, fragment, tag)
            .commit()
    }

    private fun refreshCurrentFragment() {
        val current = supportFragmentManager.findFragmentById(R.id.fragmentContainer)
        if (current is RefreshableTab) {
            current.refreshState()
        }
    }

    interface RefreshableTab {
        fun refreshState()
    }

    companion object {
        const val EXTRA_TAB = "kotha_tab"
        const val EXTRA_REQUEST_MIC = "request_mic"
        private const val KEY_CURRENT_TAB = "current_tab"
    }
}
