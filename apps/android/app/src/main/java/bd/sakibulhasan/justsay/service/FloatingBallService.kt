package bd.sakibulhasan.justsay.service

import android.app.Notification
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.provider.Settings
import android.util.TypedValue
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.Toast
import androidx.core.app.NotificationCompat
import bd.sakibulhasan.justsay.JustsayApp
import bd.sakibulhasan.justsay.R
import bd.sakibulhasan.justsay.core.AudioCaptureManager
import bd.sakibulhasan.justsay.core.GeminiLiveClient
import bd.sakibulhasan.justsay.ui.MainActivity
import kotlin.math.abs

/**
 * Messenger Chat Head-style minimal floating ball overlay.
 * - Zero outer glow so it looks crisp over both white and dark apps.
 * - Press & Hold (>180ms): start Gemini Live dictation.
 * - Release: stop & auto-paste into active text field (or copy to clipboard).
 * - Drag: reposition and snap cleanly to left/right edge.
 * - Quick tap: open Justsay companion app.
 */
class FloatingBallService : Service() {

    private lateinit var wm: WindowManager
    private lateinit var ballView: FrameLayout
    private lateinit var ballBg: GradientDrawable
    private lateinit var micIcon: ImageView
    private lateinit var ballParams: WindowManager.LayoutParams

    private val mainHandler = Handler(Looper.getMainLooper())
    private var dismissView: FrameLayout? = null

    private var audioCapture: AudioCaptureManager? = null
    private var liveClient: GeminiLiveClient? = null
    private var isRecording = false
    private var isTranscribing = false
    private var downTimeMs = 0L
    private var downRawX = 0f
    private var downRawY = 0f
    private var startX = 0
    private var startY = 0
    private var moved = false
    private var holdTriggered = false

    private val holdRunnable = Runnable {
        if (!moved && !isTranscribing) {
            holdTriggered = true
            startDictation()
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        isRunning = true
        wm = getSystemService(Context.WINDOW_SERVICE) as WindowManager

        startAsForeground()
        if (Settings.canDrawOverlays(this)) {
            createFloatingBall()
        } else {
            Toast.makeText(this, "Allow 'Display over other apps' first.", Toast.LENGTH_SHORT).show()
            stopSelf()
        }
    }

    private fun startAsForeground() {
        val openIntent = Intent(this, MainActivity::class.java)
        val pending = PendingIntent.getActivity(
            this,
            0,
            openIntent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )

        val notif: Notification = NotificationCompat.Builder(this, JustsayApp.CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_mic)
            .setContentTitle(getString(R.string.notif_title))
            .setContentText(getString(R.string.notif_text))
            .setOngoing(true)
            .setContentIntent(pending)
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .build()

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(NOTIF_ID, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE)
        } else {
            startForeground(NOTIF_ID, notif)
        }
    }

    private fun createFloatingBall() {
        val app = application as JustsayApp
        val sizePx = dp(54)
        val edgeMargin = dp(10)
        val dm = resources.displayMetrics

        // Clean minimal glass circle with ZERO outer glow
        ballBg = GradientDrawable().apply {
            shape = GradientDrawable.OVAL
            setColor(Color.parseColor("#E6111827"))
            setStroke(dp(1), Color.parseColor("#40FFFFFF"))
        }

        micIcon = ImageView(this).apply {
            setImageResource(R.drawable.ic_mic)
            setColorFilter(Color.WHITE)
            val pad = dp(15)
            setPadding(pad, pad, pad, pad)
        }

        ballView = FrameLayout(this).apply {
            background = ballBg
            elevation = 0f
            addView(
                micIcon,
                FrameLayout.LayoutParams(
                    FrameLayout.LayoutParams.MATCH_PARENT,
                    FrameLayout.LayoutParams.MATCH_PARENT
                )
            )
            setOnTouchListener(::handleBallTouch)
        }

        val initialX = if (app.settings.ballSideRight) {
            dm.widthPixels - sizePx - edgeMargin
        } else {
            edgeMargin
        }
        val initialY = (dm.heightPixels * app.settings.ballYFraction).toInt()

        ballParams = WindowManager.LayoutParams(
            sizePx,
            sizePx,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            x = initialX
            y = initialY
        }

        wm.addView(ballView, ballParams)
    }

    private fun handleBallTouch(v: View, event: MotionEvent): Boolean {
        val touchSlop = dp(10)
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downTimeMs = System.currentTimeMillis()
                downRawX = event.rawX
                downRawY = event.rawY
                startX = ballParams.x
                startY = ballParams.y
                moved = false
                holdTriggered = false
                mainHandler.postDelayed(holdRunnable, HOLD_THRESHOLD_MS)
                return true
            }

            MotionEvent.ACTION_MOVE -> {
                val dx = (event.rawX - downRawX).toInt()
                val dy = (event.rawY - downRawY).toInt()
                if (!holdTriggered && (abs(dx) > touchSlop || abs(dy) > touchSlop)) {
                    moved = true
                    mainHandler.removeCallbacks(holdRunnable)
                    ensureDismissTarget()
                }
                if (moved && !isRecording) {
                    val dm = resources.displayMetrics
                    ballParams.x = (startX + dx).coerceIn(0, dm.widthPixels - ballParams.width)
                    ballParams.y = (startY + dy).coerceIn(dp(24), dm.heightPixels - ballParams.height - dp(24))
                    wm.updateViewLayout(ballView, ballParams)
                    updateDismissHighlight(event.rawY)
                }
                return true
            }

            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                mainHandler.removeCallbacks(holdRunnable)
                val overDismiss = moved && isOverDismissTarget(event.rawY)
                removeDismissTarget()

                if (holdTriggered || isRecording) {
                    stopDictationAndInsert()
                    return true
                }

                if (moved) {
                    if (overDismiss) {
                        stopSelf()
                    } else {
                        snapToEdge()
                    }
                    return true
                }

                val elapsed = System.currentTimeMillis() - downTimeMs
                if (elapsed < HOLD_THRESHOLD_MS) {
                    val open = Intent(this, MainActivity::class.java).apply {
                        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    }
                    startActivity(open)
                }
                return true
            }
        }
        return false
    }

    private fun startDictation() {
        val app = application as JustsayApp
        if (!app.keyPool.hasAnyKey()) {
            Toast.makeText(this, "Add a Gemini API key in Justsay first.", Toast.LENGTH_SHORT).show()
            return
        }

        isRecording = true
        updateBallState(recording = true, busy = false)
        if (app.settings.hapticsEnabled) vibrateTick()
        if (app.settings.soundCuesEnabled) app.soundFx.playStart()

        val client = GeminiLiveClient(
            keyPool = app.keyPool,
            mode = app.settings.transcriptionMode,
            onPartial = { /* Live text streams smoothly in background */ },
            onError = { err ->
                mainHandler.post {
                    Toast.makeText(this, "Justsay: $err", Toast.LENGTH_SHORT).show()
                }
            }
        )
        if (!client.start()) {
            isRecording = false
            updateBallState(recording = false, busy = false)
            return
        }
        liveClient = client

        val capture = AudioCaptureManager(
            onChunk = { pcm -> client.sendAudioChunk(pcm) },
            onLevel = { level ->
                mainHandler.post {
                    if (isRecording) {
                        val scale = 1.0f + (level * 0.16f)
                        ballView.scaleX = scale
                        ballView.scaleY = scale
                    }
                }
            }
        )
        if (!capture.start()) {
            client.close()
            liveClient = null
            isRecording = false
            updateBallState(recording = false, busy = false)
            Toast.makeText(this, "Microphone permission required.", Toast.LENGTH_SHORT).show()
            return
        }
        audioCapture = capture
    }

    private fun stopDictationAndInsert() {
        if (!isRecording) return
        val app = application as JustsayApp
        isRecording = false
        isTranscribing = true
        ballView.scaleX = 1.0f
        ballView.scaleY = 1.0f
        updateBallState(recording = false, busy = true)

        if (app.settings.soundCuesEnabled) app.soundFx.playEnd()

        val capture = audioCapture
        val client = liveClient
        audioCapture = null
        liveClient = null

        Thread({
            capture?.stop()
            val text = client?.finishAndAwait().orEmpty().trim()
            mainHandler.post {
                isTranscribing = false
                updateBallState(recording = false, busy = false)
                if (text.isNotEmpty()) {
                    app.settings.lastTranscript = text
                    val inserted = JustsayAccessibilityService.tryInsertText(this, text)
                    if (!inserted) {
                        Toast.makeText(this, "Copied to clipboard", Toast.LENGTH_SHORT).show()
                    }
                }
            }
        }, "justsay-finish-dictation").apply {
            isDaemon = true
            start()
        }
    }

    private fun updateBallState(recording: Boolean, busy: Boolean) {
        when {
            recording -> {
                ballBg.setColor(Color.parseColor("#F0DC2626"))
                ballBg.setStroke(dp(1), Color.parseColor("#80FFFFFF"))
            }
            busy -> {
                ballBg.setColor(Color.parseColor("#E6374151"))
                ballBg.setStroke(dp(1), Color.parseColor("#60FFFFFF"))
                ballView.alpha = 0.8f
            }
            else -> {
                ballBg.setColor(Color.parseColor("#E6111827"))
                ballBg.setStroke(dp(1), Color.parseColor("#40FFFFFF"))
                ballView.alpha = 1.0f
            }
        }
    }

    private fun snapToEdge() {
        val dm = resources.displayMetrics
        val margin = dp(10)
        val snapRight = ballParams.x + (ballParams.width / 2) > dm.widthPixels / 2
        ballParams.x = if (snapRight) dm.widthPixels - ballParams.width - margin else margin
        wm.updateViewLayout(ballView, ballParams)

        val app = application as JustsayApp
        app.settings.ballSideRight = snapRight
        app.settings.ballYFraction = ballParams.y.toFloat() / dm.heightPixels.coerceAtLeast(1)
    }

    private fun ensureDismissTarget() {
        if (dismissView != null) return
        val size = dp(52)
        val bg = GradientDrawable().apply {
            shape = GradientDrawable.OVAL
            setColor(Color.parseColor("#CC111827"))
            setStroke(dp(1), Color.parseColor("#55FFFFFF"))
        }
        val icon = ImageView(this).apply {
            setImageResource(R.drawable.ic_close)
            val pad = dp(14)
            setPadding(pad, pad, pad, pad)
        }
        val view = FrameLayout(this).apply {
            background = bg
            addView(icon)
        }
        val params = WindowManager.LayoutParams(
            size,
            size,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE,
            PixelFormat.TRANSLUCENT
        ).apply {
            gravity = Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL
            y = dp(42)
        }
        dismissView = view
        wm.addView(view, params)
    }

    private fun isOverDismissTarget(rawY: Float): Boolean =
        rawY > resources.displayMetrics.heightPixels - dp(120)

    private fun updateDismissHighlight(rawY: Float) {
        val target = dismissView ?: return
        val over = isOverDismissTarget(rawY)
        val bg = target.background as? GradientDrawable ?: return
        bg.setColor(Color.parseColor(if (over) "#E6DC2626" else "#CC111827"))
        target.scaleX = if (over) 1.15f else 1.0f
        target.scaleY = if (over) 1.15f else 1.0f
    }

    private fun removeDismissTarget() {
        dismissView?.let {
            try {
                wm.removeView(it)
            } catch (_: Exception) {
            }
        }
        dismissView = null
    }

    private fun vibrateTick() {
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                val vm = getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as? VibratorManager
                vm?.defaultVibrator?.vibrate(
                    VibrationEffect.createOneShot(18, VibrationEffect.DEFAULT_AMPLITUDE)
                )
            } else {
                @Suppress("DEPRECATION")
                val v = getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
                v?.vibrate(VibrationEffect.createOneShot(18, VibrationEffect.DEFAULT_AMPLITUDE))
            }
        } catch (_: Exception) {
        }
    }

    private fun dp(value: Int): Int =
        TypedValue.applyDimension(
            TypedValue.COMPLEX_UNIT_DIP,
            value.toFloat(),
            resources.displayMetrics
        ).toInt()

    override fun onDestroy() {
        isRunning = false
        mainHandler.removeCallbacks(holdRunnable)
        audioCapture?.stop()
        liveClient?.close()
        removeDismissTarget()
        if (::ballView.isInitialized) {
            try {
                wm.removeView(ballView)
            } catch (_: Exception) {
            }
        }
        super.onDestroy()
    }

    companion object {
        private const val NOTIF_ID = 2401
        private const val HOLD_THRESHOLD_MS = 180L

        @Volatile
        var isRunning: Boolean = false
            private set

        fun start(context: Context) {
            val intent = Intent(context, FloatingBallService::class.java)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(intent)
            } else {
                context.startService(intent)
            }
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, FloatingBallService::class.java))
        }
    }
}
