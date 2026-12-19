package com.kotha.keyboard.ime

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.view.View

/**
 * Live 24-band mirrored audio waveform view driven by 100ms PCM amplitude bands.
 */
class WaveformView(context: Context) : View(context) {
    private val bandCount = 24
    private val levels = FloatArray(bandCount) { 0.08f }
    private val barRect = RectF()
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)

    private var activeColor = Color.parseColor("#D94E34")
    private var idleColor = Color.parseColor("#88D94E34")

    fun applyTheme(colors: ImeColors) {
        activeColor = colors.vermilion
        idleColor = Color.argb(115, Color.red(colors.vermilion), Color.green(colors.vermilion), Color.blue(colors.vermilion))
        invalidate()
    }

    fun updateLevels(bands: FloatArray) {
        val count = minOf(bandCount, bands.size)
        for (i in 0 until bandCount) {
            val target = if (i < count) bands[i].coerceIn(0.06f, 1f) else 0.06f
            levels[i] = levels[i] * 0.35f + target * 0.65f
        }
        postInvalidateOnAnimation()
    }

    fun reset() {
        for (i in 0 until bandCount) {
            levels[i] = 0.08f
        }
        postInvalidateOnAnimation()
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return

        val slotW = w / bandCount
        val barW = (slotW * 0.56f).coerceAtLeast(3f)
        val corner = barW / 2f
        val centerY = h / 2f
        val maxHalfH = (h * 0.44f).coerceAtLeast(4f)

        for (i in 0 until bandCount) {
            val amp = levels[i]
            val halfH = (amp * maxHalfH).coerceAtLeast(barW * 0.7f)
            val cx = i * slotW + slotW / 2f
            barRect.set(cx - barW / 2f, centerY - halfH, cx + barW / 2f, centerY + halfH)
            paint.color = if (amp > 0.18f) activeColor else idleColor
            canvas.drawRoundRect(barRect, corner, corner, paint)
        }
    }
}
