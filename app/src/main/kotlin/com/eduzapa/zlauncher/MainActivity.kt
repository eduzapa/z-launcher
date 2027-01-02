package com.eduzapa.zlauncher

import android.app.Activity
import android.app.Dialog
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.SurfaceTexture
import android.graphics.PixelFormat
import android.opengl.GLES20
import android.opengl.GLES11Ext
import android.opengl.GLSurfaceView
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.text.format.DateFormat
import android.util.Log
import android.view.Choreographer
import android.view.Display
import android.view.KeyEvent
import android.view.Surface
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import kotlin.math.roundToInt
import javax.microedition.khronos.egl.EGLConfig
import javax.microedition.khronos.opengles.GL10

class MainActivity : Activity() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    private var nativeHandle: Long = 0L
    private lateinit var rootView: FrameLayout
    private var videoSurfaceView: SurfaceView? = null
    private var video4kSurface: HardwareBufferVideoSurface? = null
    private var glSurfaceView: GLSurfaceView? = null
    private var fallbackView: FallbackLauncherView? = null
    private var restrictedDialog: Dialog? = null
    private val fallbackActive = AtomicBoolean(false)
    @Volatile private var legacyGpu: Boolean = false
    @Volatile private var translucentEglSupported: Boolean = false
    @Volatile private var hardwareBufferBackdropSupported: Boolean = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU
    @Volatile private var displayPhysicalW: Int = 0
    @Volatile private var displayPhysicalH: Int = 0
    @Volatile private var surfaceMaxTex: Int = 2048
    private var attachedNative4kSurface: Boolean = false
    private var hasCreatedGlSurfaceOnce: Boolean = false
    private var lastClockTime: String = ""
    private var lastClockDate: String = ""
    private lateinit var prefs: StatePrefs
    private lateinit var appCatalog: AppCatalog
    private lateinit var sounds: SoundEngine
    private lateinit var aerialController: AerialVideoController
    private lateinit var staticController: StaticWallpaperController
    private lateinit var updateManager: UpdateManager

    private var glowMode: Int = 0
    private var soundsEnabled: Boolean = true
    private var aerialIntervalMin: Int = 5
    private var screensaverDelaySec: Int = 30
    @Volatile private var videoRenderMode: Int = StatePrefs.VIDEO_MODE_STANDARD
    @Volatile private var wallpaperSource: Int = StatePrefs.WALLPAPER_AERIAL
    @Volatile private var aerialInstalled: Boolean = false
    private var staticPackCount: Int = 1
    private var activityStarted: Boolean = false
    private var activityResumed: Boolean = false
    @Volatile private var glPaused: Boolean = true
    private val mainHandler = Handler(Looper.getMainLooper())
    private var choreographer: Choreographer? = null
    private val frameScheduled = AtomicBoolean(false)
    private val keepAnimating = AtomicBoolean(true)
    private val redrawPending = AtomicBoolean(true)
    private val animEpoch = AtomicLong(0L)
    private val videoFramePending = AtomicBoolean(false)
    private val pendingFrameTimeNs = AtomicLong(0L)
    private val frameCallback = object : Choreographer.FrameCallback {
        override fun doFrame(frameTimeNanos: Long) {
            if (glPaused || fallbackActive.get() || isDestroyed) {
                frameScheduled.set(false)
                return
            }
            val gl = glSurfaceView ?: run {
                frameScheduled.set(false)
                return
            }
            val animating = keepAnimating.get()
            val hasVideo = videoFramePending.get()
            val needsSingle = redrawPending.getAndSet(false)
            if (!animating && !hasVideo && !needsSingle) {
                frameScheduled.set(false)
                if (keepAnimating.get() || videoFramePending.get() || redrawPending.get()) {
                    scheduleFrame()
                }
                return
            }
            pendingFrameTimeNs.set(frameTimeNanos)
            gl.requestRender()
            if (animating) {
                val ch = choreographer
                if (ch != null) {
                    ch.postFrameCallback(this)
                    return
                }
            }
            frameScheduled.set(false)
            if (keepAnimating.get() || videoFramePending.get() || redrawPending.get()) {
                scheduleFrame()
            }
        }
    }
    private val postChoreographerRunnable = Runnable {
        val ch = choreographer
        if (ch == null || glPaused || fallbackActive.get() || isDestroyed) {
            frameScheduled.set(false)
            return@Runnable
        }
        ch.postFrameCallback(frameCallback)
    }
    private val idleWakeRunnable = Runnable {
        requestAnimatedFrames()
    }

    private var clockJob: Job? = null
    private var appLoadJob: Job? = null
    private var artUploadJob: Job? = null
    @Volatile private var latestApps: List<AppEntry> = emptyList()
    private var receiverRegistered = false
    private var roleRequestStartMs: Long = 0L
    private var preferredRefreshHz: Float = 60f
    private var lastDisplayLogKey: String = ""

    private val packageReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val pkg = intent.data?.schemeSpecificPart
            pkg?.let(appCatalog::forget)
            if (pkg == null || pkg == AerialVideoController.PACKAGE_NAME) {
                refreshAerialInstalled(syncPlayback = true)
            }
            refreshApps()
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        choreographer = Choreographer.getInstance()

        prefs = StatePrefs(applicationContext)
        glowMode = prefs.loadGlowMode()
        soundsEnabled = prefs.loadSoundsEnabled()
        aerialIntervalMin = prefs.loadAerialIntervalMin()
        screensaverDelaySec = prefs.loadScreensaverDelaySec()
        videoRenderMode = prefs.loadVideoRenderMode()
        wallpaperSource = prefs.loadWallpaperSource()

        appCatalog = AppCatalog(applicationContext, prefs)
        aerialInstalled = appCatalog.isAerialViewsInstalled()
        sounds = SoundEngine(applicationContext).apply {
            enabled = soundsEnabled
        }
        nativeHandle = NativeBridge.nativeCreate()
        NativeBridge.nativeSetPrefs(
            nativeHandle,
            glowMode,
            soundsEnabled,
            aerialIntervalMin,
            screensaverDelaySec,
        )
        NativeBridge.nativeSetAerialInstalled(nativeHandle, aerialInstalled)

        rootView = FrameLayout(this)

        aerialController = AerialVideoController(
            context = this,
            scope = scope,
            onExternalRenderingChanged = { rendering ->
                if (nativeHandle != 0L && !fallbackActive.get()) {
                    NativeBridge.nativeSetExternalVideoRendering(nativeHandle, rendering)
                    requestAnimatedFrames()
                }
            },
            onClipStarting = {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    video4kSurface?.resetForNewClip()
                }
            },
        ).apply {
            setRotationIntervalMin(aerialIntervalMin)
        }

        staticController = StaticWallpaperController(
            context = this,
            prefs = prefs,
            scope = scope,
            onSubmitWallpaper = { rgba, w, h, crossfade ->
                if (nativeHandle != 0L) {
                    NativeBridge.nativeSubmitStaticWallpaper(nativeHandle, rgba, w, h, crossfade)
                    requestAnimatedFrames()
                }
            },
            onStatusChanged = { status, packCount ->
                staticPackCount = packCount
                if (nativeHandle != 0L && wallpaperSource == StatePrefs.WALLPAPER_STATIC) {
                    NativeBridge.nativeSetWallpaperMode(nativeHandle, wallpaperSource, status, staticPackCount)
                    requestSingleFrame()
                }
            },
        ).apply {
            setRotationIntervalMin(aerialIntervalMin)
        }
        staticPackCount = staticController.getCachedPackCount()
        NativeBridge.nativeSetWallpaperMode(
            nativeHandle,
            wallpaperSource,
            initialWallpaperStatus(),
            staticPackCount,
        )
        NativeBridge.nativeSetOnboardingActive(nativeHandle, !prefs.isOnboardingCompleted())

        loadStaticAssetsIntoEngine()
        pushClockText()

        applyMaxRefreshRate()
        val glCaps = GlCompat.probeCapabilities(this)
        translucentEglSupported = glCaps.translucentAvailable
        val effectiveMode = effectiveVideoRenderMode()
        NativeBridge.nativeSetVideoRenderMode(nativeHandle, effectiveMode, native4kSupported())

        if (glCaps.es2Available) {
            runCatching {
                attachRenderSurfaces(useNative4k = effectiveMode == StatePrefs.VIDEO_MODE_NATIVE_4K)
            }.onFailure {
                Log.e(TAG, "Failed to initialize render surfaces", it)
                enterFallbackMode("GLSurfaceView init threw: ${it.message}")
            }
        } else {
            enterFallbackMode("OpenGL ES 2.0/EGL pre-flight failed")
        }
        setContentView(rootView)
        pushDeviceStatus()

        registerPackageReceiver()
        refreshApps()

        updateManager = UpdateManager(
            activity = this,
            scope = scope,
            onStateChanged = { state, version, subtitle, progress ->
                if (nativeHandle != 0L) {
                    NativeBridge.nativeSetUpdateStatus(nativeHandle, state, version, subtitle, progress)
                    requestAnimatedFrames()
                }
            },
        )
        NativeBridge.nativeSetAppVersion(nativeHandle, updateManager.currentVersionName)
        updateManager.start()
    }

    private fun requestAnimatedFrames() {
        animEpoch.incrementAndGet()
        keepAnimating.set(true)
        redrawPending.set(true)
        scheduleFrame()
    }

    private fun requestSingleFrame() {
        redrawPending.set(true)
        scheduleFrame()
    }

    private fun scheduleFrame() {
        if (glPaused || fallbackActive.get() || isDestroyed) return
        if (!frameScheduled.compareAndSet(false, true)) return
        if (Looper.myLooper() == Looper.getMainLooper()) {
            postChoreographerRunnable.run()
        } else {
            mainHandler.post(postChoreographerRunnable)
        }
    }

    private fun cancelScheduledFrame() {
        mainHandler.removeCallbacks(postChoreographerRunnable)
        choreographer?.removeFrameCallback(frameCallback)
        frameScheduled.set(false)
    }

    private fun rescheduleIdleWake() {
        mainHandler.removeCallbacks(idleWakeRunnable)
        if (activityResumed && !fallbackActive.get() && !isDestroyed && screensaverDelaySec > 0) {
            mainHandler.postDelayed(idleWakeRunnable, screensaverDelaySec * 1000L + 150L)
        }
    }

    private fun native4kSupported(): Boolean =
        VideoRenderModePolicy.supportsNative4k(
            apiLevel = Build.VERSION.SDK_INT,
            physicalWidth = displayPhysicalW,
            physicalHeight = displayPhysicalH,
            translucentEglAvailable = translucentEglSupported,
            hardwareBufferBackdropSupported = hardwareBufferBackdropSupported,
            isLegacyGpu = legacyGpu,
        )

    private fun effectiveVideoRenderMode(): Int =
        VideoRenderModePolicy.resolveEffectiveMode(videoRenderMode, native4kSupported())

    private fun shouldShowVideoSurface(): Boolean =
        effectiveVideoRenderMode() == StatePrefs.VIDEO_MODE_NATIVE_4K &&
            wallpaperSource == StatePrefs.WALLPAPER_AERIAL &&
            aerialInstalled

    private fun attachRenderSurfaces(useNative4k: Boolean) {
        val matchParent = FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.MATCH_PARENT,
        )
        val useZeroCopy4k = useNative4k && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU
        attachedNative4kSurface = useZeroCopy4k
        aerialController.setExternalSurfaceMode(useZeroCopy4k)
        if (useZeroCopy4k && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val showVideo = shouldShowVideoSurface()
            val sv = SurfaceView(this).apply {
                holder.setFormat(PixelFormat.TRANSLUCENT)
                visibility = if (showVideo) View.VISIBLE else View.GONE
            }
            videoSurfaceView = sv
            rootView.addView(sv, 0, matchParent)
            val surface4k = HardwareBufferVideoSurface(
                surfaceView = sv,
                isBackdropSamplingAllowed = {
                    nativeHandle != 0L &&
                        !fallbackActive.get() &&
                        NativeBridge.nativeNeedsBackdropSample(nativeHandle)
                },
                onInputSurfaceChanged = { inputSurface, hasResumeSnapshot ->
                    if (!fallbackActive.get()) {
                        val show = shouldShowVideoSurface()
                        aerialController.setExternalSurfaceOutput(
                            if (show) inputSurface else null,
                            hasResumeSnapshot = show && hasResumeSnapshot,
                        )
                    }
                },
                onBackdropFrameReady = {
                    if (!fallbackActive.get()) {
                        videoFramePending.set(true)
                        scheduleFrame()
                    }
                },
                onFirstFramePresented = {
                    if (!fallbackActive.get()) {
                        aerialController.notifyExternalFramePresented()
                    }
                },
            )
            video4kSurface = surface4k
            aerialController.setExternalSurfaceOutput(
                if (showVideo) surface4k.currentInputSurface() else null,
            )
        } else {
            video4kSurface = null
            videoSurfaceView = null
        }
        val gl = createGlSurfaceView(useExternalVideoSurface = useZeroCopy4k)
        glSurfaceView = gl
        rootView.addView(
            gl,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            ),
        )
    }

    private fun syncVideoSurfaceVisibility() {
        val sv = videoSurfaceView ?: return
        val show = shouldShowVideoSurface()
        sv.visibility = if (show) View.VISIBLE else View.GONE
        val inputSurface = if (show && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            video4kSurface?.currentInputSurface()
        } else {
            null
        }
        aerialController.setExternalSurfaceOutput(inputSurface)
    }

    private fun releaseVideo4kSurface() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            video4kSurface?.release()
        }
        video4kSurface = null
        videoSurfaceView?.let { rootView.removeView(it) }
        videoSurfaceView = null
    }

    private fun setVideoRenderMode(targetMode: Int, persist: Boolean) {
        val normalized = VideoRenderModePolicy.normalizeMode(targetMode)
        if (persist) {
            prefs.saveVideoRenderMode(normalized)
        }
        videoRenderMode = normalized
        val supported = native4kSupported()
        val effective = VideoRenderModePolicy.resolveEffectiveMode(videoRenderMode, supported)
        if (nativeHandle != 0L) {
            NativeBridge.nativeSetVideoRenderMode(nativeHandle, effective, supported)
        }
        val wantNative4k = effective == StatePrefs.VIDEO_MODE_NATIVE_4K
        if (!fallbackActive.get() && attachedNative4kSurface != wantNative4k) {
            rebuildRenderSurfaces()
        } else {
            syncVideoSurfaceVisibility()
            requestAnimatedFrames()
        }
    }

    private fun rebuildRenderSurfaces() {
        if (fallbackActive.get() || isDestroyed || isFinishing || nativeHandle == 0L) return
        val supported = native4kSupported()
        val effective = VideoRenderModePolicy.resolveEffectiveMode(videoRenderMode, supported)
        val wantNative4k = effective == StatePrefs.VIDEO_MODE_NATIVE_4K
        Log.i(TAG, "Rebuilding render surfaces for video mode=$effective (native4k=$wantNative4k)")

        glPaused = true
        cancelScheduledFrame()
        val oldGl = glSurfaceView
        glSurfaceView = null
        oldGl?.let { gl ->
            runCatching { gl.onPause() }
            rootView.removeView(gl)
        }
        aerialController.onStop()
        aerialController.clearOutput()
        releaseVideo4kSurface()

        NativeBridge.nativeSetVideoRenderMode(nativeHandle, effective, supported)
        runCatching {
            attachRenderSurfaces(useNative4k = wantNative4k)
        }.onFailure {
            Log.e(TAG, "Failed to rebuild render surfaces", it)
            enterFallbackMode("Rebuild render surfaces threw: ${it.message}")
            return
        }

        if (activityResumed) {
            glPaused = false
            glSurfaceView?.onResume()
        }
        if (activityStarted && wallpaperSource == StatePrefs.WALLPAPER_AERIAL && aerialInstalled) {
            aerialController.setGridCovering(!NativeBridge.nativeIsVideoActive(nativeHandle))
            aerialController.onStart()
            if (activityResumed) {
                aerialController.onResume()
            }
        }
        requestAnimatedFrames()
    }

    private fun createGlSurfaceView(useExternalVideoSurface: Boolean): GLSurfaceView = GLSurfaceView(this).apply {
        val selfView = this
        setEGLContextClientVersion(2)
        setEGLConfigChooser(ResilientEglConfigChooser(requireAlpha = useExternalVideoSurface))
        preserveEGLContextOnPause = true
        if (useExternalVideoSurface) {
            holder.setFormat(PixelFormat.TRANSLUCENT)
            setZOrderMediaOverlay(true)
        } else {
            holder.setFormat(PixelFormat.OPAQUE)
        }
        setRenderer(object : GLSurfaceView.Renderer {
            private var decoder: SurfaceTexture? = null
            private val matrix = FloatArray(16)
            private val textureId = IntArray(1)

            private fun createDecoderSurface() {
                GLES20.glGenTextures(1, textureId, 0)
                val target = GLES11Ext.GL_TEXTURE_EXTERNAL_OES
                GLES20.glBindTexture(target, textureId[0])
                GLES20.glTexParameteri(target, GLES20.GL_TEXTURE_MIN_FILTER, GLES20.GL_LINEAR)
                GLES20.glTexParameteri(target, GLES20.GL_TEXTURE_MAG_FILTER, GLES20.GL_LINEAR)
                GLES20.glTexParameteri(target, GLES20.GL_TEXTURE_WRAP_S, GLES20.GL_CLAMP_TO_EDGE)
                GLES20.glTexParameteri(target, GLES20.GL_TEXTURE_WRAP_T, GLES20.GL_CLAMP_TO_EDGE)
                val next = SurfaceTexture(textureId[0])
                next.setOnFrameAvailableListener {
                    if (glSurfaceView === selfView) {
                        videoFramePending.set(true)
                        scheduleFrame()
                    }
                }
                decoder = next
                runOnUiThread {
                    if (isDestroyed || fallbackActive.get() || glSurfaceView !== selfView) {
                        next.release()
                    } else {
                        aerialController.setSurfaceTextureOutput(next)
                    }
                }
            }

            override fun onSurfaceCreated(gl: GL10?, config: EGLConfig?) {
                if (glSurfaceView !== selfView || fallbackActive.get() || nativeHandle == 0L) return
                decoder?.setOnFrameAvailableListener(null)
                decoder = null
                if (!useExternalVideoSurface) {
                    videoFramePending.set(false)
                }
                val ok = NativeBridge.nativeSurfaceCreated(nativeHandle)
                if (!ok) {
                    runOnUiThread { enterFallbackMode("nativeSurfaceCreated returned false") }
                    return
                }
                legacyGpu = NativeBridge.nativeIsLegacyGpu(nativeHandle)
                surfaceMaxTex = NativeBridge.nativeGetMaxTextureSize(nativeHandle).coerceAtLeast(512)
                hardwareBufferBackdropSupported = NativeBridge.nativeSupportsHardwareBufferBackdrop(nativeHandle)
                val supported = native4kSupported()
                val effective = effectiveVideoRenderMode()
                NativeBridge.nativeSetVideoRenderMode(nativeHandle, effective, supported)
                if (useExternalVideoSurface && !supported) {
                    runOnUiThread {
                        if (!fallbackActive.get() && !isDestroyed && !isFinishing) {
                            rebuildRenderSurfaces()
                        }
                    }
                    return
                }
                // Startup already schedules the wallpaper. Only EGL loss or surface rebuild invalidates it.
                val restoreWallpaper = hasCreatedGlSurfaceOnce
                hasCreatedGlSurfaceOnce = true
                reuploadCachedAssets(restoreWallpaper)
                requestAnimatedFrames()
            }

            override fun onSurfaceChanged(gl: GL10?, width: Int, height: Int) {
                if (glSurfaceView !== selfView || fallbackActive.get() || nativeHandle == 0L) return
                val capW = minOf(surfaceMaxTex, if (legacyGpu) 1920 else 3840)
                val capH = minOf(surfaceMaxTex, if (legacyGpu) 1080 else 2160)
                staticController.setSurfaceSize(width, height, capW, capH)
                NativeBridge.nativeSurfaceChanged(nativeHandle, width, height)
                runOnUiThread { applySurfaceFrameRate() }
                requestAnimatedFrames()
            }

            override fun onDrawFrame(gl: GL10?) {
                if (glSurfaceView !== selfView || fallbackActive.get() || nativeHandle == 0L) return
                val vsyncNs = pendingFrameTimeNs.getAndSet(0L).takeIf { it > 0L } ?: System.nanoTime()
                val epochBefore = animEpoch.get()
                if (useExternalVideoSurface) {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && videoFramePending.getAndSet(false)) {
                        video4kSurface?.consumePendingGlFrame { frame, forceImmediate ->
                            NativeBridge.nativeHardwareBufferBackdrop(
                                nativeHandle,
                                frame.hardwareBuffer,
                                frame.cropLeft,
                                frame.cropTop,
                                frame.cropRight,
                                frame.cropBottom,
                                frame.bufferWidth,
                                frame.bufferHeight,
                                vsyncNs,
                                forceImmediate,
                            )
                        }
                    }
                } else {
                    if (wallpaperSource == StatePrefs.WALLPAPER_AERIAL && aerialInstalled) {
                        if (decoder == null) createDecoderSurface()
                        if (videoFramePending.getAndSet(false)) {
                            val current = checkNotNull(decoder)
                            current.updateTexImage()
                            current.getTransformMatrix(matrix)
                            NativeBridge.nativeVideoFrame(nativeHandle, textureId[0], matrix, vsyncNs)
                        }
                    } else if (decoder != null) {
                        decoder?.setOnFrameAvailableListener(null)
                        decoder = null
                        videoFramePending.set(false)
                        GLES20.glDeleteTextures(1, textureId, 0)
                        runOnUiThread {
                            if (glSurfaceView === selfView) {
                                aerialController.setSurfaceTextureOutput(null)
                            }
                        }
                    }
                }
                val keepGoing = NativeBridge.nativeRenderFrame(nativeHandle, vsyncNs)
                if (keepGoing) {
                    keepAnimating.set(true)
                    scheduleFrame()
                } else if (animEpoch.get() == epochBefore) {
                    keepAnimating.set(false)
                }
                if (videoFramePending.get() || redrawPending.get()) {
                    scheduleFrame()
                }
            }
        })
        renderMode = GLSurfaceView.RENDERMODE_WHEN_DIRTY
    }

    private fun enterFallbackMode(reason: String) {
        if (!fallbackActive.compareAndSet(false, true)) return
        if (isDestroyed || isFinishing) return
        Log.w(TAG, "Entering native fallback launcher mode: $reason")
        glSurfaceView?.let { gl ->
            runCatching { gl.onPause() }
            rootView.removeView(gl)
        }
        glSurfaceView = null
        aerialController.onStop()
        aerialController.setExternalSurfaceMode(false)
        aerialController.clearOutput()
        releaseVideo4kSurface()
        val view = FallbackLauncherView(
            context = this,
            scope = scope,
            onLaunchApp = { pkg -> appCatalog.launch(pkg) },
            onAppInfo = { pkg -> appCatalog.openAppInfo(pkg) },
            onDefaultLauncher = {
                roleRequestStartMs = SystemClock.elapsedRealtime()
                appCatalog.openDefaultLauncherSettings(this, REQ_ROLE_HOME)
            },
            onAccessibility = { handleOpenAccessibility() },
            onSettings = { appCatalog.openAndroidSettings() },
        )
        fallbackView = view
        rootView.addView(
            view,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            ),
        )
        if (lastClockTime.isNotEmpty() || lastClockDate.isNotEmpty()) {
            view.updateClock(lastClockTime, lastClockDate)
        }
        if (latestApps.isNotEmpty()) {
            view.updateApps(latestApps)
        }
    }

    private fun initialWallpaperStatus(): String =
        if (wallpaperSource == StatePrefs.WALLPAPER_STATIC) {
            if (staticPackCount > 1) "Static Pack · $staticPackCount fotos" else "Static Pack"
        } else {
            "Aerial Views"
        }

    private fun loadStaticAssetsIntoEngine() {
        val med = assets.open("fonts/inter_medium.ttf").use { it.readBytes() }
        val semi = assets.open("fonts/inter_semibold.ttf").use { it.readBytes() }
        NativeBridge.nativeSetFonts(nativeHandle, med, semi)
        if (wallpaperSource == StatePrefs.WALLPAPER_AERIAL) {
            staticController.uploadBuiltInFallback()
        }
    }

    private fun refreshAerialInstalled(syncPlayback: Boolean = true) {
        val installed = appCatalog.isAerialViewsInstalled()
        val changed = installed != aerialInstalled
        aerialInstalled = installed
        if (nativeHandle != 0L) {
            NativeBridge.nativeSetAerialInstalled(nativeHandle, installed)
            requestAnimatedFrames()
        }
        if (changed && !installed && ::aerialController.isInitialized) {
            aerialController.clearCache()
        }
        if (syncPlayback && changed && wallpaperSource == StatePrefs.WALLPAPER_AERIAL && ::aerialController.isInitialized) {
            syncVideoSurfaceVisibility()
            if (installed) {
                if (activityStarted) {
                    aerialController.setGridCovering(!NativeBridge.nativeIsVideoActive(nativeHandle))
                    aerialController.onStart()
                    if (activityResumed) {
                        aerialController.onResume()
                    }
                }
            } else {
                aerialController.onStop()
                staticController.uploadBuiltInFallback()
            }
        }
    }

    private fun setWallpaperSource(targetSource: Int) {
        val clean = if (targetSource == StatePrefs.WALLPAPER_STATIC) {
            StatePrefs.WALLPAPER_STATIC
        } else {
            StatePrefs.WALLPAPER_AERIAL
        }
        if (clean == wallpaperSource) return
        wallpaperSource = clean
        prefs.saveWallpaperSource(wallpaperSource)
        if (wallpaperSource == StatePrefs.WALLPAPER_STATIC) {
            NativeBridge.nativeSetWallpaperMode(nativeHandle, wallpaperSource, initialWallpaperStatus(), staticPackCount)
            aerialController.onStop()
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                video4kSurface?.clearResumeSnapshot()
            }
            syncVideoSurfaceVisibility()
            aerialController.discardVideoCache()
            staticController.activate()
            if (activityResumed) {
                staticController.onResume()
            }
        } else {
            staticController.deactivate()
            refreshAerialInstalled(syncPlayback = false)
            NativeBridge.nativeSetWallpaperMode(nativeHandle, wallpaperSource, "Aerial Views", staticPackCount)
            syncVideoSurfaceVisibility()
            if (aerialInstalled) {
                aerialController.setGridCovering(!NativeBridge.nativeIsVideoActive(nativeHandle))
                aerialController.onStart()
                if (activityResumed) {
                    aerialController.onResume()
                }
            } else {
                aerialController.onStop()
                staticController.uploadBuiltInFallback()
            }
        }
        requestAnimatedFrames()
    }

    private fun reuploadCachedAssets(restoreWallpaper: Boolean) {
        scope.launch {
            if (restoreWallpaper) staticController.reuploadCurrent()
            val apps = latestApps
            if (apps.isNotEmpty()) {
                uploadAllTileArtAsync(apps)
            }
        }
    }

    private fun uploadAllTileArtAsync(apps: List<AppEntry>) {
        artUploadJob?.cancel()
        artUploadJob = scope.launch(Dispatchers.IO) {
            val dockOrder = prefs.loadDock().orEmpty()
            val dockRank = dockOrder.withIndex().associate { (i, pkg) -> pkg to i }
            val ordered = apps.sortedBy { dockRank[it.packageName] ?: Int.MAX_VALUE }

            val missing = ArrayList<AppEntry>()
            for (app in ordered) {
                if (!isActive || nativeHandle == 0L) return@launch
                val cached = appCatalog.getCachedArt(app.packageName)
                if (cached != null) {
                    NativeBridge.nativeSubmitTileImage(
                        nativeHandle,
                        cached.packageName,
                        cached.rgba,
                        cached.width,
                        cached.height,
                        cached.fill,
                        cached.accentArgb,
                    )
                    requestAnimatedFrames()
                } else {
                    missing.add(app)
                }
            }

            if (missing.isEmpty()) return@launch
            val packMap = appCatalog.loadProjectivyPackMap()
            for (app in missing) {
                if (!isActive || nativeHandle == 0L) return@launch
                val art = appCatalog.getOrLoadArt(app.packageName, packMap) ?: continue
                NativeBridge.nativeSubmitTileImage(
                    nativeHandle,
                    art.packageName,
                    art.rgba,
                    art.width,
                    art.height,
                    art.fill,
                    art.accentArgb,
                )
                requestAnimatedFrames()
            }
        }
    }

    private fun refreshApps() {
        appLoadJob?.cancel()
        appLoadJob = scope.launch {
            val split = withContext(Dispatchers.IO) { appCatalog.loadApps() }
            val allApps = split.dock + split.grid + split.hidden
            latestApps = allApps
            if (fallbackActive.get()) {
                fallbackView?.updateApps(split.dock + split.grid)
                return@launch
            }
            NativeBridge.nativeSetApps(
                nativeHandle,
                split.dock.map { it.packageName }.toTypedArray(),
                split.dock.map { it.label }.toTypedArray(),
                split.grid.map { it.packageName }.toTypedArray(),
                split.grid.map { it.label }.toTypedArray(),
                split.hidden.map { it.packageName }.toTypedArray(),
                split.hidden.map { it.label }.toTypedArray(),
            )
            requestAnimatedFrames()
            uploadAllTileArtAsync(allApps)
        }
    }

    private fun currentDisplayCompat(): Display? =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            display
        } else {
            @Suppress("DEPRECATION")
            windowManager?.defaultDisplay
        }

    private fun applyMaxRefreshRate(): Int {
        val curDisplay = currentDisplayCompat() ?: return preferredRefreshHz.roundToInt().coerceAtLeast(30)
        val activeMode = curDisplay.mode
        displayPhysicalW = activeMode.physicalWidth
        displayPhysicalH = activeMode.physicalHeight
        val modes = curDisplay.supportedModes
        val sameResModes = modes.filter {
            it.physicalWidth == activeMode.physicalWidth && it.physicalHeight == activeMode.physicalHeight
        }
        val maxMode = (if (sameResModes.isNotEmpty()) sameResModes else modes.toList())
            .maxByOrNull { it.refreshRate }
            ?: activeMode
        val bestMode = if (maxMode.refreshRate > activeMode.refreshRate + 1.0f) {
            maxMode
        } else {
            activeMode
        }

        val params = window.attributes
        val targetModeId = if (bestMode.modeId != activeMode.modeId) bestMode.modeId else 0
        val targetRefresh = if (bestMode.modeId != activeMode.modeId) bestMode.refreshRate else 0f
        if (params.preferredDisplayModeId != targetModeId || params.preferredRefreshRate != targetRefresh) {
            params.preferredDisplayModeId = targetModeId
            params.preferredRefreshRate = targetRefresh
            window.attributes = params
        }

        preferredRefreshHz = bestMode.refreshRate
        applySurfaceFrameRate()

        val modeSummary = modes.joinToString(", ") {
            "${it.physicalWidth}x${it.physicalHeight}@${String.format(Locale.US, "%.2f", it.refreshRate)}Hz"
        }
        val logKey = "${activeMode.modeId}:${bestMode.modeId}:$modeSummary"
        if (logKey != lastDisplayLogKey) {
            lastDisplayLogKey = logKey
            Log.i(
                TAG,
                "Display refresh: active=${String.format(Locale.US, "%.2f", activeMode.refreshRate)}Hz, " +
                    "preferred=${String.format(Locale.US, "%.2f", bestMode.refreshRate)}Hz, modes=[$modeSummary]",
            )
        }
        return bestMode.refreshRate.roundToInt().coerceAtLeast(30)
    }

    private fun applySurfaceFrameRate() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
        val surface = glSurfaceView?.holder?.surface
        if (surface == null || !surface.isValid) return
        runCatching {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                surface.setFrameRate(
                    preferredRefreshHz,
                    Surface.FRAME_RATE_COMPATIBILITY_DEFAULT,
                    Surface.CHANGE_FRAME_RATE_ONLY_IF_SEAMLESS,
                )
            } else {
                surface.setFrameRate(
                    preferredRefreshHz,
                    Surface.FRAME_RATE_COMPATIBILITY_DEFAULT,
                )
            }
        }.onFailure {
            Log.w(TAG, "setFrameRate failed", it)
        }
    }

    private fun handleOpenAccessibility() {
        pushDeviceStatus()
        if (appCatalog.accessibilityStatus() == NativeBridge.ACCESSIBILITY_RESTRICTED) {
            if (isFinishing || isDestroyed) return
            restrictedDialog?.dismiss()
            restrictedDialog = RestrictedAccessibilityDialog.show(
                activity = this,
                packageName = packageName,
                isSystemDefault = appCatalog.isSystemDefaultLauncher(),
                onOpenAppInfo = { appCatalog.openAppInfo(packageName) },
                onOpenAccessibility = { appCatalog.openAccessibilitySettings() },
                onDismissed = {
                    restrictedDialog = null
                    pushDeviceStatus()
                },
            )
        } else {
            appCatalog.openAccessibilitySettings()
        }
    }

    private fun pushDeviceStatus() {
        val hz = applyMaxRefreshRate()
        if (nativeHandle != 0L) {
            NativeBridge.nativeSetDeviceStatus(
                nativeHandle,
                appCatalog.isSystemDefaultLauncher(),
                appCatalog.accessibilityStatus(),
                hz,
            )
            requestAnimatedFrames()
        }
    }

    private fun persistOrganization() {
        val parts = NativeBridge.nativeExportState(nativeHandle)
        if (parts.size < 3) return
        val dock = parts[0].split('\n').filter { it.isNotEmpty() }
        val grid = parts[1].split('\n').filter { it.isNotEmpty() }
        val hidden = parts[2].split('\n').filter { it.isNotEmpty() }.toSet()
        prefs.saveState(dock, grid, hidden)
    }

    private fun pushClockText() {
        val now = Date()
        val locale = Locale.getDefault()
        val is24 = DateFormat.is24HourFormat(this)
        val timeFmt = SimpleDateFormat(if (is24) "HH:mm" else "h:mm", locale)
        val amPmFmt = if (is24) null else SimpleDateFormat("a", locale)
        val dateFmt = SimpleDateFormat(DateFormat.getBestDateTimePattern(locale, "EEEEMMMMd"), locale)
        val timeText = timeFmt.format(now)
        val amPmText = amPmFmt?.format(now).orEmpty()
        val dateText = dateFmt.format(now)
        lastClockTime = if (amPmText.isEmpty()) timeText else "$timeText $amPmText"
        lastClockDate = dateText
        fallbackView?.updateClock(lastClockTime, lastClockDate)
        if (nativeHandle != 0L && !fallbackActive.get()) {
            NativeBridge.nativeSetClockText(nativeHandle, timeText, amPmText, dateText)
            requestSingleFrame()
        }
    }

    private fun registerPackageReceiver() {
        val filter = IntentFilter().apply {
            addAction(Intent.ACTION_PACKAGE_ADDED)
            addAction(Intent.ACTION_PACKAGE_REMOVED)
            addAction(Intent.ACTION_PACKAGE_REPLACED)
            addDataScheme("package")
        }
        registerReceiver(packageReceiver, filter)
        receiverRegistered = true
    }

    override fun onStart() {
        super.onStart()
        activityStarted = true
        if (fallbackActive.get()) return
        refreshAerialInstalled(syncPlayback = false)
        if (wallpaperSource == StatePrefs.WALLPAPER_STATIC) {
            staticController.activate()
        } else if (aerialInstalled) {
            syncVideoSurfaceVisibility()
            aerialController.setGridCovering(!NativeBridge.nativeIsVideoActive(nativeHandle))
            aerialController.onStart()
        } else {
            syncVideoSurfaceVisibility()
            aerialController.onStop()
        }
    }

    override fun onResume() {
        super.onResume()
        activityResumed = true
        glPaused = false
        if (!fallbackActive.get()) {
            glSurfaceView?.onResume()
        }
        HomeAccessibilityService.markMainActivityShown(applicationContext)
        pushDeviceStatus()
        if (!fallbackActive.get()) {
            if (nativeHandle != 0L) {
                NativeBridge.nativeOnResume(nativeHandle)
            }
            refreshAerialInstalled(syncPlayback = true)
            if (wallpaperSource == StatePrefs.WALLPAPER_STATIC) {
                staticController.onResume()
            } else if (aerialInstalled) {
                aerialController.setGridCovering(!NativeBridge.nativeIsVideoActive(nativeHandle))
                aerialController.onResume()
            }
            requestAnimatedFrames()
            rescheduleIdleWake()
        }
        updateManager.onResume()
        clockJob?.cancel()
        clockJob = scope.launch {
            while (isActive) {
                pushClockText()
                val waitMs = 60_000L - (System.currentTimeMillis() % 60_000L)
                delay(waitMs.coerceAtLeast(1_000L))
            }
        }
    }

    override fun onPause() {
        activityResumed = false
        glPaused = true
        mainHandler.removeCallbacks(idleWakeRunnable)
        cancelScheduledFrame()
        clockJob?.cancel()
        clockJob = null
        staticController.onPause()
        aerialController.onPause()
        glSurfaceView?.onPause()
        super.onPause()
    }

    override fun onStop() {
        activityStarted = false
        if (wallpaperSource == StatePrefs.WALLPAPER_STATIC) staticController.onStop()
        aerialController.onStop()
        super.onStop()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        if (fallbackActive.get() || nativeHandle == 0L) return
        NativeBridge.nativeOnHomePressed(nativeHandle)
        if (wallpaperSource == StatePrefs.WALLPAPER_AERIAL && aerialInstalled) {
            aerialController.setGridCovering(!NativeBridge.nativeIsVideoActive(nativeHandle))
        }
        requestAnimatedFrames()
        rescheduleIdleWake()
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        if (fallbackActive.get() || nativeHandle == 0L) {
            return super.dispatchKeyEvent(event)
        }
        val isLongPress = event.action == KeyEvent.ACTION_DOWN &&
            (event.isLongPress || (event.repeatCount >= 1 && (event.eventTime - event.downTime) >= 400L))
        val code = NativeBridge.nativeOnKeyEvent(
            nativeHandle,
            event.keyCode,
            event.action,
            event.repeatCount,
            isLongPress,
        )
        if (code != NativeBridge.KEY_UNHANDLED) {
            requestAnimatedFrames()
            rescheduleIdleWake()
        }
        if (nativeHandle != 0L && wallpaperSource == StatePrefs.WALLPAPER_AERIAL && aerialInstalled) {
            aerialController.setGridCovering(!NativeBridge.nativeIsVideoActive(nativeHandle))
        }
        val pan = if (code != NativeBridge.KEY_UNHANDLED && code != NativeBridge.KEY_HANDLED) {
            NativeBridge.nativeGetFocusPan(nativeHandle)
        } else {
            0f
        }
        when (code) {
            NativeBridge.KEY_UNHANDLED -> return super.dispatchKeyEvent(event)
            NativeBridge.KEY_HANDLED -> return true
            NativeBridge.KEY_TICK -> {
                sounds.tick(pan)
                return true
            }
            NativeBridge.KEY_TICK_SMALL -> {
                sounds.tickSmall(pan)
                return true
            }
            NativeBridge.KEY_PUSH -> {
                sounds.push(pan)
                return true
            }
            NativeBridge.KEY_BUMP -> {
                sounds.bump(pan)
                return true
            }
            NativeBridge.KEY_CLICK -> {
                sounds.click(pan)
                return true
            }
            NativeBridge.KEY_BACK -> {
                sounds.back(pan)
                return true
            }
            NativeBridge.KEY_OPEN_APP -> {
                sounds.open(pan)
                NativeBridge.nativeTakePendingLaunch(nativeHandle)?.let(appCatalog::launch)
                return true
            }
            NativeBridge.KEY_OPEN_SETTINGS -> {
                sounds.click(pan)
                appCatalog.openAndroidSettings()
                return true
            }
            NativeBridge.KEY_DEFAULT_LAUNCHER -> {
                sounds.click(pan)
                roleRequestStartMs = SystemClock.elapsedRealtime()
                appCatalog.openDefaultLauncherSettings(this, REQ_ROLE_HOME)
                return true
            }
            NativeBridge.KEY_OPEN_ACCESSIBILITY -> {
                sounds.click(pan)
                handleOpenAccessibility()
                return true
            }
            NativeBridge.KEY_INSTALL_UPDATE -> {
                sounds.click(pan)
                updateManager.onUpdateActionPressed()
                return true
            }
            NativeBridge.KEY_SELECT_WALLPAPER_AERIAL -> {
                sounds.click(pan)
                setWallpaperSource(StatePrefs.WALLPAPER_AERIAL)
                return true
            }
            NativeBridge.KEY_SELECT_WALLPAPER_STATIC -> {
                sounds.click(pan)
                setWallpaperSource(StatePrefs.WALLPAPER_STATIC)
                return true
            }
            NativeBridge.KEY_SELECT_VIDEO_MODE_STANDARD -> {
                sounds.click(pan)
                setVideoRenderMode(StatePrefs.VIDEO_MODE_STANDARD, persist = true)
                return true
            }
            NativeBridge.KEY_SELECT_VIDEO_MODE_NATIVE_4K -> {
                sounds.click(pan)
                setVideoRenderMode(StatePrefs.VIDEO_MODE_NATIVE_4K, persist = true)
                return true
            }
            NativeBridge.KEY_INSTALL_AERIAL_VIEWS -> {
                sounds.click(pan)
                appCatalog.openAerialViewsStore()
                return true
            }
            NativeBridge.KEY_OPEN_AERIAL_VIEWS -> {
                sounds.click(pan)
                appCatalog.openAerialViews()
                return true
            }
            NativeBridge.KEY_NEXT_AERIAL -> {
                sounds.click(pan)
                if (wallpaperSource == StatePrefs.WALLPAPER_STATIC) {
                    staticController.nextWallpaper(crossfade = true)
                } else if (aerialInstalled) {
                    aerialController.nextVideo()
                }
                return true
            }
            NativeBridge.KEY_TOGGLE_GLOW -> {
                glowMode = (glowMode + 1) % 3
                prefs.saveGlowMode(glowMode)
                sounds.click(pan)
                return true
            }
            NativeBridge.KEY_TOGGLE_SOUNDS -> {
                soundsEnabled = !soundsEnabled
                sounds.enabled = soundsEnabled
                prefs.saveSoundsEnabled(soundsEnabled)
                if (soundsEnabled) sounds.click(pan)
                return true
            }
            NativeBridge.KEY_STATE_CHANGED -> {
                sounds.click(pan)
                persistOrganization()
                return true
            }
            NativeBridge.KEY_APP_INFO -> {
                sounds.click(pan)
                NativeBridge.nativeTakePendingLaunch(nativeHandle)?.let(appCatalog::openAppInfo)
                return true
            }
            NativeBridge.KEY_UNINSTALL_APP -> {
                sounds.click(pan)
                NativeBridge.nativeTakePendingLaunch(nativeHandle)?.let(appCatalog::uninstall)
                return true
            }
            NativeBridge.KEY_TOGGLE_ROTATION -> {
                aerialIntervalMin = NativeBridge.nativeGetAerialIntervalMin(nativeHandle)
                prefs.saveAerialIntervalMin(aerialIntervalMin)
                aerialController.setRotationIntervalMin(aerialIntervalMin)
                staticController.setRotationIntervalMin(aerialIntervalMin)
                sounds.click(pan)
                return true
            }
            NativeBridge.KEY_TOGGLE_SCREENSAVER -> {
                screensaverDelaySec = NativeBridge.nativeGetScreensaverDelaySec(nativeHandle)
                prefs.saveScreensaverDelaySec(screensaverDelaySec)
                rescheduleIdleWake()
                sounds.click(pan)
                return true
            }
            NativeBridge.KEY_ONBOARDING_COMPLETE -> {
                prefs.setOnboardingCompleted(true)
                sounds.click(pan)
                return true
            }
            else -> return true
        }
    }

    @Suppress("DEPRECATION")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == REQ_ROLE_HOME) {
            val elapsedMs = SystemClock.elapsedRealtime() - roleRequestStartMs
            val isSystemDefault = appCatalog.isSystemDefaultLauncher()
            pushDeviceStatus()
            if (DefaultLauncherPolicy.shouldFallbackAfterRoleResult(
                    resultOk = resultCode == RESULT_OK,
                    isSystemDefault = isSystemDefault,
                    elapsedMs = elapsedMs,
                )
            ) {
                Log.i(
                    TAG,
                    "ROLE_HOME did not grant default (resultCode=$resultCode, elapsedMs=${elapsedMs}ms), opening Home settings fallback",
                )
                appCatalog.openHomeSettingsFallback()
            }
        }
    }

    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        if (level >= TRIM_MEMORY_UI_HIDDEN) {
            appCatalog.trimMemory()
            // Clearing the atlas recreates an equally sized texture on the next draw.
            if (level > TRIM_MEMORY_UI_HIDDEN) {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    video4kSurface?.clearResumeSnapshot()
                }
                aerialController.discardVideoCache()
                if (!fallbackActive.get() && nativeHandle != 0L) {
                    NativeBridge.nativeTrimMemory(nativeHandle)
                }
            }
        }
    }

    override fun onDestroy() {
        if (receiverRegistered) {
            runCatching { unregisterReceiver(packageReceiver) }
            receiverRegistered = false
        }
        if (::updateManager.isInitialized) {
            updateManager.onDestroy()
        }
        restrictedDialog?.dismiss()
        restrictedDialog = null
        glPaused = true
        mainHandler.removeCallbacks(idleWakeRunnable)
        cancelScheduledFrame()
        scope.cancel()
        fallbackView?.release()
        fallbackView = null
        glSurfaceView?.onPause()
        glSurfaceView = null
        if (::staticController.isInitialized) {
            staticController.onDestroy()
        }
        aerialController.onDestroy()
        releaseVideo4kSurface()
        sounds.release()
        if (nativeHandle != 0L) {
            NativeBridge.nativeDestroy(nativeHandle)
            nativeHandle = 0L
        }
        super.onDestroy()
    }

    private companion object {
        const val TAG = "ZLauncher"
        const val REQ_ROLE_HOME = 1001
    }
}
