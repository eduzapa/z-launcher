package com.eduzapa.zlauncher

/** Recent compressed bytes, indexed by file position. Accessed by the progressive loader. */
internal class AerialWindow(capacity: Int) {
    private val data = ByteArray(capacity)
    private var start = 0L
    private var end = 0L

    fun available(position: Long): Int =
        if (position in start until end) (end - position).toInt() else 0

    fun read(position: Long, target: ByteArray, offset: Int, length: Int): Int {
        val count = minOf(length, available(position))
        if (count == 0) return 0
        val index = (position % data.size).toInt()
        val first = minOf(count, data.size - index)
        data.copyInto(target, offset, index, index + first)
        if (first < count) data.copyInto(target, offset + first, 0, count - first)
        return count
    }

    fun append(position: Long, source: ByteArray, offset: Int, length: Int) {
        if (position != end) start = position
        end = position + length
        start = maxOf(start, end - data.size)
        val count = minOf(length, data.size)
        val index = ((end - count) % data.size).toInt()
        val from = offset + length - count
        val first = minOf(count, data.size - index)
        source.copyInto(data, index, from, from + first)
        if (first < count) source.copyInto(data, 0, from + first, from + count)
    }
}
