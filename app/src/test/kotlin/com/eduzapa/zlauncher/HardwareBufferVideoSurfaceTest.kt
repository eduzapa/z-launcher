package com.eduzapa.zlauncher

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class HardwareBufferVideoSurfaceTest {
    @Test
    fun aspectFitHandlesExactWideTallAndInvalidDimensions() {
        assertArrayEquals(
            intArrayOf(0, 0, 1920, 1080),
            VideoSurfaceGeometry.computeAspectFitRect(3840, 2160, 1920, 1080),
        )
        // 21:9 (2520x1080) inside 16:9 (1920x1080) -> letterboxed vertically.
        val wide = VideoSurfaceGeometry.computeAspectFitRect(2520, 1080, 1920, 1080)
        assertTrue(wide[0] == 0 && wide[2] == 1920 && wide[1] > 0 && wide[3] < 1080)
        assertTrue(wide[1] + (1080 - wide[3]) in 250..265)

        // 4:3 (1440x1080) inside 16:9 (1920x1080) -> pillarboxed horizontally.
        assertArrayEquals(
            intArrayOf(240, 0, 1680, 1080),
            VideoSurfaceGeometry.computeAspectFitRect(1440, 1080, 1920, 1080),
        )

        // Invalid source dims fall back to full destination rect.
        assertArrayEquals(
            intArrayOf(0, 0, 1920, 1080),
            VideoSurfaceGeometry.computeAspectFitRect(0, 2160, 1920, 1080),
        )
    }

    @Test
    fun shouldSampleBackdropRespectsAllowanceFirstFrameAndThrottle() {
        val interval = 650_000_000L
        assertFalse(
            VideoSurfaceGeometry.shouldSampleBackdrop(
                firstPending = true,
                samplingAllowed = false,
                nowNs = 1_000_000_000L,
                lastSampleNs = 0L,
                intervalNs = interval,
            ),
        )
        assertTrue(
            VideoSurfaceGeometry.shouldSampleBackdrop(
                firstPending = true,
                samplingAllowed = true,
                nowNs = 1_000_000_000L,
                lastSampleNs = 999_000_000L,
                intervalNs = interval,
            ),
        )
        assertFalse(
            VideoSurfaceGeometry.shouldSampleBackdrop(
                firstPending = false,
                samplingAllowed = true,
                nowNs = 1_500_000_000L,
                lastSampleNs = 1_000_000_000L,
                intervalNs = interval,
            ),
        )
        assertTrue(
            VideoSurfaceGeometry.shouldSampleBackdrop(
                firstPending = false,
                samplingAllowed = true,
                nowNs = 1_650_000_000L,
                lastSampleNs = 1_000_000_000L,
                intervalNs = interval,
            ),
        )
        assertTrue(
            VideoSurfaceGeometry.shouldSampleBackdrop(
                firstPending = false,
                samplingAllowed = true,
                nowNs = 100_000_000L,
                lastSampleNs = 0L,
                intervalNs = interval,
            ),
        )
    }

    @Test
    fun staleEntriesToReclaimClampsToZero() {
        assertTrue(VideoSurfaceGeometry.staleEntriesToReclaim(0, 2) == 0)
        assertTrue(VideoSurfaceGeometry.staleEntriesToReclaim(2, 2) == 0)
        assertTrue(VideoSurfaceGeometry.staleEntriesToReclaim(5, 2) == 3)
        assertTrue(VideoSurfaceGeometry.staleEntriesToReclaim(8, 2) == 6)
        assertTrue(VideoSurfaceGeometry.staleEntriesToReclaim(3, -1) == 3)
    }

    @Test
    fun clipResetPreservesResumeSnapshotGlSample() {
        assertFalse(VideoSurfaceGeometry.shouldClearPendingGlSampleOnClipReset(fromResumeSnapshot = true))
        assertTrue(VideoSurfaceGeometry.shouldClearPendingGlSampleOnClipReset(fromResumeSnapshot = false))
    }
}
