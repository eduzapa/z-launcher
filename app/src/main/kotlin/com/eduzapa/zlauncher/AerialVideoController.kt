package com.eduzapa.zlauncher

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.graphics.SurfaceTexture
import android.net.Uri
import android.os.IBinder
import android.os.SystemClock
import android.util.Log
import android.view.Surface
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.VideoSize
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.ExoPlayer
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import tv.projectivy.plugin.wallpaperprovider.api.Event
import tv.projectivy.plugin.wallpaperprovider.api.IWallpaperProviderService
import tv.projectivy.plugin.wallpaperprovider.api.WallpaperType
import java.io.IOException

class AerialVideoController(
    context: Context,
    private val scope: CoroutineScope,
) {
    private val appContext = context.applicationContext
    private var output: Surface? = null
    private var texture: SurfaceTexture? = null
    private val pending = ArrayDeque<Uri>()

    private var player: ExoPlayer? = null
    private var currentUri: Uri? = null
    private var videoCache: AerialCache? = null
    private var resumePositionMs = 0L
    private var started = false
    private var resumed = false
    private var gridCovering = false
    private var rotateIntervalMin = 5

    private var catalogJob: Job? = null
    private var retryJob: Job? = null
    private var rotateJob: Job? = null

    // ExoPlayer owns the decoder, while the GL context keeps the last latched image.
    fun setOutput(next: SurfaceTexture?) {
        val surface = next?.let { Surface(it) }
        player?.setVideoSurface(surface)
        output?.release()
        texture?.release()
        output = surface
        texture = next
    }

    fun onStart() {
        started = true
        // Start the network request while Android restores the window and GL surface.
        if (!gridCovering && player == null) currentUri?.let { startPlayer(it) }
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
        val active = started && resumed && !gridCovering
        if (active && player?.playerError != null && retryJob?.isActive != true) {
            releasePlayer()
        }
        if (active && player == null && catalogJob?.isActive != true) {
            val uri = currentUri
            if (uri == null) loadNextAerial() else startPlayer(uri)
        }
        if (!active || rotateJob == null) scheduleRotation()
        player?.playWhenReady = active
    }

    fun onStop() {
        started = false
        resumed = false
        rotateJob?.cancel()
        rotateJob = null
        catalogJob?.cancel()
        catalogJob = null
        player?.let {
            if (currentUri != null && it.isCurrentMediaItemSeekable) {
                resumePositionMs = it.currentPosition.coerceAtLeast(0L)
            }
        }
        releasePlayer()
    }

    fun onDestroy() {
        onStop()
        setOutput(null)
    }

    fun discardVideoCache() {
        videoCache = null
    }

    fun clearCache() {
        resumePositionMs = 0L
        videoCache = null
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
        if (!started || !resumed || gridCovering || rotateIntervalMin <= 0) return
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
                .onFailure {
                    if (it is CancellationException) throw it
                    Log.w(TAG, "Aerial Views lookup failed: ${it.message}")
                }
                .getOrNull() ?: return@launch
            resumePositionMs = 0L
            videoCache = null
            currentUri = uri
            Log.i(TAG, "Playing Aerial Views video: $uri")
            if (started && resumed && !gridCovering) startPlayer(uri) else releasePlayer()
        }
    }

    @OptIn(UnstableApi::class)
    private fun startPlayer(uri: Uri) {
        releasePlayer()
        val prepareStart = SystemClock.elapsedRealtime()
        val builder = ExoPlayer.Builder(appContext)
        if (uri.scheme == "https") {
            val cache = videoCache ?: AerialCache(uri).also { videoCache = it }
            val http = DefaultHttpDataSource.Factory()
            builder.setMediaSourceFactory(DefaultMediaSourceFactory(DataSource.Factory {
                cache.wrap(http.createDataSource())
            }))
        }
        val exo = builder
            .setLoadControl(
                DefaultLoadControl.Builder()
                    .setBufferDurationsMs(1_000, 2_000, 250, 500)
                    .setTargetBufferBytes(4 * 1024 * 1024)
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
                Log.i(TAG, "Aerial first frame in ${SystemClock.elapsedRealtime() - prepareStart} ms")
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
                videoCache = null
                Log.w(TAG, "Aerial playback error: ${error.errorCodeName}", error)
                retryJob?.cancel()
                retryJob = scope.launch {
                    delay(4_000)
                    if (player === exo && started && resumed && !gridCovering) loadNextAerial()
                }
            }
        })
        exo.setVideoSurface(output)
        exo.setMediaItem(MediaItem.fromUri(uri), resumePositionMs)
        exo.playWhenReady = resumed && !gridCovering
        exo.prepare()
    }

    private fun releasePlayer() {
        retryJob?.cancel()
        retryJob = null
        val current = player ?: return
        player = null
        runCatching { current.release() }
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
    }
}
