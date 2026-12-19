package bd.sakibulhasan.justsay.core

import android.content.Context
import android.media.AudioAttributes
import android.media.SoundPool
import bd.sakibulhasan.justsay.R

/**
 * Plays Epidemic Sound Pack A (Minimal Bubbly) start/end cues via low-latency SoundPool.
 */
class SoundCuePlayer(context: Context) {

    private val pool: SoundPool = SoundPool.Builder()
        .setMaxStreams(2)
        .setAudioAttributes(
            AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_ASSISTANCE_SONIFICATION)
                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                .build()
        )
        .build()

    private val startId: Int = pool.load(context, R.raw.start, 1)
    private val endId: Int = pool.load(context, R.raw.end, 1)

    fun playStart() {
        pool.play(startId, 0.8f, 0.8f, 1, 0, 1.0f)
    }

    fun playEnd() {
        pool.play(endId, 0.8f, 0.8f, 1, 0, 1.0f)
    }

    fun release() {
        pool.release()
    }
}
