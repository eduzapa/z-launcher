package com.eduzapa.zlauncher

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.AccessibilityServiceInfo
import android.app.AppOpsManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Process
import android.os.SystemClock
import android.os.UserManager
import android.provider.Settings
import android.util.Log
import android.view.KeyEvent
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityManager
import java.lang.ref.WeakReference
import java.util.concurrent.atomic.AtomicBoolean

class HomeAccessibilityService : AccessibilityService() {
    private var lastLaunchMs = 0L

    override fun onServiceConnected() {
        super.onServiceConnected()
        connected.set(true)
        activeInstance = WeakReference(this)
        Log.i(TAG, "HomeAccessibilityService connected")

        val boot = currentBootCount(this)
        if (isUserUnlocked(this) && pendingBootCount >= 0 && pendingBootCount == boot && shownBootCount != boot) {
            pendingBootCount = -1
            Log.i(TAG, "Service connected after BOOT_COMPLETED (boot=$boot) -> launching Z-Launcher")
            launchZLauncher(bypassDebounce = true)
        }
    }

    override fun onUnbind(intent: Intent?): Boolean {
        connected.set(false)
        if (activeInstance?.get() === this) activeInstance = null
        Log.i(TAG, "HomeAccessibilityService unbound")
        return super.onUnbind(intent)
    }

    override fun onDestroy() {
        connected.set(false)
        if (activeInstance?.get() === this) activeInstance = null
        super.onDestroy()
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

    private fun launchZLauncher(bypassDebounce: Boolean = false) {
        if (!isUserUnlocked(this)) {
            Log.i(TAG, "Skipping Z-Launcher launch while user is locked (Direct Boot)")
            return
        }
        val now = SystemClock.elapsedRealtime()
        if (!bypassDebounce && now - lastLaunchMs < DEBOUNCE_MS) return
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
        private const val OPSTR_ACCESS_RESTRICTED_SETTINGS = "android:access_restricted_settings"

        private val connected = AtomicBoolean(false)
        @Volatile private var activeInstance: WeakReference<HomeAccessibilityService>? = null
        @Volatile private var shownBootCount: Int = -1
        @Volatile private var pendingBootCount: Int = -1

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

        fun isUserUnlocked(context: Context): Boolean = runCatching {
            context.getSystemService(UserManager::class.java)?.isUserUnlocked != false
        }.getOrDefault(true)

        fun currentBootCount(context: Context): Int = runCatching {
            Settings.Global.getInt(context.contentResolver, Settings.Global.BOOT_COUNT, -1)
        }.getOrDefault(-1)

        fun isEnabledInSettings(context: Context): Boolean {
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

        fun isRunning(context: Context): Boolean {
            if (connected.get()) return true
            return runCatching {
                val am = context.getSystemService(AccessibilityManager::class.java) ?: return@runCatching false
                val targetPkg = context.packageName
                val targetCls = HomeAccessibilityService::class.java.name
                am.getEnabledAccessibilityServiceList(AccessibilityServiceInfo.FEEDBACK_ALL_MASK).any { info ->
                    val si = info.resolveInfo?.serviceInfo ?: return@any false
                    si.packageName == targetPkg && si.name == targetCls
                }
            }.getOrDefault(false)
        }

        fun isEnabled(context: Context): Boolean = isRunning(context)

        fun isBlockedBySystem(context: Context): Boolean =
            isEnabledInSettings(context) && !isRunning(context)

        fun isRestrictedBySystem(context: Context): Boolean {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return false
            return DefaultLauncherPolicy.isRestrictedSettingsBlocked(
                sdkInt = Build.VERSION.SDK_INT,
                appOpsRawMode = readRestrictedSettingsAppOpMode(context),
                packageSource = readPackageSource(context),
            )
        }

        private fun readRestrictedSettingsAppOpMode(context: Context): Int? {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return null
            return runCatching {
                val appOps = context.getSystemService(AppOpsManager::class.java) ?: return@runCatching null
                appOps.unsafeCheckOpRawNoThrow(
                    OPSTR_ACCESS_RESTRICTED_SETTINGS,
                    Process.myUid(),
                    context.packageName,
                )
            }.getOrNull()
        }

        private fun readPackageSource(context: Context): Int? {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return null
            return runCatching {
                context.packageManager.getInstallSourceInfo(context.packageName).packageSource
            }.getOrNull()
        }

        fun markMainActivityShown(context: Context) {
            shownBootCount = currentBootCount(context)
            pendingBootCount = -1
        }

        fun onBootCompleted(context: Context) {
            if (!isEnabledInSettings(context)) {
                Log.i(TAG, "BOOT_COMPLETED: accessibility service not enabled, skipping launch")
                return
            }
            val boot = currentBootCount(context)
            if (boot >= 0 && shownBootCount == boot) {
                Log.i(TAG, "BOOT_COMPLETED: Z-Launcher already shown during boot=$boot")
                return
            }
            val service = activeInstance?.get()
            if (service != null && connected.get()) {
                Log.i(TAG, "BOOT_COMPLETED: service connected (boot=$boot) -> launching Z-Launcher")
                service.launchZLauncher(bypassDebounce = true)
            } else {
                pendingBootCount = boot
                Log.i(TAG, "BOOT_COMPLETED: accessibility service not yet bound (boot=$boot), waiting for connect")
            }
        }
    }
}
