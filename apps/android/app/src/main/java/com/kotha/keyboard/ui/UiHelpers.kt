package com.kotha.keyboard.ui

import android.content.Context
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.util.TypedValue
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import com.google.android.material.card.MaterialCardView
import com.google.android.material.color.MaterialColors

internal object UiHelpers {
    fun dp(context: Context, value: Int): Int =
        (value * context.resources.displayMetrics.density).toInt()

    fun attrColor(context: Context, attr: Int, fallback: Int = Color.GRAY): Int =
        MaterialColors.getColor(context, attr, fallback)

    fun createCard(context: Context, bottomMarginDp: Int = 12): MaterialCardView =
        MaterialCardView(context).apply {
            radius = dp(context, 16).toFloat()
            cardElevation = 0f
            strokeWidth = dp(context, 1)
            strokeColor = attrColor(
                context,
                com.google.android.material.R.attr.colorOutlineVariant,
                Color.parseColor("#D5DCE6")
            )
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply {
                bottomMargin = dp(context, bottomMarginDp)
            }
        }

    fun pillBg(context: Context, color: Int, radiusDp: Int = 12): GradientDrawable =
        GradientDrawable().apply {
            cornerRadius = dp(context, radiusDp).toFloat()
            setColor(color)
        }

    fun spacer(context: Context, heightDp: Int): View =
        View(context).apply {
            layoutParams = LinearLayout.LayoutParams(1, dp(context, heightDp))
        }

    fun spToPx(context: Context, sp: Float): Float =
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, sp, context.resources.displayMetrics)
}
