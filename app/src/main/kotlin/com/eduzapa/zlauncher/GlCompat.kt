package com.eduzapa.zlauncher

import android.app.ActivityManager
import android.content.Context
import android.opengl.GLSurfaceView
import android.util.Log
import javax.microedition.khronos.egl.EGL10
import javax.microedition.khronos.egl.EGLConfig
import javax.microedition.khronos.egl.EGLContext
import javax.microedition.khronos.egl.EGLDisplay

data class EglConfigCandidate(
    val red: Int,
    val green: Int,
    val blue: Int,
    val alpha: Int,
    val depth: Int,
    val stencil: Int,
    val samples: Int,
    val caveat: Int,
)

object EglConfigSelector {
    const val EGL_OPENGL_ES2_BIT = 0x0004
    const val EGL_RENDERABLE_TYPE = 0x3040
    const val EGL_SURFACE_TYPE = 0x3033
    const val EGL_WINDOW_BIT = 0x0004
    const val EGL_CONFIG_CAVEAT = 0x3027
    const val EGL_NONE_VALUE = 0x3038
    const val EGL_SLOW_CONFIG = 0x3050
    const val EGL_NON_CONFORMANT_CONFIG = 0x3051

    fun tierSpecs(requireAlpha: Boolean = false): List<IntArray> =
        if (requireAlpha) {
            listOf(
                // Tier 0: ES2 + Window + RGBA8888 (D0, S0)
                intArrayOf(
                    EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT,
                    EGL_SURFACE_TYPE, EGL_WINDOW_BIT,
                    EGL10.EGL_RED_SIZE, 8,
                    EGL10.EGL_GREEN_SIZE, 8,
                    EGL10.EGL_BLUE_SIZE, 8,
                    EGL10.EGL_ALPHA_SIZE, 8,
                    EGL10.EGL_DEPTH_SIZE, 0,
                    EGL10.EGL_STENCIL_SIZE, 0,
                    EGL10.EGL_NONE,
                ),
                // Tier 1: ES2 + Window + RGBA8888 (any D/S)
                intArrayOf(
                    EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT,
                    EGL_SURFACE_TYPE, EGL_WINDOW_BIT,
                    EGL10.EGL_RED_SIZE, 8,
                    EGL10.EGL_GREEN_SIZE, 8,
                    EGL10.EGL_BLUE_SIZE, 8,
                    EGL10.EGL_ALPHA_SIZE, 8,
                    EGL10.EGL_NONE,
                ),
            )
        } else {
            listOf(
                // Tier 0: ES2 + Window + RGBA8888 (D0, S0)
                intArrayOf(
                    EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT,
                    EGL_SURFACE_TYPE, EGL_WINDOW_BIT,
                    EGL10.EGL_RED_SIZE, 8,
                    EGL10.EGL_GREEN_SIZE, 8,
                    EGL10.EGL_BLUE_SIZE, 8,
                    EGL10.EGL_ALPHA_SIZE, 8,
                    EGL10.EGL_DEPTH_SIZE, 0,
                    EGL10.EGL_STENCIL_SIZE, 0,
                    EGL10.EGL_NONE,
                ),
                // Tier 1: ES2 + Window + RGB888 (D0, S0)
                intArrayOf(
                    EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT,
                    EGL_SURFACE_TYPE, EGL_WINDOW_BIT,
                    EGL10.EGL_RED_SIZE, 8,
                    EGL10.EGL_GREEN_SIZE, 8,
                    EGL10.EGL_BLUE_SIZE, 8,
                    EGL10.EGL_DEPTH_SIZE, 0,
                    EGL10.EGL_STENCIL_SIZE, 0,
                    EGL10.EGL_NONE,
                ),
                // Tier 2: ES2 + Window + RGB565 (D0, S0)
                intArrayOf(
                    EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT,
                    EGL_SURFACE_TYPE, EGL_WINDOW_BIT,
                    EGL10.EGL_RED_SIZE, 5,
                    EGL10.EGL_GREEN_SIZE, 6,
                    EGL10.EGL_BLUE_SIZE, 5,
                    EGL10.EGL_DEPTH_SIZE, 0,
                    EGL10.EGL_STENCIL_SIZE, 0,
                    EGL10.EGL_NONE,
                ),
                // Tier 3: ES2 + Window (any color/depth/stencil)
                intArrayOf(
                    EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT,
                    EGL_SURFACE_TYPE, EGL_WINDOW_BIT,
                    EGL10.EGL_NONE,
                ),
                // Tier 4: Minimal driver fallback
                intArrayOf(
                    EGL10.EGL_NONE,
                ),
            )
        }

    private val candidateComparator = Comparator<EglConfigCandidate> { a, b ->
        compareValuesBy(
            a,
            b,
            { caveatRank(it.caveat) },
            { if (it.red <= 0 || it.green <= 0 || it.blue <= 0) 1 else 0 },
            { if (it.samples == 0) 0 else 1 },
            { it.samples },
            { if (it.depth == 0 && it.stencil == 0) 0 else 1 },
            { it.depth + it.stencil },
            { colorRank(it) },
        )
    }

    private fun caveatRank(caveat: Int): Int = when (caveat) {
        EGL_NONE_VALUE -> 0
        EGL_SLOW_CONFIG -> 1
        EGL_NON_CONFORMANT_CONFIG -> 2
        else -> 1
    }

    private fun colorRank(c: EglConfigCandidate): Int = when {
        c.red == 8 && c.green == 8 && c.blue == 8 && c.alpha == 8 -> 0
        c.red == 8 && c.green == 8 && c.blue == 8 && c.alpha == 0 -> 1
        c.red == 8 && c.green == 8 && c.blue == 8 -> 2
        c.red == 5 && c.green == 6 && c.blue == 5 && c.alpha == 0 -> 3
        c.red == 5 && c.green == 6 && c.blue == 5 -> 4
        c.red >= 8 && c.green >= 8 && c.blue >= 8 -> 5
        c.red >= 5 && c.green >= 5 && c.blue >= 5 -> 6
        else -> 7
    }

    fun pickBestIndex(candidates: List<EglConfigCandidate>): Int {
        if (candidates.isEmpty()) return -1
        var bestIdx = 0
        for (i in 1 until candidates.size) {
            if (candidateComparator.compare(candidates[i], candidates[bestIdx]) < 0) {
                bestIdx = i
            }
        }
        return bestIdx
    }
}

class ResilientEglConfigChooser(
    private val requireAlpha: Boolean = false,
) : GLSurfaceView.EGLConfigChooser {
    fun findBestConfig(egl: EGL10, display: EGLDisplay): EGLConfig? {
        val numConfig = IntArray(1)
        val specs = EglConfigSelector.tierSpecs(requireAlpha)
        for ((tier, spec) in specs.withIndex()) {
            val ok = egl.eglChooseConfig(display, spec, null, 0, numConfig)
            val count = numConfig[0]
            if (!ok || count <= 0) continue

            val configs = arrayOfNulls<EGLConfig>(count)
            if (!egl.eglChooseConfig(display, spec, configs, count, numConfig)) continue

            val validConfigs = ArrayList<EGLConfig>(numConfig[0])
            val candidates = ArrayList<EglConfigCandidate>(numConfig[0])
            for (i in 0 until minOf(numConfig[0], configs.size)) {
                val cfg = configs[i] ?: continue
                val candidate = readCandidate(egl, display, cfg)
                if (requireAlpha && candidate.alpha < 8) continue
                validConfigs.add(cfg)
                candidates.add(candidate)
            }
            val bestIdx = EglConfigSelector.pickBestIndex(candidates)
            if (bestIdx >= 0) {
                val best = candidates[bestIdx]
                Log.i(
                    TAG,
                    "Selected EGL config (tier=$tier, requireAlpha=$requireAlpha): " +
                        "RGBA=${best.red}/${best.green}/${best.blue}/${best.alpha} " +
                        "D=${best.depth} S=${best.stencil} samples=${best.samples} caveat=0x${best.caveat.toString(16)}",
                )
                return validConfigs[bestIdx]
            }
        }
        Log.e(TAG, "No usable EGL config found across ${specs.size} tiers (requireAlpha=$requireAlpha)")
        return null
    }

    override fun chooseConfig(egl: EGL10, display: EGLDisplay): EGLConfig =
        findBestConfig(egl, display) ?: throw IllegalArgumentException("No usable EGL config found")

    private fun readCandidate(egl: EGL10, display: EGLDisplay, config: EGLConfig): EglConfigCandidate =
        EglConfigCandidate(
            red = attrib(egl, display, config, EGL10.EGL_RED_SIZE),
            green = attrib(egl, display, config, EGL10.EGL_GREEN_SIZE),
            blue = attrib(egl, display, config, EGL10.EGL_BLUE_SIZE),
            alpha = attrib(egl, display, config, EGL10.EGL_ALPHA_SIZE),
            depth = attrib(egl, display, config, EGL10.EGL_DEPTH_SIZE),
            stencil = attrib(egl, display, config, EGL10.EGL_STENCIL_SIZE),
            samples = attrib(egl, display, config, EGL10.EGL_SAMPLES),
            caveat = attrib(egl, display, config, EglConfigSelector.EGL_CONFIG_CAVEAT, EglConfigSelector.EGL_NONE_VALUE),
        )

    private fun attrib(
        egl: EGL10,
        display: EGLDisplay,
        config: EGLConfig,
        attribute: Int,
        fallback: Int = 0,
    ): Int {
        val value = IntArray(1)
        return if (egl.eglGetConfigAttrib(display, config, attribute, value)) value[0] else fallback
    }

    private companion object {
        const val TAG = "ZLauncher"
    }
}

data class GlCapabilities(
    val es2Available: Boolean,
    val translucentAvailable: Boolean,
)

object VideoRenderModePolicy {
    const val MIN_NATIVE_4K_API = 33

    fun normalizeMode(raw: Int): Int =
        if (raw == StatePrefs.VIDEO_MODE_NATIVE_4K) {
            StatePrefs.VIDEO_MODE_NATIVE_4K
        } else {
            StatePrefs.VIDEO_MODE_STANDARD
        }

    fun supportsNative4k(
        apiLevel: Int,
        physicalWidth: Int,
        physicalHeight: Int,
        translucentEglAvailable: Boolean,
        hardwareBufferBackdropSupported: Boolean,
        isLegacyGpu: Boolean,
    ): Boolean = apiLevel >= MIN_NATIVE_4K_API &&
        physicalWidth >= 2560 &&
        physicalHeight >= 1440 &&
        translucentEglAvailable &&
        hardwareBufferBackdropSupported &&
        !isLegacyGpu

    fun resolveEffectiveMode(preferredMode: Int, supported: Boolean): Int =
        if (supported && normalizeMode(preferredMode) == StatePrefs.VIDEO_MODE_NATIVE_4K) {
            StatePrefs.VIDEO_MODE_NATIVE_4K
        } else {
            StatePrefs.VIDEO_MODE_STANDARD
        }
}

object GlCompat {
    private const val TAG = "ZLauncher"
    private const val GLES_2_VERSION = 0x20000

    fun probeCapabilities(context: Context): GlCapabilities {
        val am = context.getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager
        val reqGlEs = am?.deviceConfigurationInfo?.reqGlEsVersion ?: 0
        if (reqGlEs != 0 && reqGlEs < GLES_2_VERSION) {
            Log.w(TAG, "Device reports reqGlEsVersion=0x${reqGlEs.toString(16)} (< 0x20000)")
            return GlCapabilities(es2Available = false, translucentAvailable = false)
        }
        return runCatching {
            val egl = EGLContext.getEGL() as? EGL10 ?: return@runCatching GlCapabilities(false, false)
            val display = egl.eglGetDisplay(EGL10.EGL_DEFAULT_DISPLAY)
            if (display == null || display == EGL10.EGL_NO_DISPLAY) {
                Log.w(TAG, "EGL_DEFAULT_DISPLAY unavailable")
                return@runCatching GlCapabilities(false, false)
            }
            val version = IntArray(2)
            if (!egl.eglInitialize(display, version)) {
                Log.w(TAG, "eglInitialize failed during pre-flight check")
                return@runCatching GlCapabilities(false, false)
            }
            // Never call eglTerminate on EGL_DEFAULT_DISPLAY; HWUI shares it process-wide.
            val es2Ok = ResilientEglConfigChooser(requireAlpha = false).findBestConfig(egl, display) != null
            val translucentOk = es2Ok && ResilientEglConfigChooser(requireAlpha = true).findBestConfig(egl, display) != null
            Log.i(
                TAG,
                "EGL pre-flight ok=$es2Ok translucent=$translucentOk egl=${version[0]}.${version[1]} " +
                    "reqGlEs=0x${reqGlEs.toString(16)}",
            )
            GlCapabilities(es2Available = es2Ok, translucentAvailable = translucentOk)
        }.onFailure {
            Log.w(TAG, "EGL pre-flight probe failed", it)
        }.getOrDefault(GlCapabilities(false, false))
    }

    fun canInitializeOpenGlEs2(context: Context): Boolean = probeCapabilities(context).es2Available
}
