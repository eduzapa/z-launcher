package com.eduzapa.zlauncher

import android.content.Context
import android.media.AudioAttributes
import android.media.SoundPool

class SoundEngine(context: Context) {
    private val pool = SoundPool.Builder()
        .setMaxStreams(4)
        .setAudioAttributes(
            AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_ASSISTANCE_SONIFICATION)
                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                .build(),
        )
        .build()

    private val tickId = pool.load(context, R.raw.tick, 1)
    private val clickId = pool.load(context, R.raw.click, 1)
    private val openId = pool.load(context, R.raw.open, 1)
    private val backId = pool.load(context, R.raw.back, 1)

    @Volatile
    var enabled: Boolean = true

    fun tick() = play(tickId, 0.55f, 0)
    fun click() = play(clickId, 0.65f, 1)
    fun open() = play(openId, 0.7f, 1)
    fun back() = play(backId, 0.65f, 1)

    private fun play(id: Int, gain: Float, priority: Int) {
        if (!enabled) return
        pool.play(id, gain, gain, priority, 0, 1f)
    }

    fun release() {
        pool.release()
    }
}
