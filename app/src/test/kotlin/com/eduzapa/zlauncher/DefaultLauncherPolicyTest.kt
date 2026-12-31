package com.eduzapa.zlauncher

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DefaultLauncherPolicyTest {
    @Test
    fun computeModeCoversAllCombinationsWithSystemPrecedence() {
        assertEquals(DefaultLauncherPolicy.MODE_NONE, DefaultLauncherPolicy.computeMode(false, false))
        assertEquals(DefaultLauncherPolicy.MODE_ACCESSIBILITY, DefaultLauncherPolicy.computeMode(false, true))
        assertEquals(DefaultLauncherPolicy.MODE_SYSTEM, DefaultLauncherPolicy.computeMode(true, false))
        assertEquals(DefaultLauncherPolicy.MODE_SYSTEM, DefaultLauncherPolicy.computeMode(true, true))
    }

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
    fun shouldFallbackToAccessibilityAfterRoleResultHandlesAllOutcomes() {
        assertFalse(
            DefaultLauncherPolicy.shouldFallbackToAccessibilityAfterRoleResult(
                resultOk = true,
                isSystemDefault = true,
                elapsedMs = 100L,
            ),
        )
        assertFalse(
            DefaultLauncherPolicy.shouldFallbackToAccessibilityAfterRoleResult(
                resultOk = false,
                isSystemDefault = true,
                elapsedMs = 50L,
            ),
        )
        assertTrue(
            DefaultLauncherPolicy.shouldFallbackToAccessibilityAfterRoleResult(
                resultOk = false,
                isSystemDefault = false,
                elapsedMs = 120L,
            ),
        )
        assertFalse(
            DefaultLauncherPolicy.shouldFallbackToAccessibilityAfterRoleResult(
                resultOk = false,
                isSystemDefault = false,
                elapsedMs = 950L,
            ),
        )
        assertTrue(
            DefaultLauncherPolicy.shouldFallbackToAccessibilityAfterRoleResult(
                resultOk = true,
                isSystemDefault = false,
                elapsedMs = 1200L,
            ),
        )
    }
}
