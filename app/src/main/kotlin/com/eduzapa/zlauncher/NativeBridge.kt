package com.eduzapa.zlauncher

import java.nio.ByteBuffer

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
    )
    external fun nativeSetDeviceStatus(
        handle: Long,
        isDefaultLauncher: Boolean,
        displayHz: Int,
    )
    external fun nativeGetAerialIntervalMin(handle: Long): Int
    external fun nativeIsVideoActive(handle: Long): Boolean
    external fun nativeExportState(handle: Long): Array<String>
    external fun nativeSurfaceCreated(handle: Long)
    external fun nativeSurfaceChanged(handle: Long, width: Int, height: Int)
    external fun nativeRenderFrame(handle: Long, nowNanos: Long)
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
    external fun nativeSubmitDefaultWallpaper(
        handle: Long,
        rgba: ByteArray,
        width: Int,
        height: Int,
    )
    external fun nativeSubmitBackdropFrame(
        handle: Long,
        rgba: ByteBuffer,
        width: Int,
        height: Int,
    )
    external fun nativeSetVideoRendering(handle: Long, rendering: Boolean)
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
    external fun nativeTrimMemory(handle: Long)
}
