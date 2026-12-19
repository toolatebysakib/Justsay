package com.kotha.keyboard.ime

import android.content.Context
import android.content.res.Configuration
import android.graphics.Color
import com.kotha.keyboard.core.AppTheme

data class ImeColors(
    val isDark: Boolean,
    val keyboardBg: Int,
    val toolbarBg: Int,
    val keyBg: Int,
    val keyPressedBg: Int,
    val keyShadow: Int,
    val modifierKeyBg: Int,
    val modifierPressedBg: Int,
    val actionKeyBg: Int,
    val actionKeyPressedBg: Int,
    val actionKeyFg: Int,
    val keyText: Int,
    val hintText: Int,
    val popupBg: Int,
    val popupBorder: Int,
    val chipBg: Int,
    val chipActiveBg: Int,
    val chipText: Int,
    val divider: Int,
    val vermilion: Int,
    val vermilionSoft: Int,
    val green: Int,
    val amber: Int
) {
    companion object {
        val LIGHT = ImeColors(
            isDark = false,
            keyboardBg = Color.parseColor("#ECEFF4"),
            toolbarBg = Color.parseColor("#E3E8F0"),
            keyBg = Color.parseColor("#FFFFFF"),
            keyPressedBg = Color.parseColor("#DCE3EE"),
            keyShadow = Color.parseColor("#BFC7D4"),
            modifierKeyBg = Color.parseColor("#D3DBE7"),
            modifierPressedBg = Color.parseColor("#BFC9DA"),
            actionKeyBg = Color.parseColor("#1A73E8"),
            actionKeyPressedBg = Color.parseColor("#1557B0"),
            actionKeyFg = Color.parseColor("#FFFFFF"),
            keyText = Color.parseColor("#1F2329"),
            hintText = Color.parseColor("#5F6368"),
            popupBg = Color.parseColor("#FFFFFF"),
            popupBorder = Color.parseColor("#CFD6E0"),
            chipBg = Color.parseColor("#FFFFFF"),
            chipActiveBg = Color.parseColor("#D2E3FC"),
            chipText = Color.parseColor("#1F2329"),
            divider = Color.parseColor("#CBD3DF"),
            vermilion = Color.parseColor("#D94E34"),
            vermilionSoft = Color.parseColor("#FADBD4"),
            green = Color.parseColor("#1E8E3E"),
            amber = Color.parseColor("#E37400")
        )

        val DARK = ImeColors(
            isDark = true,
            keyboardBg = Color.parseColor("#1B1C1E"),
            toolbarBg = Color.parseColor("#212327"),
            keyBg = Color.parseColor("#2E3137"),
            keyPressedBg = Color.parseColor("#444852"),
            keyShadow = Color.parseColor("#101113"),
            modifierKeyBg = Color.parseColor("#24262B"),
            modifierPressedBg = Color.parseColor("#383B43"),
            actionKeyBg = Color.parseColor("#A8C7FA"),
            actionKeyPressedBg = Color.parseColor("#8AB4F8"),
            actionKeyFg = Color.parseColor("#062E6F"),
            keyText = Color.parseColor("#E8EAED"),
            hintText = Color.parseColor("#9AA0A6"),
            popupBg = Color.parseColor("#3C4048"),
            popupBorder = Color.parseColor("#525761"),
            chipBg = Color.parseColor("#2E3137"),
            chipActiveBg = Color.parseColor("#3B4E6B"),
            chipText = Color.parseColor("#E8EAED"),
            divider = Color.parseColor("#353942"),
            vermilion = Color.parseColor("#E26249"),
            vermilionSoft = Color.parseColor("#4A2119"),
            green = Color.parseColor("#81C995"),
            amber = Color.parseColor("#FDD663")
        )

        fun resolve(context: Context, appTheme: AppTheme): ImeColors {
            val useDark = when (appTheme) {
                AppTheme.DARK -> true
                AppTheme.LIGHT -> false
                AppTheme.SYSTEM -> {
                    val mask = context.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK
                    mask == Configuration.UI_MODE_NIGHT_YES
                }
            }
            return if (useDark) DARK else LIGHT
        }
    }
}
