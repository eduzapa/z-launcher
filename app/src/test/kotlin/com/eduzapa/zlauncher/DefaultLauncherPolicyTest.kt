package com.eduzapa.zlauncher

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DefaultLauncherPolicyTest {
    @Test
    fun isFrameworkStubDetectsStubPackagesAndClassesOnly() {
        assertTrue(
            DefaultLauncherPolicy.isFrameworkStub(
                "com.google.android.tv.frameworkpackagestubs",
                "com.google.android.tv.frameworkpackagestubs.Stubs\$SettingsStub",
            ),
        )
        assertTrue(
            DefaultLauncherPolicy.isFrameworkStub(
                "com.android.tv.frameworkpackagestubs",
                "com.android.tv.frameworkpackagestubs.SettingsActivity",
            ),
        )
        assertTrue(
            DefaultLauncherPolicy.isFrameworkStub(
                "com.example.settings",
                "com.example.settings.Stubs\$SettingsStub",
            ),
        )
        assertTrue(
            DefaultLauncherPolicy.isFrameworkStub(
                "com.example.settings",
                "com.example.settings.SettingsStub",
            ),
        )
        assertTrue(
            DefaultLauncherPolicy.isFrameworkStub(
                "com.example.stubs",
                "com.example.stubs.DummyActivity",
            ),
        )
        assertTrue(
            DefaultLauncherPolicy.isFrameworkStub(
                "com.android.tv.settings",
                "com.android.tv.settings.EmptyStubActivity",
            ),
        )
        assertTrue(DefaultLauncherPolicy.isFrameworkStub(null, "SomeActivity"))
        assertTrue(DefaultLauncherPolicy.isFrameworkStub("com.android.tv.settings", ""))

        assertFalse(
            DefaultLauncherPolicy.isFrameworkStub(
                "com.android.tv.settings",
                "com.android.tv.settings.system.AccessibilityActivity",
            ),
        )
        assertFalse(
            DefaultLauncherPolicy.isFrameworkStub(
                "com.android.permissioncontroller",
                "com.android.permissioncontroller.role.ui.RequestRoleActivity",
            ),
        )
    }

    @Test
    fun pickAccessibilityActivityPrefersMainScreenAndFiltersInvalidOrSubScreens() {
        val invalidAndSubScreens = listOf(
            ActivityCandidate("com.android.tv.settings", "com.android.tv.settings.system.AccessibilityActivity", exported = false, enabled = true),
            ActivityCandidate("com.android.tv.settings", "com.android.tv.settings.system.AccessibilityActivity", exported = true, enabled = false),
            ActivityCandidate("com.android.tv.settings", "com.android.tv.settings.system.AccessibilityActivity", exported = true, enabled = true, permission = "android.permission.WRITE_SECURE_SETTINGS"),
            ActivityCandidate("com.google.android.tv.frameworkpackagestubs", "com.google.android.tv.frameworkpackagestubs.Stubs\$AccessibilityActivity", exported = true, enabled = true),
            ActivityCandidate("com.android.tv.settings", "com.android.tv.settings.accessibility.CaptioningActivity", exported = true, enabled = true),
            ActivityCandidate("com.android.tv.settings", "com.android.tv.settings.accessibility.AccessibilityShortcutActivity", exported = true, enabled = true),
            ActivityCandidate("com.android.tv.settings", "com.android.tv.settings.accessibility.AccessibilityServiceActivity", exported = true, enabled = true),
            ActivityCandidate("com.android.tv.settings", "com.android.tv.settings.accessibility.TalkBackActivity", exported = true, enabled = true),
            ActivityCandidate("com.android.tv.settings", "com.android.tv.settings.accessibility.AccessibilityAudioActivity", exported = true, enabled = true),
        )
        assertNull(DefaultLauncherPolicy.pickAccessibilityActivity(invalidAndSubScreens))

        val generic = ActivityCandidate("com.xiaomi.tv.settings", "com.xiaomi.tv.settings.TvAccessibilityMenu", exported = true, enabled = true)
        val settingsAct = ActivityCandidate("com.xiaomi.tv.settings", "com.xiaomi.tv.settings.oemlink.AccessibilitySettingsActivity", exported = true, enabled = true)
        val mainAct = ActivityCandidate("com.xiaomi.tv.settings", "com.xiaomi.tv.settings.system.AccessibilityActivity", exported = true, enabled = true)

        val pickedMain = DefaultLauncherPolicy.pickAccessibilityActivity(invalidAndSubScreens + listOf(generic, settingsAct, mainAct))
        assertNotNull(pickedMain)
        assertEquals(mainAct.className, pickedMain?.className)

        val pickedSettings = DefaultLauncherPolicy.pickAccessibilityActivity(invalidAndSubScreens + listOf(generic, settingsAct))
        assertEquals(settingsAct.className, pickedSettings?.className)

        val pickedGeneric = DefaultLauncherPolicy.pickAccessibilityActivity(invalidAndSubScreens + listOf(generic))
        assertEquals(generic.className, pickedGeneric?.className)
    }

    @Test
    fun shouldFallbackAfterRoleResultHandlesAllOutcomes() {
        assertFalse(
            DefaultLauncherPolicy.shouldFallbackAfterRoleResult(
                resultOk = true,
                isSystemDefault = true,
                elapsedMs = 100L,
            ),
        )
        assertFalse(
            DefaultLauncherPolicy.shouldFallbackAfterRoleResult(
                resultOk = false,
                isSystemDefault = true,
                elapsedMs = 50L,
            ),
        )
        assertTrue(
            DefaultLauncherPolicy.shouldFallbackAfterRoleResult(
                resultOk = false,
                isSystemDefault = false,
                elapsedMs = 120L,
            ),
        )
        assertFalse(
            DefaultLauncherPolicy.shouldFallbackAfterRoleResult(
                resultOk = false,
                isSystemDefault = false,
                elapsedMs = 950L,
            ),
        )
        assertTrue(
            DefaultLauncherPolicy.shouldFallbackAfterRoleResult(
                resultOk = true,
                isSystemDefault = false,
                elapsedMs = 1200L,
            ),
        )
    }

    @Test
    fun isRestrictedSettingsBlockedHandlesAndroid12Through15AndOverrides() {
        // Android 12 (API 32) and lower never enforce ACCESS_RESTRICTED_SETTINGS.
        assertFalse(
            DefaultLauncherPolicy.isRestrictedSettingsBlocked(
                sdkInt = 32,
                appOpsRawMode = DefaultLauncherPolicy.APP_OPS_MODE_ERRORED,
                packageSource = DefaultLauncherPolicy.PACKAGE_SOURCE_LOCAL_FILE,
            ),
        )

        // Android 13-14 (API 33-34): explicit ERRORED/IGNORED blocks; ALLOWED allows.
        assertTrue(
            DefaultLauncherPolicy.isRestrictedSettingsBlocked(
                sdkInt = 34,
                appOpsRawMode = DefaultLauncherPolicy.APP_OPS_MODE_ERRORED,
                packageSource = DefaultLauncherPolicy.PACKAGE_SOURCE_STORE,
            ),
        )
        assertTrue(
            DefaultLauncherPolicy.isRestrictedSettingsBlocked(
                sdkInt = 34,
                appOpsRawMode = DefaultLauncherPolicy.APP_OPS_MODE_IGNORED,
                packageSource = DefaultLauncherPolicy.PACKAGE_SOURCE_LOCAL_FILE,
            ),
        )
        assertFalse(
            DefaultLauncherPolicy.isRestrictedSettingsBlocked(
                sdkInt = 34,
                appOpsRawMode = DefaultLauncherPolicy.APP_OPS_MODE_ALLOWED,
                packageSource = DefaultLauncherPolicy.PACKAGE_SOURCE_LOCAL_FILE,
            ),
        )
        // MODE_DEFAULT on API 33-34 does not falsely flag sideloads when OEM did not deny.
        assertFalse(
            DefaultLauncherPolicy.isRestrictedSettingsBlocked(
                sdkInt = 34,
                appOpsRawMode = DefaultLauncherPolicy.APP_OPS_MODE_DEFAULT,
                packageSource = DefaultLauncherPolicy.PACKAGE_SOURCE_LOCAL_FILE,
            ),
        )
        // Unavailable AppOps falls back to package source check on API 33+.
        assertTrue(
            DefaultLauncherPolicy.isRestrictedSettingsBlocked(
                sdkInt = 34,
                appOpsRawMode = null,
                packageSource = DefaultLauncherPolicy.PACKAGE_SOURCE_LOCAL_FILE,
            ),
        )
        assertTrue(
            DefaultLauncherPolicy.isRestrictedSettingsBlocked(
                sdkInt = 34,
                appOpsRawMode = null,
                packageSource = DefaultLauncherPolicy.PACKAGE_SOURCE_DOWNLOADED_FILE,
            ),
        )
        assertFalse(
            DefaultLauncherPolicy.isRestrictedSettingsBlocked(
                sdkInt = 34,
                appOpsRawMode = null,
                packageSource = DefaultLauncherPolicy.PACKAGE_SOURCE_STORE,
            ),
        )
        assertFalse(
            DefaultLauncherPolicy.isRestrictedSettingsBlocked(
                sdkInt = 34,
                appOpsRawMode = null,
                packageSource = DefaultLauncherPolicy.PACKAGE_SOURCE_UNSPECIFIED,
            ),
        )
        assertFalse(
            DefaultLauncherPolicy.isRestrictedSettingsBlocked(
                sdkInt = 34,
                appOpsRawMode = null,
                packageSource = null,
            ),
        )

        // Android 15+ (API 35+): MODE_DEFAULT defers to package source until explicitly allowed.
        assertFalse(
            DefaultLauncherPolicy.isRestrictedSettingsBlocked(
                sdkInt = 35,
                appOpsRawMode = DefaultLauncherPolicy.APP_OPS_MODE_ALLOWED,
                packageSource = DefaultLauncherPolicy.PACKAGE_SOURCE_LOCAL_FILE,
            ),
        )
        assertTrue(
            DefaultLauncherPolicy.isRestrictedSettingsBlocked(
                sdkInt = 35,
                appOpsRawMode = DefaultLauncherPolicy.APP_OPS_MODE_DEFAULT,
                packageSource = DefaultLauncherPolicy.PACKAGE_SOURCE_LOCAL_FILE,
            ),
        )
        assertTrue(
            DefaultLauncherPolicy.isRestrictedSettingsBlocked(
                sdkInt = 35,
                appOpsRawMode = DefaultLauncherPolicy.APP_OPS_MODE_DEFAULT,
                packageSource = DefaultLauncherPolicy.PACKAGE_SOURCE_DOWNLOADED_FILE,
            ),
        )
        assertFalse(
            DefaultLauncherPolicy.isRestrictedSettingsBlocked(
                sdkInt = 35,
                appOpsRawMode = DefaultLauncherPolicy.APP_OPS_MODE_DEFAULT,
                packageSource = DefaultLauncherPolicy.PACKAGE_SOURCE_UNSPECIFIED,
            ),
        )
        assertFalse(
            DefaultLauncherPolicy.isRestrictedSettingsBlocked(
                sdkInt = 35,
                appOpsRawMode = DefaultLauncherPolicy.APP_OPS_MODE_DEFAULT,
                packageSource = DefaultLauncherPolicy.PACKAGE_SOURCE_STORE,
            ),
        )
    }

    @Test
    fun resolveAccessibilityStatusPrioritizesRunningThenBlockedThenRestricted() {
        assertEquals(
            NativeBridge.ACCESSIBILITY_ACTIVE,
            DefaultLauncherPolicy.resolveAccessibilityStatus(
                isRunning = true,
                isEnabledInSettings = true,
                isRestrictedBySystem = true,
            ),
        )
        assertEquals(
            NativeBridge.ACCESSIBILITY_BLOCKED,
            DefaultLauncherPolicy.resolveAccessibilityStatus(
                isRunning = false,
                isEnabledInSettings = true,
                isRestrictedBySystem = true,
            ),
        )
        assertEquals(
            NativeBridge.ACCESSIBILITY_RESTRICTED,
            DefaultLauncherPolicy.resolveAccessibilityStatus(
                isRunning = false,
                isEnabledInSettings = false,
                isRestrictedBySystem = true,
            ),
        )
        assertEquals(
            NativeBridge.ACCESSIBILITY_OFF,
            DefaultLauncherPolicy.resolveAccessibilityStatus(
                isRunning = false,
                isEnabledInSettings = false,
                isRestrictedBySystem = false,
            ),
        )
    }
}
