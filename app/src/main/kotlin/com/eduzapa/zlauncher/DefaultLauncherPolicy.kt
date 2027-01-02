package com.eduzapa.zlauncher

data class ActivityCandidate(
    val packageName: String,
    val className: String,
    val exported: Boolean,
    val enabled: Boolean,
    val permission: String? = null,
)

object DefaultLauncherPolicy {
    const val ROLE_SILENT_DISMISS_MS = 400L

    const val APP_OPS_MODE_ALLOWED = 0
    const val APP_OPS_MODE_IGNORED = 1
    const val APP_OPS_MODE_ERRORED = 2
    const val APP_OPS_MODE_DEFAULT = 3

    const val PACKAGE_SOURCE_UNSPECIFIED = 0
    const val PACKAGE_SOURCE_OTHER = 1
    const val PACKAGE_SOURCE_STORE = 2
    const val PACKAGE_SOURCE_LOCAL_FILE = 3
    const val PACKAGE_SOURCE_DOWNLOADED_FILE = 4

    private val EXCLUDED_ACCESSIBILITY_TOKENS = listOf(
        "caption",
        "shortcut",
        "service",
        "audio",
        "talkback",
        "contrast",
        "magnification",
        "color",
        "subtitle",
        "toggle",
        "dialog",
        "warning",
        "confirm",
        "timeout",
        "tts",
        "texttospeech",
        "volume",
        "key",
    )

    private val PREFERRED_PACKAGE_SEGMENTS = listOf(
        ".system.",
        ".oemlink.",
        ".accessibility.",
    )

    fun isFrameworkStub(packageName: String?, className: String?): Boolean {
        if (packageName.isNullOrBlank() || className.isNullOrBlank()) return true
        return packageName.contains("frameworkpackagestubs", ignoreCase = true) ||
            packageName.endsWith(".stubs", ignoreCase = true) ||
            className.contains("Stubs$", ignoreCase = true) ||
            className.endsWith("SettingsStub", ignoreCase = true) ||
            className.contains("EmptyStub", ignoreCase = true)
    }

    fun isLaunchableRealActivity(candidate: ActivityCandidate): Boolean =
        candidate.enabled &&
            candidate.exported &&
            candidate.permission.isNullOrBlank() &&
            !isFrameworkStub(candidate.packageName, candidate.className)

    fun pickAccessibilityActivity(candidates: List<ActivityCandidate>): ActivityCandidate? =
        candidates
            .filter(::isLaunchableRealActivity)
            .mapNotNull { candidate ->
                val simple = candidate.className.substringAfterLast('.').substringAfterLast('$')
                if (!simple.contains("accessibility", ignoreCase = true)) return@mapNotNull null
                if (EXCLUDED_ACCESSIBILITY_TOKENS.any { simple.contains(it, ignoreCase = true) }) {
                    return@mapNotNull null
                }
                val score = when {
                    simple.equals("AccessibilityActivity", ignoreCase = true) -> 0
                    simple.equals("AccessibilitySettingsActivity", ignoreCase = true) -> 1
                    simple.equals("AccessibilitySettings", ignoreCase = true) -> 2
                    simple.endsWith("AccessibilityActivity", ignoreCase = true) ||
                        simple.endsWith("AccessibilitySettingsActivity", ignoreCase = true) -> 3
                    else -> 4
                }
                val preferredPkgRank = if (
                    PREFERRED_PACKAGE_SEGMENTS.any { candidate.className.contains(it, ignoreCase = true) }
                ) {
                    0
                } else {
                    1
                }
                Triple(candidate, score, preferredPkgRank)
            }
            .minWithOrNull(
                compareBy<Triple<ActivityCandidate, Int, Int>>(
                    { it.second },
                    { it.third },
                    { it.first.className.length },
                    { it.first.className },
                ),
            )
            ?.first

    fun isSideloadedPackageSource(packageSource: Int?): Boolean =
        packageSource == PACKAGE_SOURCE_LOCAL_FILE ||
            packageSource == PACKAGE_SOURCE_DOWNLOADED_FILE

    fun isRestrictedSettingsBlocked(
        sdkInt: Int,
        appOpsRawMode: Int?,
        packageSource: Int?,
    ): Boolean {
        if (sdkInt < 33) return false
        if (appOpsRawMode != null) {
            if (appOpsRawMode == APP_OPS_MODE_ERRORED || appOpsRawMode == APP_OPS_MODE_IGNORED) {
                return true
            }
            if (appOpsRawMode == APP_OPS_MODE_ALLOWED) {
                return false
            }
            // On Android 13-14 (API 33-34), OP_ACCESS_RESTRICTED_SETTINGS defaults to allow
            // unless PackageInstaller explicitly wrote MODE_ERRORED (deny).
            // On Android 15+ (API 35+, Enhanced Confirmation Mode), MODE_DEFAULT defers to
            // package source until explicitly cleared to MODE_ALLOWED.
            return sdkInt >= 35 && isSideloadedPackageSource(packageSource)
        }
        return isSideloadedPackageSource(packageSource)
    }

    fun resolveAccessibilityStatus(
        isRunning: Boolean,
        isEnabledInSettings: Boolean,
        isRestrictedBySystem: Boolean,
    ): Int = when {
        isRunning -> NativeBridge.ACCESSIBILITY_ACTIVE
        isEnabledInSettings -> NativeBridge.ACCESSIBILITY_BLOCKED
        isRestrictedBySystem -> NativeBridge.ACCESSIBILITY_RESTRICTED
        else -> NativeBridge.ACCESSIBILITY_OFF
    }

    fun shouldFallbackAfterRoleResult(
        resultOk: Boolean,
        isSystemDefault: Boolean,
        elapsedMs: Long,
    ): Boolean {
        if (isSystemDefault) return false
        if (resultOk) return true
        return elapsedMs in 0L until ROLE_SILENT_DISMISS_MS
    }
}
