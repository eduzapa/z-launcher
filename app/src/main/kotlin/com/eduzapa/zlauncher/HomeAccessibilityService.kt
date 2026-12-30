package com.eduzapa.zlauncher

import android.accessibilityservice.AccessibilityService
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import android.view.KeyEvent
import android.view.accessibility.AccessibilityEvent

class HomeAccessibilityService : AccessibilityService() {
    private var lastLaunchMs = 0L

    override fun onServiceConnected() {
        super.onServiceConnected()
        Log.i(TAG, "HomeAccessibilityService connected")
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        if (event == null || event.eventType != AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED) return
        val pkg = event.packageName?.toString().orEmpty()
        val cls = event.className?.toString().orEmpty()
        if (pkg.isEmpty() || pkg == packageName) return

        val isStockHome = pkg in STOCK_HOME_PACKAGES && EXCLUDED_CLASS_PARTS.none { cls.contains(it, ignoreCase = true) }
        val isRecoveryHome = pkg == SETUP_WRAITH_PACKAGE && cls.contains("RecoveryActivity")
        if (isStockHome || isRecoveryHome) {
            Log.i(TAG, "Intercepted stock Home ($pkg/$cls) -> Z-Launcher")
            launchZLauncher()
        }
    }

    override fun onKeyEvent(event: KeyEvent): Boolean {
        if (event.keyCode == KeyEvent.KEYCODE_HOME) {
            if (event.action == KeyEvent.ACTION_UP) {
                launchZLauncher()
            }
            return true
        }
        return false
    }

    override fun onInterrupt() = Unit

    private fun launchZLauncher() {
        val now = SystemClock.elapsedRealtime()
        if (now - lastLaunchMs < DEBOUNCE_MS) return
        lastLaunchMs = now
        val intent = Intent(this, MainActivity::class.java).apply {
            action = Intent.ACTION_MAIN
            addCategory(Intent.CATEGORY_HOME)
            addFlags(
                Intent.FLAG_ACTIVITY_NEW_TASK or
                    Intent.FLAG_ACTIVITY_REORDER_TO_FRONT or
                    Intent.FLAG_ACTIVITY_SINGLE_TOP or
                    Intent.FLAG_ACTIVITY_NO_ANIMATION,
            )
        }
        runCatching {
            startActivity(intent)
        }.onFailure {
            Log.w(TAG, "Failed to redirect Home to Z-Launcher", it)
        }
    }

    companion object {
        private const val TAG = "ZLauncher"
        private const val DEBOUNCE_MS = 350L

        internal const val SETUP_WRAITH_PACKAGE = "com.google.android.tungsten.setupwraith"
        internal val STOCK_HOME_PACKAGES = setOf(
            "com.google.android.apps.tv.launcherx",
            "com.google.android.tvlauncher",
            "com.google.android.leanbacklauncher",
            "com.mitv.tvhome",
            "com.xiaomi.tv.launcher",
        )
        private val EXCLUDED_CLASS_PARTS = listOf(
            "Settings",
            "Account",
            "Search",
            "Assistant",
            "ThemePicker",
            "Voice",
            "Profile",
            "Parental",
            "Dialog",
            "Permission",
        )

        fun isEnabled(context: Context): Boolean {
            val enabled = runCatching {
                Settings.Secure.getInt(context.contentResolver, Settings.Secure.ACCESSIBILITY_ENABLED, 0)
            }.getOrDefault(0)
            if (enabled != 1) return false
            val flatServices = Settings.Secure.getString(
                context.contentResolver,
                Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES,
            ).orEmpty()
            if (flatServices.isEmpty()) return false
            val cn = ComponentName(context, HomeAccessibilityService::class.java)
            val full = cn.flattenToString()
            val short = cn.flattenToShortString()
            return flatServices.split(':').any { it.equals(full, ignoreCase = true) || it.equals(short, ignoreCase = true) }
        }
    }
}
