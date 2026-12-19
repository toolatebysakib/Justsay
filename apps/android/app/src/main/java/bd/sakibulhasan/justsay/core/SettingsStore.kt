package bd.sakibulhasan.justsay.core

import android.content.Context
import android.content.SharedPreferences

enum class TranscriptionMode(val wireValue: String) {
    SMART("SMART"),
    VERBATIM("VERBATIM");

    companion object {
        fun fromWire(value: String?): TranscriptionMode =
            if (value.equals("VERBATIM", ignoreCase = true)) VERBATIM else SMART
    }
}

class SettingsStore(context: Context) {

    private val prefs: SharedPreferences =
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    var transcriptionMode: TranscriptionMode
        get() = TranscriptionMode.fromWire(prefs.getString(KEY_MODE, TranscriptionMode.SMART.wireValue))
        set(value) = prefs.edit().putString(KEY_MODE, value.wireValue).apply()

    var soundCuesEnabled: Boolean
        get() = prefs.getBoolean(KEY_SOUND_CUES, true)
        set(value) = prefs.edit().putBoolean(KEY_SOUND_CUES, value).apply()

    var hapticsEnabled: Boolean
        get() = prefs.getBoolean(KEY_HAPTICS, true)
        set(value) = prefs.edit().putBoolean(KEY_HAPTICS, value).apply()

    var ballSideRight: Boolean
        get() = prefs.getBoolean(KEY_BALL_SIDE_RIGHT, true)
        set(value) = prefs.edit().putBoolean(KEY_BALL_SIDE_RIGHT, value).apply()

    var ballYFraction: Float
        get() = prefs.getFloat(KEY_BALL_Y_FRACTION, 0.36f).coerceIn(0.08f, 0.85f)
        set(value) = prefs.edit().putFloat(KEY_BALL_Y_FRACTION, value.coerceIn(0.08f, 0.85f)).apply()

    var lastTranscript: String
        get() = prefs.getString(KEY_LAST_TRANSCRIPT, "") ?: ""
        set(value) = prefs.edit().putString(KEY_LAST_TRANSCRIPT, value).apply()

    companion object {
        private const val PREFS_NAME = "justsay_settings"
        private const val KEY_MODE = "transcription_mode"
        private const val KEY_SOUND_CUES = "sound_cues_enabled"
        private const val KEY_HAPTICS = "haptics_enabled"
        private const val KEY_BALL_SIDE_RIGHT = "ball_side_right"
        private const val KEY_BALL_Y_FRACTION = "ball_y_fraction"
        private const val KEY_LAST_TRANSCRIPT = "last_transcript"
    }
}
