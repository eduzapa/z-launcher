package com.eduzapa.zlauncher

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SoundEngineTest {
    @Test
    fun centerPanGivesExactEqualGain() {
        val (left, right) = SoundEngine.stereoGains(0.34f, 0f)
        assertEquals(0.34f, left, 0f)
        assertEquals(0.34f, right, 0f)
    }

    @Test
    fun leftAndRightPanFavorCorrespondingChannel() {
        val (lLeft, lRight) = SoundEngine.stereoGains(0.34f, -0.75f)
        assertTrue("Expected left > right for negative pan, got ($lLeft, $lRight)", lLeft > lRight)

        val (rLeft, rRight) = SoundEngine.stereoGains(0.34f, 0.75f)
        assertTrue("Expected right > left for positive pan, got ($rLeft, $rRight)", rRight > rLeft)
    }

    @Test
    fun mirrorSymmetrySwapsChannels() {
        val pos = SoundEngine.stereoGains(0.40f, 0.65f)
        val neg = SoundEngine.stereoGains(0.40f, -0.65f)
        assertEquals(pos.first, neg.second, 1e-6f)
        assertEquals(pos.second, neg.first, 1e-6f)
    }

    @Test
    fun equalPowerIsPreservedWhenUnclipped() {
        val gain = 0.36f
        val expectedPower = 2f * gain * gain
        for (pan in listOf(-1f, -0.6f, -0.2f, 0f, 0.2f, 0.6f, 1f)) {
            val (left, right) = SoundEngine.stereoGains(gain, pan)
            val power = left * left + right * right
            assertEquals("Power mismatch at pan=$pan", expectedPower, power, 1e-5f)
        }
    }

    @Test
    fun panAndGainAreClampedSafely() {
        val negClamped = SoundEngine.stereoGains(0.34f, -5f)
        val negEdge = SoundEngine.stereoGains(0.34f, -1f)
        assertEquals(negEdge.first, negClamped.first, 1e-6f)
        assertEquals(negEdge.second, negClamped.second, 1e-6f)

        val posClamped = SoundEngine.stereoGains(0.34f, 5f)
        val posEdge = SoundEngine.stereoGains(0.34f, 1f)
        assertEquals(posEdge.first, posClamped.first, 1e-6f)
        assertEquals(posEdge.second, posClamped.second, 1e-6f)

        val zero = SoundEngine.stereoGains(0f, 0.8f)
        assertEquals(0f, zero.first, 0f)
        assertEquals(0f, zero.second, 0f)

        val (fullLeft, fullRight) = SoundEngine.stereoGains(1f, -1f)
        assertTrue(fullLeft in 0f..1f)
        assertTrue(fullRight in 0f..1f)
        assertEquals(1f, fullLeft, 1e-6f)
    }
}
