package com.eduzapa.zlauncher

data class ActivityCandidate(
    val packageName: String,
    val className: String,
    val exported: Boolean,
    val enabled: Boolean,
    val permission: String? = null,
)

object DefaultLauncherPolicy {
    const val MODE_NONE = 0
    const val MODE_SYSTEM = 1
    const val MODE_ACCESSIBILITY = 2
    const val ROLE_SILENT_DISMISS_MS = 400L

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

    fun computeMode(isSystemDefault: Boolean, isAccessibilityEnabled: Boolean): Int = when {
        isSystemDefault -> MODE_SYSTEM
        isAccessibilityEnabled -> MODE_ACCESSIBILITY
        else -> MODE_NONE
    }

    fun isFrameworkStub(packageName: String?, className: String?): Boolean {
        if (packageName.isNullOrBlank() || className.isNullOrBlank()) return true
        return packageName.contains("frameworkpackagestubs", ignoreCase = true) ||
            packageName.endsWith(".stubs", ignoreCase = true) ||
            className.contains("Stubs$", ignoreCase = true) ||
            className.endsWith("SettingsStub", ignoreCase = true)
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

    fun shouldFallbackToAccessibilityAfterRoleResult(
        resultOk: Boolean,
        isSystemDefault: Boolean,
        elapsedMs: Long,
    ): Boolean {
        if (isSystemDefault) return false
        if (resultOk) return true
        return elapsedMs in 0L until ROLE_SILENT_DISMISS_MS
    }
}
