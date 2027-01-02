package com.eduzapa.zlauncher

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import javax.microedition.khronos.egl.EGL10

class GlCompatTest {
    @Test
    fun tierSpecsProgressFromRgba8888ToMinimalFallback() {
        val specs = EglConfigSelector.tierSpecs()
        assertEquals(5, specs.size)
        for (spec in specs) {
            assertEquals("Every EGL spec must terminate with EGL_NONE", EGL10.EGL_NONE, spec.last())
        }
        assertEquals(EglConfigSelector.EGL_OPENGL_ES2_BIT, specs[0][1])
        assertEquals(8, specs[0][5]) // red
        assertEquals(8, specs[0][7]) // green
        assertEquals(8, specs[0][9]) // blue
        assertEquals(8, specs[0][11]) // alpha
        assertTrue(specs.last().size == 1 && specs.last()[0] == EGL10.EGL_NONE)
    }

    @Test
    fun pickBestIndexReturnsNegativeOneWhenEmpty() {
        assertEquals(-1, EglConfigSelector.pickBestIndex(emptyList()))
    }

    @Test
    fun prefersMaliG52Rgba8888WithoutDepthOrMsaa() {
        val candidates = listOf(
            EglConfigCandidate(8, 8, 8, 8, 24, 8, 0, EglConfigSelector.EGL_NONE_VALUE),
            EglConfigCandidate(8, 8, 8, 8, 0, 0, 4, EglConfigSelector.EGL_NONE_VALUE),
            EglConfigCandidate(8, 8, 8, 8, 0, 0, 0, EglConfigSelector.EGL_SLOW_CONFIG),
            EglConfigCandidate(8, 8, 8, 0, 0, 0, 0, EglConfigSelector.EGL_NONE_VALUE),
            EglConfigCandidate(8, 8, 8, 8, 0, 0, 0, EglConfigSelector.EGL_NONE_VALUE),
        )
        assertEquals(4, EglConfigSelector.pickBestIndex(candidates))
    }

    @Test
    fun picksCleanlyOnMali470AndRgb565Devices() {
        val mali470 = listOf(
            EglConfigCandidate(8, 8, 8, 8, 16, 0, 0, EglConfigSelector.EGL_NONE_VALUE),
            EglConfigCandidate(5, 6, 5, 0, 0, 0, 0, EglConfigSelector.EGL_NONE_VALUE),
            EglConfigCandidate(8, 8, 8, 0, 0, 0, 0, EglConfigSelector.EGL_NONE_VALUE),
        )
        assertEquals(2, EglConfigSelector.pickBestIndex(mali470))

        val rgb565Only = listOf(
            EglConfigCandidate(5, 6, 5, 0, 16, 0, 0, EglConfigSelector.EGL_NONE_VALUE),
            EglConfigCandidate(5, 6, 5, 0, 0, 0, 0, EglConfigSelector.EGL_NONE_VALUE),
        )
        assertEquals(1, EglConfigSelector.pickBestIndex(rgb565Only))
    }

    @Test
    fun avoidsSlowAndNonConformantWhenHardwareExistsButFallsBackIfOnlyOption() {
        val mixed = listOf(
            EglConfigCandidate(8, 8, 8, 8, 0, 0, 0, EglConfigSelector.EGL_NON_CONFORMANT_CONFIG),
            EglConfigCandidate(8, 8, 8, 8, 0, 0, 0, EglConfigSelector.EGL_SLOW_CONFIG),
            EglConfigCandidate(5, 6, 5, 0, 0, 0, 0, EglConfigSelector.EGL_NONE_VALUE),
        )
        assertEquals(2, EglConfigSelector.pickBestIndex(mixed))

        val slowVsNonConformant = listOf(
            EglConfigCandidate(8, 8, 8, 8, 0, 0, 0, EglConfigSelector.EGL_NON_CONFORMANT_CONFIG),
            EglConfigCandidate(5, 6, 5, 0, 16, 0, 0, EglConfigSelector.EGL_SLOW_CONFIG),
        )
        assertEquals(1, EglConfigSelector.pickBestIndex(slowVsNonConformant))
    }

    @Test
    fun requireAlphaSpecsRequireEightBitAlphaInEveryTier() {
        val specs = EglConfigSelector.tierSpecs(requireAlpha = true)
        assertEquals(2, specs.size)
        for (spec in specs) {
            assertEquals(EGL10.EGL_NONE, spec.last())
            val alphaIdx = spec.indexOfFirst { it == EGL10.EGL_ALPHA_SIZE }
            assertTrue("Expected EGL_ALPHA_SIZE in spec", alphaIdx >= 0 && alphaIdx + 1 < spec.size)
            assertEquals(8, spec[alphaIdx + 1])
        }
    }

    @Test
    fun videoRenderModePolicyGatesAndNormalizesCleanly() {
        assertEquals(StatePrefs.VIDEO_MODE_STANDARD, VideoRenderModePolicy.normalizeMode(0))
        assertEquals(StatePrefs.VIDEO_MODE_NATIVE_4K, VideoRenderModePolicy.normalizeMode(1))
        assertEquals(StatePrefs.VIDEO_MODE_STANDARD, VideoRenderModePolicy.normalizeMode(99))
        assertEquals(StatePrefs.VIDEO_MODE_STANDARD, VideoRenderModePolicy.normalizeMode(-1))

        assertTrue(
            VideoRenderModePolicy.supportsNative4k(
                apiLevel = 33,
                physicalWidth = 3840,
                physicalHeight = 2160,
                translucentEglAvailable = true,
                hardwareBufferBackdropSupported = true,
                isLegacyGpu = false,
            ),
        )
        assertTrue(
            VideoRenderModePolicy.supportsNative4k(
                apiLevel = 34,
                physicalWidth = 3840,
                physicalHeight = 2160,
                translucentEglAvailable = true,
                hardwareBufferBackdropSupported = true,
                isLegacyGpu = false,
            ),
        )
        assertFalse(
            VideoRenderModePolicy.supportsNative4k(
                apiLevel = 32,
                physicalWidth = 3840,
                physicalHeight = 2160,
                translucentEglAvailable = true,
                hardwareBufferBackdropSupported = true,
                isLegacyGpu = false,
            ),
        )
        assertFalse(
            VideoRenderModePolicy.supportsNative4k(
                apiLevel = 34,
                physicalWidth = 3840,
                physicalHeight = 2160,
                translucentEglAvailable = true,
                hardwareBufferBackdropSupported = false,
                isLegacyGpu = false,
            ),
        )
        assertFalse(
            VideoRenderModePolicy.supportsNative4k(
                apiLevel = 34,
                physicalWidth = 3840,
                physicalHeight = 2160,
                translucentEglAvailable = false,
                hardwareBufferBackdropSupported = true,
                isLegacyGpu = false,
            ),
        )
        assertFalse(
            VideoRenderModePolicy.supportsNative4k(
                apiLevel = 34,
                physicalWidth = 3840,
                physicalHeight = 2160,
                translucentEglAvailable = true,
                hardwareBufferBackdropSupported = true,
                isLegacyGpu = true,
            ),
        )
        assertFalse(
            VideoRenderModePolicy.supportsNative4k(
                apiLevel = 34,
                physicalWidth = 1920,
                physicalHeight = 1080,
                translucentEglAvailable = true,
                hardwareBufferBackdropSupported = true,
                isLegacyGpu = false,
            ),
        )
        assertFalse(
            VideoRenderModePolicy.supportsNative4k(
                apiLevel = 34,
                physicalWidth = 0,
                physicalHeight = 0,
                translucentEglAvailable = true,
                hardwareBufferBackdropSupported = true,
                isLegacyGpu = false,
            ),
        )

        assertEquals(
            StatePrefs.VIDEO_MODE_NATIVE_4K,
            VideoRenderModePolicy.resolveEffectiveMode(StatePrefs.VIDEO_MODE_NATIVE_4K, supported = true),
        )
        assertEquals(
            StatePrefs.VIDEO_MODE_STANDARD,
            VideoRenderModePolicy.resolveEffectiveMode(StatePrefs.VIDEO_MODE_NATIVE_4K, supported = false),
        )
        assertEquals(
            StatePrefs.VIDEO_MODE_STANDARD,
            VideoRenderModePolicy.resolveEffectiveMode(StatePrefs.VIDEO_MODE_STANDARD, supported = true),
        )
    }
}
