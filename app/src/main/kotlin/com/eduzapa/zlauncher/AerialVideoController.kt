package com.eduzapa.zlauncher

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.graphics.Bitmap
import android.net.Uri
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.util.Log
import android.view.PixelCopy
import android.view.SurfaceView
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.VideoSize
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.ExoPlayer
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import kotlin.coroutines.resume
import tv.projectivy.plugin.wallpaperprovider.api.Event
import tv.projectivy.plugin.wallpaperprovider.api.IWallpaperProviderService
import tv.projectivy.plugin.wallpaperprovider.api.WallpaperType
import java.io.IOException
import java.nio.ByteBuffer

class AerialVideoController(
    private val context: Context,
    private val surfaceView: SurfaceView,
    private val scope: CoroutineScope,
    private val onRenderingChanged: (Boolean) -> Unit,
    private val onBackdropFrame: (ByteBuffer, Int, Int) -> Unit,
) {
    private val appContext = context.applicationContext
    private val mainHandler = Handler(Looper.getMainLooper())
    private val pending = ArrayDeque<Uri>()

    private var player: ExoPlayer? = null
    private var currentUri: Uri? = null
    private var started = false
    private var resumed = false
    private var gridCovering = false
    private var videoRendering = false
    private var rotateIntervalMin = 5

    private var catalogJob: Job? = null
    private var rotateJob: Job? = null
    private var sampleJob: Job? = null

    private val sampleBitmap = Bitmap.createBitmap(SAMPLE_W, SAMPLE_H, Bitmap.Config.ARGB_8888)
    private val sampleBuffer: ByteBuffer = ByteBuffer.allocateDirect(SAMPLE_W * SAMPLE_H * 4)
    private var consecutiveCopyFailures = 0
    private var pixelCopyDisabled = false
    private var loggedFirstCopy = false
    private var copyInFlight = false
    private var destroyed = false

    fun onStart() {
        started = true
        if (currentUri != null) {
            startPlayer(currentUri!!)
        } else {
            loadNextAerial()
        }
        scheduleRotation()
    }

    fun onResume() {
        resumed = true
        syncPlayback()
    }

    fun onPause() {
        resumed = false
        syncPlayback()
    }

    fun setGridCovering(covered: Boolean) {
        if (gridCovering == covered) return
        gridCovering = covered
        syncPlayback()
    }

    private fun syncPlayback() {
        val active = resumed && !gridCovering
        player?.playWhenReady = active
        if (active && videoRendering) {
            startSampler()
        } else {
            stopSampler()
        }
    }

    fun onStop() {
        started = false
        resumed = false
        stopSampler()
        rotateJob?.cancel()
        rotateJob = null
        catalogJob?.cancel()
        catalogJob = null
        releasePlayer()
    }

    fun onDestroy() {
        destroyed = true
        onStop()
        if (!copyInFlight && !sampleBitmap.isRecycled) {
            sampleBitmap.recycle()
        }
    }

    fun clearCache() {
        currentUri = null
        pending.clear()
    }

    fun setRotationIntervalMin(minutes: Int) {
        rotateIntervalMin = minutes
        if (started) scheduleRotation()
    }

    fun nextVideo() {
        loadNextAerial()
        scheduleRotation()
    }

    private fun scheduleRotation() {
        rotateJob?.cancel()
        rotateJob = null
        if (rotateIntervalMin <= 0) return
        val intervalMs = rotateIntervalMin * 60_000L
        rotateJob = scope.launch {
            while (isActive && started) {
                delay(intervalMs)
                if (started && resumed && !gridCovering) {
                    loadNextAerial()
                }
            }
        }
    }

    private fun loadNextAerial() {
        catalogJob?.cancel()
        catalogJob = scope.launch {
            val uri = runCatching { nextAerialUri(currentUri) }
                .onFailure { Log.w(TAG, "Aerial Views lookup failed: ${it.message}") }
                .getOrNull() ?: return@launch
            currentUri = uri
            Log.i(TAG, "Playing Aerial Views video: $uri")
            if (started) startPlayer(uri)
        }
    }

    @OptIn(UnstableApi::class)
    private fun startPlayer(uri: Uri) {
        releasePlayer()
        val exo = ExoPlayer.Builder(appContext)
            .setLoadControl(
                DefaultLoadControl.Builder()
                    .setBufferDurationsMs(1_000, 3_000, 250, 500)
                    .setTargetBufferBytes(6 * 1024 * 1024)
                    .setPrioritizeTimeOverSizeThresholds(false)
                    .build(),
            )
            .build()
        player = exo
        exo.trackSelectionParameters = exo.trackSelectionParameters.buildUpon()
            .setTrackTypeDisabled(C.TRACK_TYPE_AUDIO, true)
            .build()
        exo.volume = 0f
        exo.repeatMode = Player.REPEAT_MODE_ONE
        exo.videoScalingMode = C.VIDEO_SCALING_MODE_SCALE_TO_FIT
        exo.videoChangeFrameRateStrategy = C.VIDEO_CHANGE_FRAME_RATE_STRATEGY_OFF
        exo.addListener(object : Player.Listener {
            override fun onRenderedFirstFrame() {
                if (player !== exo) return
                Log.i(TAG, "Aerial Views first frame rendered!")
                setRendering(true)
            }

            override fun onVideoSizeChanged(videoSize: VideoSize) {
                if (player !== exo) return
                Log.i(
                    TAG,
                    "Aerial video size: ${videoSize.width}x${videoSize.height} (ratio=${videoSize.pixelWidthHeightRatio})",
                )
            }

            override fun onPlayerError(error: PlaybackException) {
                if (player !== exo) return
                Log.w(TAG, "Aerial playback error: ${error.errorCodeName}", error)
                setRendering(false)
                scope.launch {
                    delay(4_000)
                    if (started) loadNextAerial()
                }
            }
        })
        exo.setVideoSurfaceView(surfaceView)
        exo.setMediaItem(MediaItem.fromUri(uri))
        exo.playWhenReady = resumed && !gridCovering
        exo.prepare()
    }

    private fun releasePlayer() {
        val current = player ?: return
        player = null
        runCatching { current.release() }
        setRendering(false)
    }

    private fun setRendering(rendering: Boolean) {
        if (videoRendering == rendering) return
        videoRendering = rendering
        onRenderingChanged(rendering)
        syncPlayback()
    }

    private fun startSampler() {
        if (pixelCopyDisabled || sampleJob?.isActive == true) return
        sampleJob = scope.launch {
            while (isActive && !destroyed && resumed && !gridCovering && videoRendering && !pixelCopyDisabled) {
                if (!copyInFlight) {
                    requestBackdropCopy()
                }
                delay(SAMPLE_INTERVAL_MS)
            }
        }
    }

    private fun stopSampler() {
        sampleJob?.cancel()
        sampleJob = null
    }

    private suspend fun requestBackdropCopy() {
        if (destroyed || sampleBitmap.isRecycled || copyInFlight) return
        if (surfaceView.holder.surface?.isValid != true || surfaceView.width <= 0 || surfaceView.height <= 0) {
            return
        }
        val result = suspendCancellableCoroutine<Int?> { cont ->
            copyInFlight = true
            try {
                PixelCopy.request(
                    surfaceView,
                    sampleBitmap,
                    { copyResult ->
                        copyInFlight = false
                        if (destroyed) {
                            if (!sampleBitmap.isRecycled) {
                                sampleBitmap.recycle()
                            }
                            if (cont.isActive) cont.resume(null)
                        } else if (cont.isActive) {
                            cont.resume(copyResult)
                        }
                    },
                    mainHandler,
                )
            } catch (e: IllegalArgumentException) {
                copyInFlight = false
                consecutiveCopyFailures++
                if (consecutiveCopyFailures >= MAX_COPY_FAILURES) {
                    pixelCopyDisabled = true
                    Log.w(TAG, "PixelCopy unavailable: ${e.message}; using smoked-glass fallback")
                    stopSampler()
                }
                if (cont.isActive) cont.resume(null)
            }
        } ?: return

        if (destroyed || sampleBitmap.isRecycled || !resumed || gridCovering || !videoRendering || pixelCopyDisabled) {
            return
        }
        if (result == PixelCopy.SUCCESS) {
            consecutiveCopyFailures = 0
            if (!loggedFirstCopy) {
                loggedFirstCopy = true
                Log.i(TAG, "PixelCopy backdrop sampling active (${SAMPLE_W}x${SAMPLE_H})")
            }
            sampleBuffer.rewind()
            sampleBitmap.copyPixelsToBuffer(sampleBuffer)
            sampleBuffer.rewind()
            onBackdropFrame(sampleBuffer, SAMPLE_W, SAMPLE_H)
        } else {
            consecutiveCopyFailures++
            if (consecutiveCopyFailures >= MAX_COPY_FAILURES) {
                pixelCopyDisabled = true
                Log.w(TAG, "PixelCopy disabled after $consecutiveCopyFailures failures (last code=$result); using smoked-glass fallback")
                stopSampler()
            }
        }
    }

    private suspend fun nextAerialUri(current: Uri?): Uri {
        if (pending.isEmpty()) {
            val videos = queryAerialViews().shuffled()
            pending.addAll(videos.filterNot { it == current })
            if (pending.isEmpty()) pending.addAll(videos)
        }
        return pending.removeFirstOrNull() ?: throw IOException("Aerial Views returned no playable videos")
    }

    private suspend fun queryAerialViews(): List<Uri> {
        val service = CompletableDeferred<IWallpaperProviderService>()
        val connection = object : ServiceConnection {
            override fun onServiceConnected(name: ComponentName, binder: IBinder) {
                service.complete(IWallpaperProviderService.Stub.asInterface(binder))
            }

            override fun onServiceDisconnected(name: ComponentName) {
                service.completeExceptionally(IOException("Aerial Views disconnected"))
            }

            override fun onNullBinding(name: ComponentName) {
                service.completeExceptionally(IOException("Aerial Views returned null binding"))
            }
        }
        val intent = Intent("tv.projectivy.plugin.WALLPAPER_PROVIDER").setComponent(
            ComponentName(
                PACKAGE_NAME,
                "com.neilturner.aerialviews.services.projectivy.WallpaperProviderService",
            ),
        )
        if (!appContext.bindService(intent, connection, Context.BIND_AUTO_CREATE)) {
            throw IOException("Failed to bind Aerial Views WallpaperProviderService")
        }
        try {
            val provider = withTimeout(5_000) { service.await() }
            return withContext(Dispatchers.IO) {
                val list = provider.getWallpapers(Event.TimeElapsed).orEmpty().asSequence()
                    .filter { it.type == WallpaperType.VIDEO }
                    .map { Uri.parse(it.uri) }
                    .filter { it.scheme == "https" || it.scheme == "content" }
                    .distinct()
                    .toList()
                Log.i(TAG, "Aerial Views returned ${list.size} video URIs")
                list
            }
        } finally {
            runCatching { appContext.unbindService(connection) }
        }
    }

    companion object {
        const val PACKAGE_NAME = "com.neilturner.aerialviews"
        private const val TAG = "ZLauncher"
        private const val SAMPLE_W = 160
        private const val SAMPLE_H = 90
        private const val SAMPLE_INTERVAL_MS = 400L
        private const val MAX_COPY_FAILURES = 5
    }
}
