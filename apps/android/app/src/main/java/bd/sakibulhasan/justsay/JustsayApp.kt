package bd.sakibulhasan.justsay

import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import android.os.Build
import bd.sakibulhasan.justsay.core.ApiKeyPool
import bd.sakibulhasan.justsay.core.SettingsStore
import bd.sakibulhasan.justsay.core.SoundCuePlayer

class JustsayApp : Application() {

    lateinit var settings: SettingsStore
        private set
    lateinit var keyPool: ApiKeyPool
        private set
    lateinit var soundFx: SoundCuePlayer
        private set

    override fun onCreate() {
        super.onCreate()
        settings = SettingsStore(this)
        keyPool = ApiKeyPool(this)
        soundFx = SoundCuePlayer(this)
        createNotificationChannel()
    }

    private fun createNotificationChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val channel = NotificationChannel(
                CHANNEL_ID,
                getString(R.string.notif_channel_name),
                NotificationManager.IMPORTANCE_LOW
            ).apply {
                setShowBadge(false)
                description = "Keeps the Justsay floating dictation ball ready."
            }
            val nm = getSystemService(NotificationManager::class.java)
            nm?.createNotificationChannel(channel)
        }
    }

    companion object {
        const val CHANNEL_ID = "justsay_floating_ball"
    }
}
