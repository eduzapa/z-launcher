package com.eduzapa.zlauncher

import android.content.Context
import android.media.AudioAttributes
import android.media.SoundPool
import android.os.SystemClock
import java.util.concurrent.ConcurrentHashMap
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.sin

class SoundEngine(context: Context) {
    private val readyIds = ConcurrentHashMap.newKeySet<Int>()

    private val pool = SoundPool.Builder()
        .setMaxStreams(6)
        .setAudioAttributes(
            AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                .build(),
        )
        .build()
        .apply {
            setOnLoadCompleteListener { _, sampleId, status ->
                if (status == 0) {
                    readyIds.add(sampleId)
                }
            }
        }

    private val tickId = pool.load(context, R.raw.tick, 1)
    private val tickSmallId = pool.load(context, R.raw.tick_small, 1)
    private val clickId = pool.load(context, R.raw.click, 1)
    private val openId = pool.load(context, R.raw.open, 1)
    private val pushId = pool.load(context, R.raw.push, 1)
    private val backId = pool.load(context, R.raw.back, 1)
    private val bumpId = pool.load(context, R.raw.bump, 1)

    @Volatile
    var enabled: Boolean = true

    private var lastTickAtMs: Long = 0L
    private var tickAlternate: Boolean = false

    fun tick(pan: Float = 0f) = play(tickId, GAIN_TICK, pan, priority = 0, varyPitch = true)
    fun tickSmall(pan: Float = 0f) = play(tickSmallId, GAIN_TICK_SMALL, pan, priority = 0, varyPitch = true)
    fun click(pan: Float = 0f) = play(clickId, GAIN_CLICK, pan, priority = 1)
    fun open(pan: Float = 0f) = play(openId, GAIN_OPEN, pan, priority = 2)
    fun push(pan: Float = 0f) = play(pushId, GAIN_PUSH, pan, priority = 1)
    fun back(pan: Float = 0f) = play(backId, GAIN_BACK, pan, priority = 1)
    fun bump(pan: Float = 0f) = play(bumpId, GAIN_BUMP, pan, priority = 0)

    private fun play(
        id: Int,
        gain: Float,
        pan: Float,
        priority: Int,
        varyPitch: Boolean = false,
    ) {
        if (!enabled || !readyIds.contains(id)) return
        val rate = if (varyPitch) nextScrollRate() else 1f
        val (left, right) = stereoGains(gain, pan)
        pool.play(id, left, right, priority, 0, rate)
    }

    private fun nextScrollRate(): Float {
        val now = SystemClock.uptimeMillis()
        val rapid = lastTickAtMs != 0L && (now - lastTickAtMs) < RAPID_SCROLL_WINDOW_MS
        lastTickAtMs = now
        return if (rapid) {
            tickAlternate = !tickAlternate
            if (tickAlternate) 0.992f else 1.008f
        } else {
            tickAlternate = false
            1f
        }
    }

    fun release() {
        readyIds.clear()
        pool.release()
    }

    companion object {
        internal const val STEREO_WIDTH = 0.42f
        private const val SQRT2 = 1.4142135623730951
        private const val RAPID_SCROLL_WINDOW_MS = 160L

        private const val GAIN_TICK = 0.34f
        private const val GAIN_TICK_SMALL = 0.28f
        private const val GAIN_CLICK = 0.40f
        private const val GAIN_OPEN = 0.44f
        private const val GAIN_PUSH = 0.36f
        private const val GAIN_BACK = 0.36f
        private const val GAIN_BUMP = 0.32f

        internal fun stereoGains(
            gain: Float,
            pan: Float,
            stereoWidth: Float = STEREO_WIDTH,
        ): Pair<Float, Float> {
            val cleanGain = gain.coerceIn(0f, 1f)
            val cleanPan = pan.coerceIn(-1f, 1f)
            val cleanWidth = stereoWidth.coerceIn(0f, 1f)
            if (cleanPan == 0f || cleanWidth == 0f) {
                return cleanGain to cleanGain
            }
            val scaledPan = cleanPan * cleanWidth
            val angle = ((scaledPan + 1f) * 0.5f) * (PI * 0.5)
            val left = (SQRT2 * cos(angle) * cleanGain).toFloat().coerceIn(0f, 1f)
            val right = (SQRT2 * sin(angle) * cleanGain).toFloat().coerceIn(0f, 1f)
            return left to right
        }
    }
}
