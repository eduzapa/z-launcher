package com.eduzapa.zlauncher

import android.hardware.HardwareBuffer


object NativeBridge {
    init {
        System.loadLibrary("zlauncher")
    }

    const val KEY_UNHANDLED = 0
    const val KEY_HANDLED = 1
    const val KEY_TICK = 2
    const val KEY_CLICK = 3
    const val KEY_OPEN_APP = 4
    const val KEY_BACK = 5
    const val KEY_OPEN_SETTINGS = 6
    const val KEY_NEXT_AERIAL = 7
    const val KEY_TOGGLE_GLOW = 8
    const val KEY_TOGGLE_SOUNDS = 9
    const val KEY_STATE_CHANGED = 10
    const val KEY_APP_INFO = 11
    const val KEY_UNINSTALL_APP = 12
    const val KEY_TOGGLE_ROTATION = 13
    const val KEY_DEFAULT_LAUNCHER = 14
    const val KEY_INSTALL_UPDATE = 15
    const val KEY_SELECT_WALLPAPER_AERIAL = 16
    const val KEY_SELECT_WALLPAPER_STATIC = 17
    const val KEY_INSTALL_AERIAL_VIEWS = 18
    const val KEY_TICK_SMALL = 19
    const val KEY_PUSH = 20
    const val KEY_BUMP = 21
    const val KEY_ONBOARDING_COMPLETE = 22
    const val KEY_OPEN_ACCESSIBILITY = 23
    const val KEY_TOGGLE_SCREENSAVER = 24
    const val KEY_SELECT_VIDEO_MODE_STANDARD = 25
    const val KEY_SELECT_VIDEO_MODE_NATIVE_4K = 26
    const val KEY_OPEN_AERIAL_VIEWS = 27

    const val VIDEO_MODE_STANDARD = 0
    const val VIDEO_MODE_NATIVE_4K = 1

    const val ACCESSIBILITY_OFF = 0
    const val ACCESSIBILITY_ACTIVE = 1
    const val ACCESSIBILITY_BLOCKED = 2
    const val ACCESSIBILITY_RESTRICTED = 3

    const val UPDATE_NONE = 0
    const val UPDATE_AVAILABLE = 1
    const val UPDATE_DOWNLOADING = 2
    const val UPDATE_INSTALLING = 3
    const val UPDATE_NEED_PERMISSION = 4
    const val UPDATE_ERROR = 5

    external fun nativeCreate(): Long
    external fun nativeDestroy(handle: Long)
    external fun nativeSetFonts(
        handle: Long,
        medium: ByteArray,
        semibold: ByteArray,
    )
    external fun nativeSetPrefs(
        handle: Long,
        glowMode: Int,
        soundsEnabled: Boolean,
        aerialIntervalMin: Int,
        screensaverDelaySec: Int,
    )
    external fun nativeSetAerialInstalled(
        handle: Long,
        installed: Boolean,
    )
    external fun nativeSetOnboardingActive(
        handle: Long,
        active: Boolean,
    )
    external fun nativeSetDeviceStatus(
        handle: Long,
        isSystemDefault: Boolean,
        accessibilityState: Int,
        displayHz: Int,
    )
    external fun nativeSetAppVersion(
        handle: Long,
        versionName: String,
    )
    external fun nativeSetUpdateStatus(
        handle: Long,
        state: Int,
        versionName: String,
        subtitle: String,
        progress: Float,
    )
    external fun nativeGetAerialIntervalMin(handle: Long): Int
    external fun nativeGetScreensaverDelaySec(handle: Long): Int
    external fun nativeGetFocusPan(handle: Long): Float
    external fun nativeIsVideoActive(handle: Long): Boolean
    external fun nativeExportState(handle: Long): Array<String>
    external fun nativeSurfaceCreated(handle: Long): Boolean
    external fun nativeIsLegacyGpu(handle: Long): Boolean
    external fun nativeGetMaxTextureSize(handle: Long): Int
    external fun nativeSupportsHardwareBufferBackdrop(handle: Long): Boolean
    external fun nativeNeedsBackdropSample(handle: Long): Boolean
    external fun nativeHardwareBufferBackdrop(
        handle: Long,
        buffer: HardwareBuffer,
        cropLeft: Int,
        cropTop: Int,
        cropRight: Int,
        cropBottom: Int,
        bufW: Int,
        bufH: Int,
        nowNs: Long,
        forceImmediate: Boolean,
    ): Boolean
    external fun nativeSurfaceChanged(handle: Long, width: Int, height: Int)
    external fun nativeRenderFrame(handle: Long, nowNanos: Long): Boolean
    external fun nativeSetApps(
        handle: Long,
        dockPackages: Array<String>,
        dockLabels: Array<String>,
        gridPackages: Array<String>,
        gridLabels: Array<String>,
        hiddenPackages: Array<String>,
        hiddenLabels: Array<String>,
    )
    external fun nativeSubmitTileImage(
        handle: Long,
        packageName: String,
        rgba: ByteArray,
        width: Int,
        height: Int,
        fill: Boolean,
        accentArgb: Int,
    )
    external fun nativeSetWallpaperMode(
        handle: Long,
        sourceMode: Int,
        statusText: String,
        staticPackCount: Int,
    )
    external fun nativeSubmitStaticWallpaper(
        handle: Long,
        rgba: ByteArray,
        width: Int,
        height: Int,
        crossfade: Boolean,
    )
    external fun nativeSetVideoRenderMode(
        handle: Long,
        mode: Int,
        supported: Boolean,
    )
    external fun nativeSetExternalVideoRendering(
        handle: Long,
        rendering: Boolean,
    )
    external fun nativeVideoFrame(handle: Long, texture: Int, matrix: FloatArray, nowNs: Long)
    external fun nativeSetClockText(
        handle: Long,
        timeText: String,
        amPmText: String,
        dateText: String,
    )
    external fun nativeOnKeyEvent(
        handle: Long,
        keyCode: Int,
        action: Int,
        repeatCount: Int,
        isLongPress: Boolean,
    ): Int
    external fun nativeTakePendingLaunch(handle: Long): String?
    external fun nativeOnHomePressed(handle: Long)
    external fun nativeOnResume(handle: Long)
    external fun nativeTrimMemory(handle: Long)
}
