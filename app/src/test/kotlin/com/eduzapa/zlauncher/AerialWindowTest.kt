package com.eduzapa.zlauncher

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test

class AerialWindowTest {
    private val source = ByteArray(20) { it.toByte() }
    private val window = AerialWindow(8)

    @Test fun wrapsAndEvictsOnlyOldestBytes() {
        window.append(0, source, 0, 6)
        window.append(6, source, 6, 5)
        assertEquals(0, window.available(2))
        val out = ByteArray(10)
        assertEquals(8, window.read(3, out, 1, 9))
        assertArrayEquals(source.copyOfRange(3, 11), out.copyOfRange(1, 9))
        assertEquals(0, window.available(11))
    }

    @Test fun discontinuityDiscardsPreviousRange() {
        window.append(4, source, 4, 6)
        window.append(12, source, 12, 3)
        assertEquals(0, window.available(7))
        assertEquals(3, window.available(12))
        window.append(2, source, 2, 4)
        assertEquals(0, window.available(12))
        assertEquals(2, window.available(4))
    }

    @Test fun oversizedReadAndLongFilePositions() {
        val pos = 5_000_000_003L
        window.append(pos, source, 1, 18)
        val out = ByteArray(8)
        assertEquals(8, window.read(pos + 10, out, 0, 8))
        assertArrayEquals(source.copyOfRange(11, 19), out)
        assertEquals(0, window.available(pos + 9))
    }
}
