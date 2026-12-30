package com.eduzapa.zlauncher

import android.app.Activity
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.BitmapFactory
import android.graphics.PixelFormat
import android.opengl.GLSurfaceView
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.text.format.DateFormat
import android.util.Log
import android.view.KeyEvent
import android.view.Surface
import android.view.SurfaceView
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
import kotlin.math.roundToInt
import javax.microedition.khronos.egl.EGLConfig
import javax.microedition.khronos.opengles.GL10

class MainActivity : Activity() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    private var nativeHandle: Long = 0L
    private lateinit var videoSurfaceView: SurfaceView
    private lateinit var glSurfaceView: GLSurfaceView
    private lateinit var prefs: StatePrefs
    private lateinit var appCatalog: AppCatalog
    private lateinit var sounds: SoundEngine
    private lateinit var aerialController: AerialVideoController

    private var glowMode: Int = 0
    private var soundsEnabled: Boolean = true
    private var aerialIntervalMin: Int = 5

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
            intent.data?.schemeSpecificPart?.let(appCatalog::forget)
            refreshApps()
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        prefs = StatePrefs(applicationContext)
        glowMode = prefs.loadGlowMode()
        soundsEnabled = prefs.loadSoundsEnabled()
        aerialIntervalMin = prefs.loadAerialIntervalMin()

        appCatalog = AppCatalog(applicationContext, prefs)
        sounds = SoundEngine(applicationContext).apply {
            enabled = soundsEnabled
        }
        nativeHandle = NativeBridge.nativeCreate()
        NativeBridge.nativeSetPrefs(nativeHandle, glowMode, soundsEnabled, aerialIntervalMin)

        loadStaticAssetsIntoEngine()
        pushClockText()

        val root = FrameLayout(this)
        val matchParent = FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.MATCH_PARENT,
        )

        videoSurfaceView = SurfaceView(this)
        root.addView(videoSurfaceView, matchParent)

        glSurfaceView = GLSurfaceView(this).apply {
            setEGLContextClientVersion(3)
            setEGLConfigChooser(8, 8, 8, 8, 0, 0)
            preserveEGLContextOnPause = true
            holder.setFormat(PixelFormat.TRANSLUCENT)
            setZOrderMediaOverlay(true)
            setRenderer(object : GLSurfaceView.Renderer {
                override fun onSurfaceCreated(gl: GL10?, config: EGLConfig?) {
                    NativeBridge.nativeSurfaceCreated(nativeHandle)
                    reuploadCachedAssets()
                }

                override fun onSurfaceChanged(gl: GL10?, width: Int, height: Int) {
                    NativeBridge.nativeSurfaceChanged(nativeHandle, width, height)
                    runOnUiThread { applySurfaceFrameRate() }
                }

                override fun onDrawFrame(gl: GL10?) {
                    NativeBridge.nativeRenderFrame(nativeHandle, System.nanoTime())
                }
            })
            renderMode = GLSurfaceView.RENDERMODE_CONTINUOUSLY
        }
        root.addView(glSurfaceView, matchParent)
        setContentView(root)
        pushDeviceStatus()

        aerialController = AerialVideoController(
            context = this,
            surfaceView = videoSurfaceView,
            scope = scope,
            onRenderingChanged = { rendering ->
                NativeBridge.nativeSetVideoRendering(nativeHandle, rendering)
            },
            onBackdropFrame = { buf, w, h ->
                NativeBridge.nativeSubmitBackdropFrame(nativeHandle, buf, w, h)
            },
        ).apply {
            setRotationIntervalMin(aerialIntervalMin)
        }

        registerPackageReceiver()
        refreshApps()
    }

    private fun loadStaticAssetsIntoEngine() {
        val med = assets.open("fonts/inter_medium.ttf").use { it.readBytes() }
        val semi = assets.open("fonts/inter_semibold.ttf").use { it.readBytes() }
        NativeBridge.nativeSetFonts(nativeHandle, med, semi)
        uploadDefaultWallpaperAsync()
    }

    private fun uploadDefaultWallpaperAsync() {
        scope.launch(Dispatchers.IO) {
            runCatching {
                val opts = BitmapFactory.Options().apply { inSampleSize = 4 }
                val bmp = BitmapFactory.decodeResource(resources, R.raw.default_wallpaper, opts) ?: return@runCatching
                val rgba = AppCatalog.bitmapToRgba(bmp)
                val w = bmp.width
                val h = bmp.height
                bmp.recycle()
                NativeBridge.nativeSubmitDefaultWallpaper(nativeHandle, rgba, w, h)
            }.onFailure {
                Log.w(TAG, "Failed to decode default wallpaper", it)
            }
        }
    }

    private fun reuploadCachedAssets() {
        uploadDefaultWallpaperAsync()
        scope.launch {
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
            }
        }
    }

    private fun refreshApps() {
        appLoadJob?.cancel()
        appLoadJob = scope.launch {
            val split = withContext(Dispatchers.IO) { appCatalog.loadApps() }
            val allApps = split.dock + split.grid + split.hidden
            latestApps = allApps
            NativeBridge.nativeSetApps(
                nativeHandle,
                split.dock.map { it.packageName }.toTypedArray(),
                split.dock.map { it.label }.toTypedArray(),
                split.grid.map { it.packageName }.toTypedArray(),
                split.grid.map { it.label }.toTypedArray(),
                split.hidden.map { it.packageName }.toTypedArray(),
                split.hidden.map { it.label }.toTypedArray(),
            )
            uploadAllTileArtAsync(allApps)
        }
    }

    private fun applyMaxRefreshRate(): Int {
        val curDisplay = display ?: return preferredRefreshHz.roundToInt().coerceAtLeast(30)
        val activeMode = curDisplay.mode
        val modes = curDisplay.supportedModes
        val sameResModes = modes.filter {
            it.physicalWidth == activeMode.physicalWidth && it.physicalHeight == activeMode.physicalHeight
        }
        val bestMode = (if (sameResModes.isNotEmpty()) sameResModes else modes.toList())
            .maxByOrNull { it.refreshRate }
            ?: activeMode

        val params = window.attributes
        if (params.preferredDisplayModeId != bestMode.modeId || params.preferredRefreshRate != bestMode.refreshRate) {
            params.preferredDisplayModeId = bestMode.modeId
            params.preferredRefreshRate = bestMode.refreshRate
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
        val surface = if (::glSurfaceView.isInitialized) glSurfaceView.holder?.surface else null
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

    private fun pushDeviceStatus() {
        val hz = applyMaxRefreshRate()
        if (nativeHandle != 0L) {
            NativeBridge.nativeSetDeviceStatus(nativeHandle, appCatalog.isDefaultLauncher(), hz)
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
        NativeBridge.nativeSetClockText(
            nativeHandle,
            timeFmt.format(now),
            amPmFmt?.format(now).orEmpty(),
            dateFmt.format(now),
        )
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
        aerialController.onStart()
    }

    override fun onResume() {
        super.onResume()
        glSurfaceView.onResume()
        pushDeviceStatus()
        aerialController.setGridCovering(!NativeBridge.nativeIsVideoActive(nativeHandle))
        aerialController.onResume()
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
        clockJob?.cancel()
        clockJob = null
        aerialController.onPause()
        glSurfaceView.onPause()
        super.onPause()
    }

    override fun onStop() {
        aerialController.onStop()
        super.onStop()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        NativeBridge.nativeOnHomePressed(nativeHandle)
        aerialController.setGridCovering(!NativeBridge.nativeIsVideoActive(nativeHandle))
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val isLongPress = event.action == KeyEvent.ACTION_DOWN &&
            (event.isLongPress || (event.repeatCount >= 1 && (event.eventTime - event.downTime) >= 400L))
        val code = NativeBridge.nativeOnKeyEvent(
            nativeHandle,
            event.keyCode,
            event.action,
            event.repeatCount,
            isLongPress,
        )
        if (nativeHandle != 0L) {
            aerialController.setGridCovering(!NativeBridge.nativeIsVideoActive(nativeHandle))
        }
        when (code) {
            NativeBridge.KEY_UNHANDLED -> return super.dispatchKeyEvent(event)
            NativeBridge.KEY_HANDLED -> return true
            NativeBridge.KEY_TICK -> {
                sounds.tick()
                return true
            }
            NativeBridge.KEY_CLICK -> {
                sounds.click()
                return true
            }
            NativeBridge.KEY_BACK -> {
                sounds.back()
                return true
            }
            NativeBridge.KEY_OPEN_APP -> {
                sounds.open()
                NativeBridge.nativeTakePendingLaunch(nativeHandle)?.let(appCatalog::launch)
                return true
            }
            NativeBridge.KEY_OPEN_SETTINGS -> {
                sounds.click()
                appCatalog.openAndroidSettings()
                return true
            }
            NativeBridge.KEY_DEFAULT_LAUNCHER -> {
                sounds.click()
                roleRequestStartMs = SystemClock.elapsedRealtime()
                appCatalog.openDefaultLauncherSettings(this, REQ_ROLE_HOME)
                return true
            }
            NativeBridge.KEY_NEXT_AERIAL -> {
                sounds.click()
                aerialController.nextVideo()
                return true
            }
            NativeBridge.KEY_TOGGLE_GLOW -> {
                glowMode = (glowMode + 1) % 3
                prefs.saveGlowMode(glowMode)
                sounds.click()
                return true
            }
            NativeBridge.KEY_TOGGLE_SOUNDS -> {
                soundsEnabled = !soundsEnabled
                sounds.enabled = soundsEnabled
                prefs.saveSoundsEnabled(soundsEnabled)
                if (soundsEnabled) sounds.click()
                return true
            }
            NativeBridge.KEY_STATE_CHANGED -> {
                sounds.click()
                persistOrganization()
                return true
            }
            NativeBridge.KEY_APP_INFO -> {
                sounds.click()
                NativeBridge.nativeTakePendingLaunch(nativeHandle)?.let(appCatalog::openAppInfo)
                return true
            }
            NativeBridge.KEY_UNINSTALL_APP -> {
                sounds.click()
                NativeBridge.nativeTakePendingLaunch(nativeHandle)?.let(appCatalog::uninstall)
                return true
            }
            NativeBridge.KEY_TOGGLE_ROTATION -> {
                aerialIntervalMin = NativeBridge.nativeGetAerialIntervalMin(nativeHandle)
                prefs.saveAerialIntervalMin(aerialIntervalMin)
                aerialController.setRotationIntervalMin(aerialIntervalMin)
                sounds.click()
                return true
            }
            else -> return true
        }
    }

    @Suppress("DEPRECATION")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == REQ_ROLE_HOME) {
            pushDeviceStatus()
            val elapsedMs = SystemClock.elapsedRealtime() - roleRequestStartMs
            if (resultCode != RESULT_OK && !appCatalog.isDefaultLauncher() && elapsedMs < 350L) {
                Log.i(TAG, "ROLE_HOME dismissed silently in ${elapsedMs}ms, opening Home settings fallback")
                appCatalog.openHomeSettingsFallback()
            }
        }
    }

    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        if (level >= TRIM_MEMORY_UI_HIDDEN) {
            appCatalog.trimMemory()
            NativeBridge.nativeTrimMemory(nativeHandle)
        }
    }

    override fun onDestroy() {
        if (receiverRegistered) {
            runCatching { unregisterReceiver(packageReceiver) }
            receiverRegistered = false
        }
        scope.cancel()
        aerialController.onDestroy()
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
