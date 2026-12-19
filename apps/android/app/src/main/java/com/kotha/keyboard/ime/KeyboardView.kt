package com.kotha.keyboard.ime

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Handler
import android.os.Looper
import android.util.TypedValue
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.widget.LinearLayout
import android.widget.PopupWindow
import android.widget.TextView
import kotlin.math.abs

enum class KeyboardLayoutMode {
    QWERTY_EN,
    QWERTY_BN,
    SYMBOLS_PRIMARY,
    SYMBOLS_SECONDARY
}

enum class ShiftState {
    NORMAL,
    SHIFTED,
    CAPS_LOCK
}

class KeyboardView(context: Context) : View(context) {

    interface Listener {
        fun onCharacter(text: String)
        fun onBackspace()
        fun onDeleteWord()
        fun onSpace()
        fun onCursorStep(delta: Int)
        fun onActionKey()
        fun onToggleLanguage()
        fun onSwitchInputMethod()
        fun onKeyPressHaptic()
    }

    var listener: Listener? = null

    private enum class KeyKind {
        CHAR,
        SHIFT,
        BACKSPACE,
        SYMBOLS_PRIMARY,
        SYMBOLS_SECONDARY,
        ABC_RETURN,
        GLOBE,
        SPACE,
        ACTION
    }

    private data class KeyDef(
        val label: String,
        val output: String = label,
        val hint: String? = null,
        val kind: KeyKind = KeyKind.CHAR,
        val weight: Float = 1f,
        val alternates: List<String> = emptyList()
    )

    private data class KeySlot(
        val def: KeyDef,
        val rect: RectF
    )

    private var colors = ImeColors.LIGHT
    private var layoutMode = KeyboardLayoutMode.QWERTY_BN
    private var isBanglaLayout = true
    private var shiftState = ShiftState.NORMAL
    private var showNumberRow = false
    private var imeAction = EditorInfo.IME_ACTION_NONE

    private var keySlots: List<KeySlot> = emptyList()
    private val activePointers = mutableMapOf<Int, PointerSession>()

    private data class PointerSession(
        var key: KeySlot?,
        val startX: Float,
        val startY: Float,
        var lastCursorX: Float,
        var lastDeleteWordX: Float,
        var consumedAsSwipe: Boolean = false,
        var longPressTriggered: Boolean = false,
        var alternateIndex: Int = -1
    )

    private val handler = Handler(Looper.getMainLooper())
    private var lastShiftTapTimeMs = 0L

    private val previewBubbleText = TextView(context).apply {
        gravity = Gravity.CENTER
        typeface = Typeface.DEFAULT_BOLD
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 24f)
    }
    private val previewPopup = PopupWindow(
        previewBubbleText,
        dp(52),
        dp(58),
        false
    ).apply {
        isTouchable = false
        elevation = dp(6).toFloat()
    }

    private val alternatesRow = LinearLayout(context).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        setPadding(dp(6), dp(4), dp(6), dp(4))
    }
    private var alternatesPopup: PopupWindow? = null
    private var currentAlternates: List<String> = emptyList()

    private val bgPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val shadowPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textAlign = Paint.Align.CENTER
    }
    private val hintPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textAlign = Paint.Align.RIGHT
    }
    private val spaceLabelPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textAlign = Paint.Align.CENTER
    }
    private val iconStrokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    private val iconFillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.FILL
    }
    private val iconPath = Path()
    private val tempRect = RectF()

    private var backspaceRepeatRunnable: Runnable? = null
    private var longPressRunnable: Runnable? = null

    fun setThemeColors(theme: ImeColors) {
        colors = theme
        invalidate()
    }

    fun setLanguageBangla(bangla: Boolean) {
        isBanglaLayout = bangla
        if (layoutMode == KeyboardLayoutMode.QWERTY_BN || layoutMode == KeyboardLayoutMode.QWERTY_EN) {
            layoutMode = if (bangla) KeyboardLayoutMode.QWERTY_BN else KeyboardLayoutMode.QWERTY_EN
        }
        shiftState = ShiftState.NORMAL
        rebuildKeySlots()
        invalidate()
    }

    fun setShowNumberRow(enabled: Boolean) {
        if (showNumberRow != enabled) {
            showNumberRow = enabled
            requestLayout()
            rebuildKeySlots()
            invalidate()
        }
    }

    fun setShiftState(state: ShiftState) {
        if (shiftState != state) {
            shiftState = state
            rebuildKeySlots()
            invalidate()
        }
    }

    fun getShiftState(): ShiftState = shiftState

    fun setImeAction(action: Int) {
        imeAction = action
        invalidate()
    }

    fun showSymbols() {
        layoutMode = KeyboardLayoutMode.SYMBOLS_PRIMARY
        rebuildKeySlots()
        invalidate()
    }

    fun showLetters() {
        layoutMode = if (isBanglaLayout) KeyboardLayoutMode.QWERTY_BN else KeyboardLayoutMode.QWERTY_EN
        rebuildKeySlots()
        invalidate()
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val w = MeasureSpec.getSize(widthMeasureSpec)
        val rowCount = (if (showNumberRow && isQwerty()) 5 else 4)
        val rowHeight = dp(52)
        val verticalPadding = dp(12)
        val desiredH = rowCount * rowHeight + verticalPadding
        setMeasuredDimension(w, desiredH)
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        rebuildKeySlots()
    }

    override fun onDetachedFromWindow() {
        cancelRepeatAndLongPress()
        dismissPopups()
        super.onDetachedFromWindow()
    }

    private fun isQwerty(): Boolean =
        layoutMode == KeyboardLayoutMode.QWERTY_EN || layoutMode == KeyboardLayoutMode.QWERTY_BN

    private fun rebuildKeySlots() {
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return

        val rows = buildRows()
        val padH = dp(4).toFloat()
        val padTop = dp(5).toFloat()
        val padBottom = dp(7).toFloat()
        val gapX = dp(5).toFloat()
        val gapY = dp(7).toFloat()

        val availH = h - padTop - padBottom - gapY * (rows.size - 1)
        val rowH = availH / rows.size

        val built = ArrayList<KeySlot>(48)
        rows.forEachIndexed { rIdx, row ->
            val top = padTop + rIdx * (rowH + gapY)
            val bottom = top + rowH
            val isCentered9KeyRow = isQwerty() &&
                ((showNumberRow && rIdx == 2) || (!showNumberRow && rIdx == 1))
            val sideInset = if (isCentered9KeyRow) (w - 2 * padH) * 0.05f else 0f
            val rowLeft = padH + sideInset
            val rowWidth = w - 2 * padH - 2 * sideInset

            val totalWeight = row.sumOf { it.weight.toDouble() }.toFloat()
            val totalGap = gapX * (row.size - 1)
            val unitW = (rowWidth - totalGap) / totalWeight

            var x = rowLeft
            row.forEach { def ->
                val kw = def.weight * unitW
                built.add(KeySlot(def, RectF(x, top, x + kw, bottom)))
                x += kw + gapX
            }
        }
        keySlots = built
    }

    private fun buildRows(): List<List<KeyDef>> {
        val rows = mutableListOf<List<KeyDef>>()

        if (isQwerty()) {
            val upper = shiftState != ShiftState.NORMAL
            if (showNumberRow) {
                rows.add(
                    listOf("1", "2", "3", "4", "5", "6", "7", "8", "9", "0").map { d ->
                        KeyDef(label = d, output = d, alternates = listOf(bengaliDigit(d)))
                    }
                )
            }

            val row1Letters = listOf("q", "w", "e", "r", "t", "y", "u", "i", "o", "p")
            val row1Digits = listOf("1", "2", "3", "4", "5", "6", "7", "8", "9", "0")
            rows.add(
                row1Letters.mapIndexed { idx, ch ->
                    val out = if (upper) ch.uppercase() else ch
                    val hint = if (isBanglaLayout) {
                        banglaKeyHint(out)
                    } else if (!showNumberRow) {
                        row1Digits[idx]
                    } else null
                    val alts = buildList {
                        if (!showNumberRow) add(row1Digits[idx])
                        addAll(letterAlternates(ch))
                    }
                    KeyDef(label = out, output = out, hint = hint, alternates = alts)
                }
            )

            val row2Letters = listOf("a", "s", "d", "f", "g", "h", "j", "k", "l")
            rows.add(
                row2Letters.map { ch ->
                    val out = if (upper) ch.uppercase() else ch
                    val hint = if (isBanglaLayout) banglaKeyHint(out) else null
                    KeyDef(label = out, output = out, hint = hint, alternates = letterAlternates(ch))
                }
            )

            val row3 = mutableListOf<KeyDef>()
            row3.add(KeyDef(label = "", output = "", kind = KeyKind.SHIFT, weight = 1.45f))
            listOf("z", "x", "c", "v", "b", "n", "m").forEach { ch ->
                val out = if (upper) ch.uppercase() else ch
                val hint = if (isBanglaLayout) banglaKeyHint(out) else null
                row3.add(KeyDef(label = out, output = out, hint = hint, alternates = letterAlternates(ch)))
            }
            row3.add(KeyDef(label = "", output = "", kind = KeyKind.BACKSPACE, weight = 1.45f))
            rows.add(row3)

            rows.add(
                listOf(
                    KeyDef(label = "?123", kind = KeyKind.SYMBOLS_PRIMARY, weight = 1.35f),
                    KeyDef(label = "", kind = KeyKind.GLOBE, weight = 1.1f),
                    KeyDef(label = ",", output = ",", alternates = listOf(",", ";", "'", "\""), weight = 0.95f),
                    KeyDef(
                        label = if (isBanglaLayout) "বাংলা • Avro" else "English",
                        output = " ",
                        kind = KeyKind.SPACE,
                        weight = 4.25f
                    ),
                    KeyDef(
                        label = ".",
                        output = ".",
                        hint = if (isBanglaLayout) "।" else null,
                        alternates = if (isBanglaLayout) {
                            listOf("।", ".", ",", "?", "!", ":", ";")
                        } else {
                            listOf(".", ",", "?", "!", ":", ";", "-", "/")
                        },
                        weight = 0.95f
                    ),
                    KeyDef(label = "", kind = KeyKind.ACTION, weight = 1.4f)
                )
            )
        } else if (layoutMode == KeyboardLayoutMode.SYMBOLS_PRIMARY) {
            rows.add(listOf("1", "2", "3", "4", "5", "6", "7", "8", "9", "0").map { KeyDef(it) })
            rows.add(
                listOf(
                    KeyDef("@"),
                    KeyDef("#"),
                    KeyDef("$", alternates = listOf("৳", "$", "€", "£", "₹", "¥"), hint = "৳"),
                    KeyDef("_"),
                    KeyDef("&"),
                    KeyDef("-"),
                    KeyDef("+"),
                    KeyDef("("),
                    KeyDef(")"),
                    KeyDef("/")
                )
            )
            rows.add(
                listOf(
                    KeyDef("=\\<", kind = KeyKind.SYMBOLS_SECONDARY, weight = 1.45f),
                    KeyDef("*"),
                    KeyDef("\""),
                    KeyDef("'"),
                    KeyDef(":"),
                    KeyDef(";"),
                    KeyDef("!"),
                    KeyDef("?"),
                    KeyDef("", kind = KeyKind.BACKSPACE, weight = 1.45f)
                )
            )
            rows.add(
                listOf(
                    KeyDef("ABC", kind = KeyKind.ABC_RETURN, weight = 1.35f),
                    KeyDef("", kind = KeyKind.GLOBE, weight = 1.1f),
                    KeyDef(",", alternates = listOf(",", ";"), weight = 0.95f),
                    KeyDef(
                        label = if (isBanglaLayout) "বাংলা" else "English",
                        output = " ",
                        kind = KeyKind.SPACE,
                        weight = 4.25f
                    ),
                    KeyDef(
                        label = ".",
                        hint = if (isBanglaLayout) "।" else null,
                        alternates = listOf("।", ".", "?", "!"),
                        weight = 0.95f
                    ),
                    KeyDef("", kind = KeyKind.ACTION, weight = 1.4f)
                )
            )
        } else {
            rows.add(listOf("~", "`", "|", "•", "√", "π", "÷", "×", "§", "∆").map { KeyDef(it) })
            rows.add(listOf("৳", "£", "€", "¥", "^", "°", "=", "{", "}", "\\").map { KeyDef(it) })
            rows.add(
                listOf(
                    KeyDef("?123", kind = KeyKind.SYMBOLS_PRIMARY, weight = 1.45f),
                    KeyDef("%"),
                    KeyDef("©"),
                    KeyDef("®"),
                    KeyDef("™"),
                    KeyDef("✓"),
                    KeyDef("["),
                    KeyDef("]"),
                    KeyDef("", kind = KeyKind.BACKSPACE, weight = 1.45f)
                )
            )
            rows.add(
                listOf(
                    KeyDef("ABC", kind = KeyKind.ABC_RETURN, weight = 1.35f),
                    KeyDef("", kind = KeyKind.GLOBE, weight = 1.1f),
                    KeyDef("।", alternates = listOf("।", "<", ">"), weight = 0.95f),
                    KeyDef(
                        label = if (isBanglaLayout) "বাংলা" else "English",
                        output = " ",
                        kind = KeyKind.SPACE,
                        weight = 4.25f
                    ),
                    KeyDef("?", alternates = listOf("?", "!", "'", "\""), weight = 0.95f),
                    KeyDef("", kind = KeyKind.ACTION, weight = 1.4f)
                )
            )
        }

        return rows
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        canvas.drawColor(colors.keyboardBg)

        val corner = dp(7).toFloat()
        val shadowOffset = dp(2).toFloat()

        val pressedKeys = activePointers.values.mapNotNull { it.key }.toSet()

        for (slot in keySlots) {
            val isPressed = pressedKeys.contains(slot)
            val rect = slot.rect

            val keyFill = when (slot.def.kind) {
                KeyKind.ACTION -> if (isPressed) colors.actionKeyPressedBg else colors.actionKeyBg
                KeyKind.SHIFT -> if (shiftState != ShiftState.NORMAL) colors.chipActiveBg
                else if (isPressed) colors.modifierPressedBg else colors.modifierKeyBg
                KeyKind.BACKSPACE, KeyKind.SYMBOLS_PRIMARY, KeyKind.SYMBOLS_SECONDARY,
                KeyKind.ABC_RETURN, KeyKind.GLOBE ->
                    if (isPressed) colors.modifierPressedBg else colors.modifierKeyBg
                KeyKind.CHAR, KeyKind.SPACE ->
                    if (isPressed) colors.keyPressedBg else colors.keyBg
            }

            // Bottom elevation shadow
            shadowPaint.color = colors.keyShadow
            tempRect.set(rect.left, rect.top + shadowOffset, rect.right, rect.bottom + shadowOffset * 0.65f)
            canvas.drawRoundRect(tempRect, corner, corner, shadowPaint)

            // Key body
            bgPaint.color = keyFill
            canvas.drawRoundRect(rect, corner, corner, bgPaint)

            val cx = rect.centerX()
            val cy = rect.centerY()

            when (slot.def.kind) {
                KeyKind.CHAR -> {
                    textPaint.color = colors.keyText
                    textPaint.textSize = sp(21f)
                    textPaint.typeface = Typeface.DEFAULT
                    val baseline = cy - (textPaint.descent() + textPaint.ascent()) / 2f
                    canvas.drawText(slot.def.label, cx, baseline, textPaint)

                    slot.def.hint?.let { hint ->
                        hintPaint.color = colors.hintText
                        hintPaint.textSize = sp(10.5f)
                        canvas.drawText(hint, rect.right - dp(4), rect.top + dp(12), hintPaint)
                    }
                }

                KeyKind.SYMBOLS_PRIMARY, KeyKind.SYMBOLS_SECONDARY, KeyKind.ABC_RETURN -> {
                    textPaint.color = colors.keyText
                    textPaint.textSize = sp(14f)
                    textPaint.typeface = Typeface.DEFAULT_BOLD
                    val baseline = cy - (textPaint.descent() + textPaint.ascent()) / 2f
                    canvas.drawText(slot.def.label, cx, baseline, textPaint)
                }

                KeyKind.SPACE -> {
                    spaceLabelPaint.color = colors.hintText
                    spaceLabelPaint.textSize = sp(12.5f)
                    val baseline = cy - (spaceLabelPaint.descent() + spaceLabelPaint.ascent()) / 2f
                    canvas.drawText(slot.def.label, cx, baseline, spaceLabelPaint)
                }

                KeyKind.SHIFT -> drawShiftIcon(canvas, cx, cy)
                KeyKind.BACKSPACE -> drawBackspaceIcon(canvas, cx, cy)
                KeyKind.GLOBE -> drawGlobeIcon(canvas, cx, cy)
                KeyKind.ACTION -> drawActionIcon(canvas, cx, cy)
            }
        }
    }

    private fun drawShiftIcon(canvas: Canvas, cx: Float, cy: Float) {
        val r = dp(9).toFloat()
        iconPath.reset()
        iconPath.moveTo(cx, cy - r)
        iconPath.lineTo(cx + r, cy + r * 0.1f)
        iconPath.lineTo(cx + r * 0.45f, cy + r * 0.1f)
        iconPath.lineTo(cx + r * 0.45f, cy + r * 0.78f)
        iconPath.lineTo(cx - r * 0.45f, cy + r * 0.78f)
        iconPath.lineTo(cx - r * 0.45f, cy + r * 0.1f)
        iconPath.lineTo(cx - r, cy + r * 0.1f)
        iconPath.close()

        if (shiftState == ShiftState.NORMAL) {
            iconStrokePaint.color = colors.keyText
            iconStrokePaint.strokeWidth = dp(2).toFloat()
            canvas.drawPath(iconPath, iconStrokePaint)
        } else {
            iconFillPaint.color = if (colors.isDark) Color.WHITE else colors.actionKeyBg
            canvas.drawPath(iconPath, iconFillPaint)
            if (shiftState == ShiftState.CAPS_LOCK) {
                iconStrokePaint.color = iconFillPaint.color
                iconStrokePaint.strokeWidth = dp(2).toFloat()
                canvas.drawLine(cx - r * 0.55f, cy + r * 1.15f, cx + r * 0.55f, cy + r * 1.15f, iconStrokePaint)
            }
        }
    }

    private fun drawBackspaceIcon(canvas: Canvas, cx: Float, cy: Float) {
        val w = dp(10).toFloat()
        val h = dp(7).toFloat()
        iconStrokePaint.color = colors.keyText
        iconStrokePaint.strokeWidth = dp(2).toFloat()

        iconPath.reset()
        iconPath.moveTo(cx - w * 1.05f, cy)
        iconPath.lineTo(cx - w * 0.35f, cy - h)
        iconPath.lineTo(cx + w, cy - h)
        iconPath.lineTo(cx + w, cy + h)
        iconPath.lineTo(cx - w * 0.35f, cy + h)
        iconPath.close()
        canvas.drawPath(iconPath, iconStrokePaint)

        val xR = dp(3).toFloat()
        val xCx = cx + dp(2)
        canvas.drawLine(xCx - xR, cy - xR, xCx + xR, cy + xR, iconStrokePaint)
        canvas.drawLine(xCx - xR, cy + xR, xCx + xR, cy - xR, iconStrokePaint)
    }

    private fun drawGlobeIcon(canvas: Canvas, cx: Float, cy: Float) {
        val r = dp(9).toFloat()
        iconStrokePaint.color = colors.keyText
        iconStrokePaint.strokeWidth = dpF(1.7f)
        canvas.drawCircle(cx, cy, r, iconStrokePaint)
        tempRect.set(cx - r * 0.45f, cy - r, cx + r * 0.45f, cy + r)
        canvas.drawOval(tempRect, iconStrokePaint)
        canvas.drawLine(cx - r, cy, cx + r, cy, iconStrokePaint)
    }

    private fun drawActionIcon(canvas: Canvas, cx: Float, cy: Float) {
        iconStrokePaint.color = colors.actionKeyFg
        iconStrokePaint.strokeWidth = dpF(2.2f)
        iconFillPaint.color = colors.actionKeyFg

        when (imeAction) {
            EditorInfo.IME_ACTION_SEARCH -> {
                val r = dp(6).toFloat()
                canvas.drawCircle(cx - dp(2), cy - dp(2), r, iconStrokePaint)
                canvas.drawLine(cx + dp(2), cy + dp(2), cx + dp(8), cy + dp(8), iconStrokePaint)
            }
            EditorInfo.IME_ACTION_SEND -> {
                val s = dp(9).toFloat()
                iconPath.reset()
                iconPath.moveTo(cx - s, cy - s * 0.7f)
                iconPath.lineTo(cx + s, cy)
                iconPath.lineTo(cx - s, cy + s * 0.7f)
                iconPath.lineTo(cx - s * 0.55f, cy)
                iconPath.close()
                canvas.drawPath(iconPath, iconFillPaint)
            }
            EditorInfo.IME_ACTION_DONE -> {
                val s = dp(8).toFloat()
                iconPath.reset()
                iconPath.moveTo(cx - s, cy + dp(1))
                iconPath.lineTo(cx - dp(2), cy + s * 0.75f)
                iconPath.lineTo(cx + s, cy - s * 0.65f)
                canvas.drawPath(iconPath, iconStrokePaint)
            }
            EditorInfo.IME_ACTION_NEXT, EditorInfo.IME_ACTION_GO -> {
                val s = dp(8).toFloat()
                canvas.drawLine(cx - s, cy, cx + s, cy, iconStrokePaint)
                iconPath.reset()
                iconPath.moveTo(cx + s * 0.2f, cy - s * 0.6f)
                iconPath.lineTo(cx + s, cy)
                iconPath.lineTo(cx + s * 0.2f, cy + s * 0.6f)
                canvas.drawPath(iconPath, iconStrokePaint)
            }
            else -> {
                // Return / Enter arrow
                val s = dp(8).toFloat()
                iconPath.reset()
                iconPath.moveTo(cx + s, cy - s * 0.55f)
                iconPath.lineTo(cx + s, cy + s * 0.25f)
                iconPath.lineTo(cx - s, cy + s * 0.25f)
                canvas.drawPath(iconPath, iconStrokePaint)

                iconPath.reset()
                iconPath.moveTo(cx - s * 0.35f, cy - s * 0.3f)
                iconPath.lineTo(cx - s, cy + s * 0.25f)
                iconPath.lineTo(cx - s * 0.35f, cy + s * 0.8f)
                canvas.drawPath(iconPath, iconStrokePaint)
            }
        }
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        val action = event.actionMasked
        val idx = event.actionIndex
        val pointerId = event.getPointerId(idx)

        when (action) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
                val x = event.getX(idx)
                val y = event.getY(idx)
                val hit = findKeyAt(x, y)
                val session = PointerSession(
                    key = hit,
                    startX = x,
                    startY = y,
                    lastCursorX = x,
                    lastDeleteWordX = x
                )
                activePointers[pointerId] = session
                hit?.let { onPointerDownOnKey(pointerId, it) }
                invalidate()
            }

            MotionEvent.ACTION_MOVE -> {
                for (p in 0 until event.pointerCount) {
                    val id = event.getPointerId(p)
                    val session = activePointers[id] ?: continue
                    val x = event.getX(p)
                    val y = event.getY(p)
                    handlePointerMove(id, session, x, y)
                }
            }

            MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> {
                val session = activePointers.remove(pointerId)
                cancelRepeatAndLongPress()
                if (session != null) {
                    handlePointerUp(session)
                }
                dismissPopups()
                invalidate()
            }

            MotionEvent.ACTION_CANCEL -> {
                activePointers.clear()
                cancelRepeatAndLongPress()
                dismissPopups()
                invalidate()
            }
        }
        return true
    }

    private fun onPointerDownOnKey(pointerId: Int, slot: KeySlot) {
        listener?.onKeyPressHaptic()

        when (slot.def.kind) {
            KeyKind.CHAR -> {
                showPreviewBubble(slot)
                if (slot.def.alternates.isNotEmpty()) {
                    scheduleLongPress {
                        val s = activePointers[pointerId] ?: return@scheduleLongPress
                        s.longPressTriggered = true
                        previewPopup.dismiss()
                        showAlternatesPopup(slot)
                    }
                }
            }

            KeyKind.BACKSPACE -> {
                listener?.onBackspace()
                val repeat = object : Runnable {
                    override fun run() {
                        val active = activePointers.values.any {
                            it.key?.def?.kind == KeyKind.BACKSPACE && !it.consumedAsSwipe
                        }
                        if (!active) return
                        listener?.onBackspace()
                        listener?.onKeyPressHaptic()
                        handler.postDelayed(this, 55L)
                    }
                }
                backspaceRepeatRunnable = repeat
                handler.postDelayed(repeat, 400L)
            }

            KeyKind.GLOBE -> {
                scheduleLongPress {
                    val s = activePointers[pointerId] ?: return@scheduleLongPress
                    s.longPressTriggered = true
                    s.consumedAsSwipe = true
                    listener?.onSwitchInputMethod()
                }
            }

            KeyKind.SHIFT -> {
                scheduleLongPress {
                    val s = activePointers[pointerId] ?: return@scheduleLongPress
                    s.longPressTriggered = true
                    s.consumedAsSwipe = true
                    setShiftState(ShiftState.CAPS_LOCK)
                }
            }

            else -> Unit
        }
    }

    private fun handlePointerMove(pointerId: Int, session: PointerSession, x: Float, y: Float) {
        val slot = session.key ?: return

        if (session.longPressTriggered && currentAlternates.isNotEmpty()) {
            // Update highlighted alternate based on horizontal finger position
            val popup = alternatesPopup
            if (popup != null && popup.isShowing) {
                val loc = IntArray(2)
                alternatesRow.getLocationOnScreen(loc)
                val myLoc = IntArray(2)
                getLocationOnScreen(myLoc)
                val screenX = myLoc[0] + x
                val relX = screenX - loc[0]
                val childCount = alternatesRow.childCount
                if (childCount > 0 && alternatesRow.width > 0) {
                    val chosen = ((relX / alternatesRow.width) * childCount).toInt()
                        .coerceIn(0, childCount - 1)
                    if (session.alternateIndex != chosen) {
                        session.alternateIndex = chosen
                        highlightAlternate(chosen)
                    }
                }
            }
            return
        }

        if (slot.def.kind == KeyKind.SPACE) {
            val stepPx = dp(18).toFloat()
            val delta = x - session.lastCursorX
            if (abs(delta) >= stepPx) {
                session.consumedAsSwipe = true
                val steps = (delta / stepPx).toInt()
                if (steps != 0) {
                    session.lastCursorX += steps * stepPx
                    listener?.onCursorStep(steps)
                    listener?.onKeyPressHaptic()
                }
            }
            return
        }

        if (slot.def.kind == KeyKind.BACKSPACE) {
            val wordThreshold = dp(28).toFloat()
            val dx = x - session.lastDeleteWordX
            if (dx <= -wordThreshold) {
                session.consumedAsSwipe = true
                cancelRepeatAndLongPress()
                session.lastDeleteWordX = x
                listener?.onDeleteWord()
                listener?.onKeyPressHaptic()
            }
            return
        }

        // Slide finger onto adjacent key if not swiping on Space/Backspace
        if (slot.def.kind == KeyKind.CHAR && !session.consumedAsSwipe) {
            val nextHit = findKeyAt(x, y)
            if (nextHit != null && nextHit != slot && nextHit.def.kind == KeyKind.CHAR) {
                cancelLongPressOnly()
                session.key = nextHit
                showPreviewBubble(nextHit)
                invalidate()
            }
        }
    }

    private fun handlePointerUp(session: PointerSession) {
        val slot = session.key ?: return

        if (session.longPressTriggered && currentAlternates.isNotEmpty()) {
            val idx = session.alternateIndex.takeIf { it in currentAlternates.indices } ?: 0
            listener?.onCharacter(currentAlternates[idx])
            autoResetShiftAfterChar()
            return
        }

        if (session.consumedAsSwipe) return

        when (slot.def.kind) {
            KeyKind.CHAR -> {
                listener?.onCharacter(slot.def.output)
                autoResetShiftAfterChar()
            }
            KeyKind.SPACE -> listener?.onSpace()
            KeyKind.ACTION -> listener?.onActionKey()
            KeyKind.GLOBE -> listener?.onToggleLanguage()
            KeyKind.SYMBOLS_PRIMARY -> showSymbols()
            KeyKind.SYMBOLS_SECONDARY -> {
                layoutMode = KeyboardLayoutMode.SYMBOLS_SECONDARY
                rebuildKeySlots()
                invalidate()
            }
            KeyKind.ABC_RETURN -> showLetters()
            KeyKind.SHIFT -> {
                val now = System.currentTimeMillis()
                val next = when {
                    shiftState == ShiftState.CAPS_LOCK -> ShiftState.NORMAL
                    shiftState == ShiftState.SHIFTED && (now - lastShiftTapTimeMs) <= 350L -> ShiftState.CAPS_LOCK
                    shiftState == ShiftState.SHIFTED -> ShiftState.NORMAL
                    else -> ShiftState.SHIFTED
                }
                lastShiftTapTimeMs = now
                setShiftState(next)
            }
            KeyKind.BACKSPACE -> Unit // Already handled on ACTION_DOWN
        }
    }

    private fun autoResetShiftAfterChar() {
        if (shiftState == ShiftState.SHIFTED) {
            setShiftState(ShiftState.NORMAL)
        }
    }

    private fun findKeyAt(x: Float, y: Float): KeySlot? {
        keySlots.firstOrNull { it.rect.contains(x, y) }?.let { return it }
        // Nearest key fallback inside edge margins
        return keySlots.minByOrNull { slot ->
            val dx = (x - slot.rect.centerX())
            val dy = (y - slot.rect.centerY())
            dx * dx + dy * dy
        }
    }

    private fun showPreviewBubble(slot: KeySlot) {
        if (!isAttachedToWindow || windowToken == null) return
        previewBubbleText.text = slot.def.label
        previewBubbleText.setTextColor(colors.keyText)
        previewBubbleText.background = GradientDrawable().apply {
            cornerRadius = dp(10).toFloat()
            setColor(this@KeyboardView.colors.popupBg)
            setStroke(dp(1), this@KeyboardView.colors.popupBorder)
        }

        val xOff = (slot.rect.centerX() - previewPopup.width / 2f).toInt()
            .coerceIn(0, (width - previewPopup.width).coerceAtLeast(0))
        val yOff = (slot.rect.top - previewPopup.height - dp(4)).toInt()

        runCatching {
            if (previewPopup.isShowing) {
                previewPopup.update(this, xOff, yOff, previewPopup.width, previewPopup.height)
            } else {
                previewPopup.showAsDropDown(this, xOff, yOff - height)
            }
        }
    }

    private fun showAlternatesPopup(slot: KeySlot) {
        if (!isAttachedToWindow || windowToken == null) return
        val alts = slot.def.alternates
        if (alts.isEmpty()) return

        currentAlternates = alts
        alternatesRow.removeAllViews()
        alternatesRow.background = GradientDrawable().apply {
            cornerRadius = dp(12).toFloat()
            setColor(this@KeyboardView.colors.popupBg)
            setStroke(dp(1), this@KeyboardView.colors.popupBorder)
        }

        alts.forEachIndexed { idx, ch ->
            val tv = TextView(context).apply {
                text = ch
                gravity = Gravity.CENTER
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 18f)
                setTextColor(this@KeyboardView.colors.keyText)
                setPadding(dp(10), dp(6), dp(10), dp(6))
                background = GradientDrawable().apply {
                    cornerRadius = dp(8).toFloat()
                    setColor(if (idx == 0) this@KeyboardView.colors.chipActiveBg else Color.TRANSPARENT)
                }
            }
            alternatesRow.addView(tv)
        }

        alternatesRow.measure(
            MeasureSpec.makeMeasureSpec(width, MeasureSpec.AT_MOST),
            MeasureSpec.makeMeasureSpec(dp(48), MeasureSpec.AT_MOST)
        )
        val pw = alternatesRow.measuredWidth.coerceAtLeast(dp(56))
        val ph = alternatesRow.measuredHeight.coerceAtLeast(dp(44))

        alternatesPopup?.dismiss()
        val popup = PopupWindow(alternatesRow, pw, ph, false).apply {
            isTouchable = false
            elevation = dp(8).toFloat()
        }
        alternatesPopup = popup

        val xOff = (slot.rect.centerX() - pw / 2f).toInt().coerceIn(0, (width - pw).coerceAtLeast(0))
        val yOff = (slot.rect.top - ph - dp(6)).toInt()
        runCatching {
            popup.showAsDropDown(this, xOff, yOff - height)
        }
    }

    private fun highlightAlternate(selectedIdx: Int) {
        for (i in 0 until alternatesRow.childCount) {
            val tv = alternatesRow.getChildAt(i) as? TextView ?: continue
            tv.background = GradientDrawable().apply {
                cornerRadius = dp(8).toFloat()
                setColor(if (i == selectedIdx) this@KeyboardView.colors.chipActiveBg else Color.TRANSPARENT)
            }
        }
    }

    private fun scheduleLongPress(action: () -> Unit) {
        cancelLongPressOnly()
        val r = Runnable { action() }
        longPressRunnable = r
        handler.postDelayed(r, 420L)
    }

    private fun cancelLongPressOnly() {
        longPressRunnable?.let { handler.removeCallbacks(it) }
        longPressRunnable = null
    }

    private fun cancelRepeatAndLongPress() {
        cancelLongPressOnly()
        backspaceRepeatRunnable?.let { handler.removeCallbacks(it) }
        backspaceRepeatRunnable = null
    }

    private fun dismissPopups() {
        runCatching { if (previewPopup.isShowing) previewPopup.dismiss() }
        runCatching { alternatesPopup?.dismiss() }
        alternatesPopup = null
        currentAlternates = emptyList()
    }

    private fun bengaliDigit(d: String): String = when (d) {
        "0" -> "০"
        "1" -> "১"
        "2" -> "২"
        "3" -> "৩"
        "4" -> "৪"
        "5" -> "৫"
        "6" -> "৬"
        "7" -> "৭"
        "8" -> "৮"
        "9" -> "৯"
        else -> d
    }

    private fun banglaKeyHint(key: String): String? = when (key) {
        "a", "A" -> "আ"
        "b", "B" -> "ব"
        "c", "C" -> "চ"
        "d" -> "দ"
        "D" -> "ড"
        "e", "E" -> "এ"
        "f", "F" -> "ফ"
        "g", "G" -> "গ"
        "h" -> "হ"
        "H" -> "ঃ"
        "i" -> "ই"
        "I" -> "ঈ"
        "j", "J" -> "জ"
        "k", "K" -> "ক"
        "l", "L" -> "ল"
        "m", "M" -> "ম"
        "n" -> "ন"
        "N" -> "ণ"
        "o" -> "অ"
        "O" -> "ও"
        "p", "P" -> "প"
        "q", "Q" -> "ক"
        "r" -> "র"
        "R" -> "ড়"
        "s" -> "স"
        "S" -> "ষ"
        "t" -> "ত"
        "T" -> "ট"
        "u" -> "উ"
        "U" -> "ঊ"
        "v", "V" -> "ভ"
        "w", "W" -> "ও"
        "x", "X" -> "ক্স"
        "y", "Y" -> "য়"
        "z", "Z" -> "য"
        else -> null
    }

    private fun letterAlternates(lower: String): List<String> = when (lower) {
        "a" -> listOf("@", "á", "à", "â")
        "e" -> listOf("é", "è", "ê", "€")
        "i" -> listOf("í", "î", "ï")
        "o" -> listOf("ó", "ô", "ö")
        "u" -> listOf("ú", "û", "ü")
        "s" -> listOf("ß", "$")
        "c" -> listOf("ç")
        "n" -> listOf("ñ")
        else -> emptyList()
    }

    private fun dp(value: Int): Int =
        (value * resources.displayMetrics.density).toInt()

    private fun dpF(value: Float): Float =
        value * resources.displayMetrics.density

    private fun sp(value: Float): Float =
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, value, resources.displayMetrics)
}
