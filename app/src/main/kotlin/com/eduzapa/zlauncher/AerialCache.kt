package com.eduzapa.zlauncher

import android.net.Uri
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec

/** Reuse the MP4 index and recent compressed samples across player releases. */
@OptIn(UnstableApi::class)
internal class AerialCache(private val video: Uri) {
    // MP4 metadata may be at either end. Reading it must not evict playback data.
    private val prefix = AerialWindow(INDEX_BYTES)
    private var tail: AerialWindow? = null
    private val recent = AerialWindow(3 * 1024 * 1024)
    private var fileLength = C.LENGTH_UNSET.toLong()

    private fun windowAt(position: Long): AerialWindow? = when {
        recent.available(position) > 0 -> recent
        prefix.available(position) > 0 -> prefix
        else -> tail?.takeIf { it.available(position) > 0 }
    }

    fun wrap(upstream: DataSource): DataSource = object : DataSource by upstream {
        private var cachedRequest: DataSpec? = null
        private var position = 0L
        private var cacheable = false

        override fun open(dataSpec: DataSpec): Long {
            position = dataSpec.position
            cacheable = dataSpec.uri == video && dataSpec.length == C.LENGTH_UNSET.toLong() &&
                dataSpec.httpMethod == DataSpec.HTTP_METHOD_GET
            if (cacheable && fileLength > position && windowAt(position) != null) {
                cachedRequest = dataSpec
                return fileLength - position
            }
            val available = upstream.open(dataSpec)
            if (cacheable && available > 0) fileLength = position + available
            return available
        }

        override fun getUri(): Uri? = cachedRequest?.uri ?: upstream.uri

        override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
            val request = cachedRequest
            if (request != null) {
                val count = windowAt(position)?.read(position, buffer, offset, length) ?: 0
                if (count > 0 || length == 0) {
                    position += count
                    return count
                }
                if (position == fileLength) return C.RESULT_END_OF_INPUT
                cachedRequest = null
                upstream.open(request.subrange(position - request.position))
            }
            val read = upstream.read(buffer, offset, length)
            if (cacheable && read > 0 && fileLength > 0) {
                if (fileLength - position <= INDEX_BYTES) {
                    val index = tail ?: AerialWindow(INDEX_BYTES).also { tail = it }
                    index.append(position, buffer, offset, read)
                } else {
                    if (position == prefix.available(0).toLong() && position < INDEX_BYTES) {
                        prefix.append(position, buffer, offset, minOf(read, INDEX_BYTES - position.toInt()))
                    }
                    recent.append(position, buffer, offset, read)
                }
                position += read
            }
            return read
        }

        override fun close() {
            if (cachedRequest == null) upstream.close()
            cachedRequest = null
        }
    }

    private companion object {
        const val INDEX_BYTES = 256 * 1024
    }
}
