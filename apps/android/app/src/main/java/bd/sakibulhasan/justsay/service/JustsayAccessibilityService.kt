package bd.sakibulhasan.justsay.service

import android.accessibilityservice.AccessibilityService
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.Bundle
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo

/**
 * Tiny AccessibilityService whose sole job is pasting Justsay's dictated text
 * into whichever editable text box the user is currently typing in.
 */
class JustsayAccessibilityService : AccessibilityService() {

    override fun onServiceConnected() {
        super.onServiceConnected()
        instance = this
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        // We query active input focus on demand to avoid keeping stale node references.
    }

    override fun onInterrupt() = Unit

    override fun onDestroy() {
        if (instance === this) instance = null
        super.onDestroy()
    }

    fun insertTextIntoActiveField(text: String): Boolean {
        val clean = text.trim()
        if (clean.isEmpty()) return false

        val root = rootInActiveWindow ?: return false
        val target = findFocusedEditable(root) ?: return false

        // Preferred: paste via clipboard + ACTION_PASTE so apps like WhatsApp/Messenger
        // preserve cursor position and trigger their normal text-change listeners.
        val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
        clipboard?.setPrimaryClip(ClipData.newPlainText("Justsay", clean))

        val pasted = target.performAction(AccessibilityNodeInfo.ACTION_PASTE)
        if (pasted) return true

        // Fallback: append via ACTION_SET_TEXT when ACTION_PASTE is unsupported.
        val existing = target.text?.toString().orEmpty()
        val combined = if (existing.isEmpty()) {
            clean
        } else if (existing.endsWith(" ") || existing.endsWith("\n")) {
            "$existing$clean"
        } else {
            "$existing $clean"
        }
        val args = Bundle().apply {
            putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, combined)
        }
        return target.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, args)
    }

    private fun findFocusedEditable(root: AccessibilityNodeInfo): AccessibilityNodeInfo? {
        root.findFocus(AccessibilityNodeInfo.FOCUS_INPUT)?.let { focused ->
            if (focused.isEditable) return focused
        }
        return searchEditable(root)
    }

    private fun searchEditable(node: AccessibilityNodeInfo): AccessibilityNodeInfo? {
        if (node.isEditable && node.isFocused) return node
        for (i in 0 until node.childCount) {
            val child = node.getChild(i) ?: continue
            val found = searchEditable(child)
            if (found != null) return found
        }
        return null
    }

    companion object {
        @Volatile
        private var instance: JustsayAccessibilityService? = null

        fun isConnected(): Boolean = instance != null

        fun tryInsertText(context: Context, text: String): Boolean {
            val clean = text.trim()
            if (clean.isEmpty()) return false

            val svc = instance
            if (svc != null && svc.insertTextIntoActiveField(clean)) {
                return true
            }

            // Always fall back to clipboard so dictated speech is never lost.
            val clipboard = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
            clipboard?.setPrimaryClip(ClipData.newPlainText("Justsay", clean))
            return false
        }
    }
}
