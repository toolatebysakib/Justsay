package com.kotha.keyboard.ime

import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.BaseAdapter
import android.widget.GridView
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.TextView

class EmojiPickerView(context: Context) : LinearLayout(context) {

    interface Listener {
        fun onEmojiSelected(emoji: String)
        fun onBackspaceClicked()
        fun onBackToKeyboardClicked()
    }

    var listener: Listener? = null

    private data class Category(val title: String, val emojis: List<String>)

    private val categories = listOf(
        Category(
            "Recent",
            listOf("😊", "😂", "❤️", "🙏", "👍", "🔥", "🎉", "😭", "😍", "🥰", "🤔", "👏", "✨", "🇧🇩", "🙌", "😎", "💯", "👌")
        ),
        Category(
            "Smileys",
            listOf("😀", "😃", "😄", "😁", "😆", "😅", "🤣", "😂", "🙂", "😉", "😊", "😇", "🥰", "😍", "🤩", "😘", "😋", "😜", "🤪", "🤨", "🧐", "🤓", "😎", "🥳", "😏", "😒", "😞", "😔", "😟", "😕", "🙁", "😣", "😖", "😫", "😩", "🥺", "😢", "😭", "😤", "😠", "😡", "🤯", "😳", "🥵", "🥶", "😱", "😨", "😰", "🤗", "🤔", "🤭", "🤫", "🤥", "😶", "😐", "😑", "😬", "🙄", "😴")
        ),
        Category(
            "Gestures",
            listOf("👋", "🤚", "🖐️", "✋", "🖖", "👌", "🤌", "🤏", "✌️", "🤞", "🤟", "🤘", "🤙", "👈", "👉", "👆", "👇", "☝️", "👍", "👎", "✊", "👊", "🤛", "🤜", "👏", "🙌", "👐", "🤲", "🤝", "🙏", "💪")
        ),
        Category(
            "Hearts",
            listOf("❤️", "🧡", "💛", "💚", "💙", "💜", "🤎", "🖤", "🤍", "💔", "❣️", "💕", "💞", "💓", "💗", "💖", "💘", "💝", "✨", "⭐", "🌟", "💫", "🔥", "💥", "💯", "✅", "⚡", "🎉", "🎊", "🎈")
        ),
        Category(
            "Food & Culture",
            listOf("🇧🇩", "☕", "🍵", "🍛", "🍚", "🥘", "🍲", "🍜", "🍕", "🍔", "🍟", "🧁", "🍰", "🍫", "🥭", "🍌", "🍉", "🌶️", "🌺", "🌸", "🌹", "🌻", "🌙", "☀️", "🌧️", "🌈", "🕌", "📱", "💻", "🎙️", "🎧", "🚀")
        )
    )

    private var selectedCategoryIndex = 0
    private var colors = ImeColors.LIGHT

    private val tabsRow: LinearLayout
    private val gridView: GridView
    private val abcBtn: TextView
    private val backspaceBtn: TextView
    private val recentMutable = categories[0].emojis.toMutableList()
    private val adapter = EmojiAdapter()

    init {
        orientation = VERTICAL
        layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, dp(248))

        val tabScroll = HorizontalScrollView(context).apply {
            isHorizontalScrollBarEnabled = false
            layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, dp(40))
        }
        tabsRow = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(8), dp(4), dp(8), dp(4))
        }
        tabScroll.addView(tabsRow)

        gridView = GridView(context).apply {
            numColumns = 8
            verticalSpacing = dp(4)
            horizontalSpacing = dp(4)
            setPadding(dp(8), dp(4), dp(8), dp(4))
            layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f)
            adapter = this@EmojiPickerView.adapter
            setOnItemClickListener { _, _, position, _ ->
                val emoji = currentList()[position]
                recordRecent(emoji)
                listener?.onEmojiSelected(emoji)
            }
        }

        val bottomBar = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(8), dp(4), dp(8), dp(6))
            layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, dp(46))
        }

        abcBtn = TextView(context).apply {
            text = "ABC"
            gravity = Gravity.CENTER
            typeface = Typeface.DEFAULT_BOLD
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
            layoutParams = LayoutParams(dp(72), dp(36))
            setOnClickListener { listener?.onBackToKeyboardClicked() }
        }

        val spacer = View(context).apply {
            layoutParams = LayoutParams(0, 1, 1f)
        }

        backspaceBtn = TextView(context).apply {
            text = "⌫"
            gravity = Gravity.CENTER
            typeface = Typeface.DEFAULT_BOLD
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 18f)
            layoutParams = LayoutParams(dp(64), dp(36))
            setOnClickListener { listener?.onBackspaceClicked() }
        }

        bottomBar.addView(abcBtn)
        bottomBar.addView(spacer)
        bottomBar.addView(backspaceBtn)

        addView(tabScroll)
        addView(gridView)
        addView(bottomBar)

        renderTabs()
        applyTheme(ImeColors.LIGHT)
    }

    fun applyTheme(theme: ImeColors) {
        colors = theme
        setBackgroundColor(theme.keyboardBg)
        abcBtn.setTextColor(theme.keyText)
        abcBtn.background = pillBg(theme.modifierKeyBg)
        backspaceBtn.setTextColor(theme.keyText)
        backspaceBtn.background = pillBg(theme.modifierKeyBg)
        renderTabs()
    }

    private fun currentList(): List<String> =
        if (selectedCategoryIndex == 0) recentMutable else categories[selectedCategoryIndex].emojis

    private fun recordRecent(emoji: String) {
        recentMutable.remove(emoji)
        recentMutable.add(0, emoji)
        if (recentMutable.size > 24) {
            recentMutable.removeAt(recentMutable.lastIndex)
        }
    }

    private fun renderTabs() {
        tabsRow.removeAllViews()
        categories.forEachIndexed { index, cat ->
            val tab = TextView(context).apply {
                text = cat.title
                gravity = Gravity.CENTER
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
                typeface = if (index == selectedCategoryIndex) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
                setTextColor(colors.keyText)
                setPadding(dp(12), dp(4), dp(12), dp(4))
                background = pillBg(if (index == selectedCategoryIndex) colors.chipActiveBg else Color.TRANSPARENT)
                layoutParams = LayoutParams(LayoutParams.WRAP_CONTENT, dp(30)).apply {
                    marginEnd = dp(6)
                }
                setOnClickListener {
                    selectedCategoryIndex = index
                    renderTabs()
                    adapter.notifyDataSetChanged()
                }
            }
            tabsRow.addView(tab)
        }
    }

    private fun pillBg(color: Int) = GradientDrawable().apply {
        cornerRadius = dp(16).toFloat()
        setColor(color)
    }

    private fun dp(value: Int): Int =
        (value * resources.displayMetrics.density).toInt()

    private inner class EmojiAdapter : BaseAdapter() {
        override fun getCount(): Int = currentList().size
        override fun getItem(position: Int): String = currentList()[position]
        override fun getItemId(position: Int): Long = position.toLong()
        override fun getView(position: Int, convertView: View?, parent: ViewGroup?): View {
            val tv = (convertView as? TextView) ?: TextView(context).apply {
                gravity = Gravity.CENTER
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 22f)
                layoutParams = ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(40))
            }
            tv.text = getItem(position)
            return tv
        }
    }
}
