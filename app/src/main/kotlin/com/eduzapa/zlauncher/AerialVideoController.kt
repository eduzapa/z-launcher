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
    private val onExternalRenderingChanged: (Boolean) -> Unit = {},
    private val onClipStarting: () -> Unit = {},
) {
    private val appContext = context.applicationContext
    private var output: Surface? = null
    private var texture: SurfaceTexture? = null
    private var externalSurface: Surface? = null
    private var externalSurfaceMode = false
    private val pending = ArrayDeque<Uri>()
    private var lastProviderUris: Set<Uri> = emptySet()
    private var needsProviderRefresh = false

    private var player: ExoPlayer? = null
    private var currentUri: Uri? = null
    private var videoCache: AerialCache? = null
    private var resumePositionMs = 0L
    private var started = false
    private var resumed = false
    private var gridCovering = false
    private var videoPausedForGrid = false
    private var externalRendering = false
    private var playerRenderedFirstFrame = false
    private var resumeHoldActive = false
    private var resumeHoldJob: Job? = null
    private var gridPauseJob: Job? = null
    private var rotateIntervalMin = 5

    private var catalogJob: Job? = null
    private var refreshJob: Job? = null
    private var retryJob: Job? = null
    private var rotateJob: Job? = null

    // ExoPlayer owns the decoder, while the GL context keeps the last latched image.
    fun setSurfaceTextureOutput(next: SurfaceTexture?) {
        externalSurfaceMode = false
        externalSurface = null
        setExternalRendering(false)
        val surface = next?.let { Surface(it) }
        player?.setVideoSurface(surface)
        output?.release()
        texture?.release()
        output = surface
        texture = next
    }

    fun setExternalSurfaceMode(enabled: Boolean) {
        externalSurfaceMode = enabled
        if (!enabled) {
            clearResumePlaybackHold()
            externalSurface = null
            setExternalRendering(false)
        }
    }

    // `surface` is owned externally by HardwareBufferVideoSurface; never release it here.
    fun setExternalSurfaceOutput(surface: Surface?, hasResumeSnapshot: Boolean = false) {
        val changed = externalSurface !== surface
        externalSurface = surface
        output?.release()
        texture?.release()
        output = null
        texture = null
        if (surface != null) {
            if (hasResumeSnapshot && externalSurfaceMode) {
                setExternalRendering(true)
            }
            val existing = player
            if (existing != null) {
                existing.setVideoSurface(surface)
            } else if (started && !videoPausedForGrid && catalogJob?.isActive != true) {
                if (hasResumeSnapshot && externalSurfaceMode && currentUri != null) {
                    armResumePlaybackHold()
                }
                if (resumed) {
                    syncPlayback()
                } else {
                    currentUri?.let { startPlayer(it) }
                }
            }
        } else {
            player?.clearVideoSurface()
            if (changed || externalRendering) {
                setExternalRendering(false)
            }
        }
    }

    fun notifyExternalFramePresented() {
        if (externalSurfaceMode && externalSurface != null && player != null) {
            setExternalRendering(true)
        }
    }

    fun clearOutput() {
        externalSurface = null
        setExternalRendering(false)
        player?.clearVideoSurface()
        output?.release()
        texture?.release()
        output = null
        texture = null
    }

    fun onStart() {
        started = true
        gridPauseJob?.cancel()
        gridPauseJob = null
        videoPausedForGrid = gridCovering
        // Start the network request while Android restores the window and GL surface.
        if (!videoPausedForGrid && player == null && canStartPlayer(externalSurfaceMode, externalSurface != null)) {
            currentUri?.let { startPlayer(it) }
        }
    }

    fun onResume() {
        resumed = true
        gridPauseJob?.cancel()
        gridPauseJob = null
        videoPausedForGrid = gridCovering
        syncPlayback()
        refreshProviderIfChanged()
    }

    fun onPause() {
        resumed = false
        clearResumePlaybackHold()
        gridPauseJob?.cancel()
        gridPauseJob = null
        refreshJob?.cancel()
        refreshJob = null
        if (currentUri != null || lastProviderUris.isNotEmpty()) {
            needsProviderRefresh = true
        }
        syncPlayback()
    }

    fun setGridCovering(covered: Boolean) {
        if (gridCovering == covered) return
        gridCovering = covered
        gridPauseJob?.cancel()
        gridPauseJob = null
        if (!started || !resumed) {
            videoPausedForGrid = covered
            syncPlayback()
            return
        }
        if (covered) {
            // Let the Dock -> Grid blur transition complete smoothly before pausing HEVC decode,
            // and avoid codec thrashing on quick Dock <-> Grid bounces.
            gridPauseJob = scope.launch {
                delay(450L)
                if (gridCovering && started && resumed) {
                    videoPausedForGrid = true
                    syncPlayback()
                }
            }
        } else if (videoPausedForGrid) {
            // Post resume slightly off dispatchKeyEvent so the first Grid -> Dock frames submit
            // without waiting on ExoPlayer / MediaCodec buffer reallocation.
            gridPauseJob = scope.launch {
                delay(80L)
                if (!gridCovering && started && resumed) {
                    videoPausedForGrid = false
                    syncPlayback()
                }
            }
        }
    }

    private fun syncPlayback() {
        val active = started && resumed && !videoPausedForGrid
        if (active && player?.playerError != null && retryJob?.isActive != true) {
            releasePlayer()
        }
        if (active && player == null && catalogJob?.isActive != true) {
            val uri = currentUri
            if (uri == null) {
                loadNextAerial()
            } else if (canStartPlayer(externalSurfaceMode, externalSurface != null)) {
                startPlayer(uri)
            }
        }
        if (!active || rotateJob == null) scheduleRotation()
        player?.playWhenReady = shouldPlayNow(started, resumed, videoPausedForGrid, resumeHoldActive)
    }

    private fun clearResumePlaybackHold() {
        resumeHoldJob?.cancel()
        resumeHoldJob = null
        resumeHoldActive = false
    }

    private fun armResumePlaybackHold() {
        resumeHoldJob?.cancel()
        resumeHoldActive = true
        resumeHoldJob = scope.launch {
            delay(RESUME_PLAYBACK_HOLD_MS)
            resumeHoldActive = false
            resumeHoldJob = null
            syncPlayback()
        }
    }

    fun onStop() {
        started = false
        resumed = false
        clearResumePlaybackHold()
        gridPauseJob?.cancel()
        gridPauseJob = null
        refreshJob?.cancel()
        refreshJob = null
        videoPausedForGrid = gridCovering
        rotateJob?.cancel()
        rotateJob = null
        catalogJob?.cancel()
        catalogJob = null
        player?.let {
            if (shouldSaveResumePosition(currentUri != null, playerRenderedFirstFrame, it.isCurrentMediaItemSeekable)) {
                resumePositionMs = it.currentPosition.coerceAtLeast(0L)
            }
            Log.i(
                TAG,
                "Stopped Aerial player (savedResumeMs=$resumePositionMs, pos=${it.currentPosition}, seekable=${it.isCurrentMediaItemSeekable}, firstFrame=$playerRenderedFirstFrame)",
            )
        }
        releasePlayer()
    }

    fun onDestroy() {
        onStop()
        clearOutput()
    }

    fun discardVideoCache() {
        videoCache = null
    }

    fun clearCache() {
        clearResumePlaybackHold()
        refreshJob?.cancel()
        refreshJob = null
        resumePositionMs = 0L
        videoCache = null
        currentUri = null
        lastProviderUris = emptySet()
        needsProviderRefresh = false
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
        if (!started || !resumed || videoPausedForGrid || rotateIntervalMin <= 0) return
        val intervalMs = rotateIntervalMin * 60_000L
        rotateJob = scope.launch {
            while (isActive && started) {
                delay(intervalMs)
                if (started && resumed && !videoPausedForGrid) {
                    loadNextAerial()
                }
            }
        }
    }

    private fun loadNextAerial() {
        refreshJob?.cancel()
        refreshJob = null
        catalogJob?.cancel()
        catalogJob = scope.launch {
            val uri = runCatching { nextAerialUri(currentUri) }
                .onFailure {
                    if (it is CancellationException) throw it
                    Log.w(TAG, "Aerial Views lookup failed: ${it.message}")
                }
                .getOrNull() ?: return@launch
            clearResumePlaybackHold()
            resumePositionMs = 0L
            videoCache = null
            currentUri = uri
            Log.i(TAG, "Playing Aerial Views video: $uri")
            if (started && resumed && !videoPausedForGrid && canStartPlayer(externalSurfaceMode, externalSurface != null)) {
                startPlayer(uri)
            } else {
                releasePlayer()
            }
        }
    }

    @OptIn(UnstableApi::class)
    private fun startPlayer(uri: Uri) {
        val keepExternal = shouldKeepExternalRenderingOnClipSwitch(
            externalSurfaceMode = externalSurfaceMode,
            hasExternalSurface = externalSurface != null,
            externalRendering = externalRendering,
        )
        releasePlayer(keepExternalRendering = keepExternal)
        onClipStarting()
        playerRenderedFirstFrame = false
        val requestedStartPositionMs = resumePositionMs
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
                playerRenderedFirstFrame = true
                Log.i(
                    TAG,
                    "Aerial first frame in ${SystemClock.elapsedRealtime() - prepareStart} ms (pos=${exo.currentPosition} ms, target=$requestedStartPositionMs ms)",
                )
                if (!externalSurfaceMode && externalSurface != null) {
                    setExternalRendering(true)
                }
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
                setExternalRendering(false)
                Log.w(TAG, "Aerial playback error: ${error.errorCodeName}", error)
                retryJob?.cancel()
                retryJob = scope.launch {
                    delay(4_000)
                    if (player === exo && started && resumed && !videoPausedForGrid) loadNextAerial()
                }
            }
        })
        val ext = externalSurface
        if (ext != null) {
            exo.setVideoSurface(ext)
        } else {
            exo.setVideoSurface(output)
        }
        exo.setMediaItem(MediaItem.fromUri(uri), requestedStartPositionMs)
        exo.playWhenReady = shouldPlayNow(started, resumed, videoPausedForGrid, resumeHoldActive)
        exo.prepare()
    }

    private fun releasePlayer(keepExternalRendering: Boolean = false) {
        retryJob?.cancel()
        retryJob = null
        playerRenderedFirstFrame = false
        val current = player ?: run {
            if (!keepExternalRendering) {
                setExternalRendering(false)
            }
            return
        }
        player = null
        runCatching { current.release() }
        if (!keepExternalRendering) {
            setExternalRendering(false)
        }
    }

    private fun setExternalRendering(rendering: Boolean) {
        if (externalRendering == rendering) return
        externalRendering = rendering
        onExternalRenderingChanged(rendering)
    }

    private suspend fun nextAerialUri(current: Uri?): Uri {
        if (pending.isEmpty() || needsProviderRefresh) {
            needsProviderRefresh = false
            val videos = queryAerialViews()
            lastProviderUris = videos.toSet()
            pending.clear()
            val shuffled = videos.shuffled()
            pending.addAll(shuffled.filterNot { it == current })
            if (pending.isEmpty()) pending.addAll(shuffled)
        }
        return pending.removeFirstOrNull() ?: throw IOException("Aerial Views returned no playable videos")
    }

    private fun refreshProviderIfChanged() {
        if (!needsProviderRefresh || !started || !resumed || catalogJob?.isActive == true || refreshJob?.isActive == true) {
            return
        }
        needsProviderRefresh = false
        refreshJob = scope.launch {
            val videos = runCatching { queryAerialViews() }
                .onFailure {
                    if (it is CancellationException) throw it
                    needsProviderRefresh = true
                    Log.w(TAG, "Aerial Views refresh failed: ${it.message}")
                }
                .getOrNull() ?: return@launch
            when (val update = reconcilePlaylist(currentUri, lastProviderUris, videos.shuffled())) {
                PlaylistUpdate.Unchanged -> Unit
                is PlaylistUpdate.QueueOnly -> {
                    lastProviderUris = videos.toSet()
                    pending.clear()
                    pending.addAll(update.upcoming)
                    Log.i(TAG, "Aerial Views sources changed (${videos.size} videos); updated upcoming queue")
                }
                is PlaylistUpdate.SwitchVideo -> {
                    lastProviderUris = videos.toSet()
                    pending.clear()
                    pending.addAll(update.upcoming)
                    clearResumePlaybackHold()
                    resumePositionMs = 0L
                    videoCache = null
                    currentUri = update.next
                    Log.i(TAG, "Aerial Views sources changed (${videos.size} videos); switching to: ${update.next}")
                    if (started && resumed && !videoPausedForGrid && canStartPlayer(externalSurfaceMode, externalSurface != null)) {
                        startPlayer(update.next)
                    } else {
                        releasePlayer()
                    }
                }
            }
        }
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
        private const val RESUME_PLAYBACK_HOLD_MS = 450L

        internal sealed interface PlaylistUpdate<out T> {
            data object Unchanged : PlaylistUpdate<Nothing>
            data class QueueOnly<T>(val upcoming: List<T>) : PlaylistUpdate<T>
            data class SwitchVideo<T>(val next: T, val upcoming: List<T>) : PlaylistUpdate<T>
        }

        internal fun canStartPlayer(
            externalSurfaceMode: Boolean,
            hasExternalSurface: Boolean,
        ): Boolean = !externalSurfaceMode || hasExternalSurface

        internal fun shouldSaveResumePosition(
            hasCurrentUri: Boolean,
            renderedFirstFrame: Boolean,
            isSeekable: Boolean,
        ): Boolean = hasCurrentUri && renderedFirstFrame && isSeekable

        internal fun shouldPlayNow(
            started: Boolean,
            resumed: Boolean,
            pausedForGrid: Boolean,
            resumeHoldActive: Boolean,
        ): Boolean = started && resumed && !pausedForGrid && !resumeHoldActive

        internal fun shouldKeepExternalRenderingOnClipSwitch(
            externalSurfaceMode: Boolean,
            hasExternalSurface: Boolean,
            externalRendering: Boolean,
        ): Boolean = externalSurfaceMode && hasExternalSurface && externalRendering

        internal fun <T> reconcilePlaylist(
            current: T?,
            previousCatalog: Set<T>,
            freshShuffled: List<T>,
        ): PlaylistUpdate<T> {
            if (freshShuffled.isEmpty()) return PlaylistUpdate.Unchanged
            val newCatalog = freshShuffled.toSet()
            if (newCatalog == previousCatalog) return PlaylistUpdate.Unchanged
            if (current != null && current in newCatalog) {
                val upcoming = freshShuffled.filterNot { it == current }.ifEmpty { freshShuffled }
                return PlaylistUpdate.QueueOnly(upcoming)
            }
            val next = freshShuffled.first()
            val upcoming = freshShuffled.drop(1).ifEmpty { listOf(next) }
            return PlaylistUpdate.SwitchVideo(next, upcoming)
        }
    }
}
