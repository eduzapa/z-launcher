package com.eduzapa.zlauncher

import android.content.Context

class StatePrefs(context: Context) {
    private val prefs = context.getSharedPreferences("z_launcher_state", Context.MODE_PRIVATE)

    fun loadDock(): List<String>? {
        if (!prefs.contains(KEY_DOCK)) return null
        return prefs.getString(KEY_DOCK, "")
            .orEmpty()
            .split('\n')
            .filter { it.isNotEmpty() }
    }

    fun loadGridOrder(): List<String> = prefs.getString(KEY_GRID_ORDER, "")
        .orEmpty()
        .split('\n')
        .filter { it.isNotEmpty() }

    fun loadHidden(): Set<String> = prefs.getStringSet(KEY_HIDDEN, emptySet())
        .orEmpty()
        .toSet()

    fun saveDock(packages: List<String>) {
        prefs.edit().putString(KEY_DOCK, packages.joinToString("\n")).apply()
    }

    fun saveState(dock: List<String>, gridOrder: List<String>, hidden: Set<String>) {
        prefs.edit()
            .putString(KEY_DOCK, dock.joinToString("\n"))
            .putString(KEY_GRID_ORDER, gridOrder.joinToString("\n"))
            .putStringSet(KEY_HIDDEN, hidden)
            .apply()
    }

    fun markLaunched(packageName: String) {
        prefs.edit().putString(KEY_LAST_LAUNCHED, packageName).apply()
    }

    fun loadGlowMode(): Int = prefs.getInt(KEY_GLOW_MODE, 0).coerceIn(0, 2)

    fun saveGlowMode(mode: Int) {
        prefs.edit().putInt(KEY_GLOW_MODE, mode.coerceIn(0, 2)).apply()
    }

    fun loadSoundsEnabled(): Boolean = prefs.getBoolean(KEY_SOUNDS_ENABLED, true)

    fun saveSoundsEnabled(enabled: Boolean) {
        prefs.edit().putBoolean(KEY_SOUNDS_ENABLED, enabled).apply()
    }

    fun loadAerialIntervalMin(): Int {
        val raw = prefs.getInt(KEY_AERIAL_INTERVAL, 5)
        return if (raw in VALID_INTERVALS) raw else 5
    }

    fun saveAerialIntervalMin(minutes: Int) {
        val clean = if (minutes in VALID_INTERVALS) minutes else 5
        prefs.edit().putInt(KEY_AERIAL_INTERVAL, clean).apply()
    }

    fun loadWallpaperSource(): Int {
        val raw = prefs.getInt(KEY_WALLPAPER_SOURCE, WALLPAPER_AERIAL)
        return if (raw == WALLPAPER_STATIC) WALLPAPER_STATIC else WALLPAPER_AERIAL
    }

    fun saveWallpaperSource(source: Int) {
        val clean = if (source == WALLPAPER_STATIC) WALLPAPER_STATIC else WALLPAPER_AERIAL
        prefs.edit().putInt(KEY_WALLPAPER_SOURCE, clean).apply()
    }

    fun loadStaticWallpaperId(): String = prefs.getString(KEY_STATIC_WALLPAPER_ID, "").orEmpty()

    fun saveStaticWallpaperId(id: String) {
        prefs.edit().putString(KEY_STATIC_WALLPAPER_ID, id).apply()
    }

    fun isOnboardingCompleted(): Boolean = prefs.getBoolean(KEY_ONBOARDING_COMPLETED, false)

    fun setOnboardingCompleted(completed: Boolean) {
        prefs.edit().putBoolean(KEY_ONBOARDING_COMPLETED, completed).apply()
    }

    fun loadScreensaverDelaySec(): Int {
        val raw = prefs.getInt(KEY_SCREENSAVER_DELAY, 30)
        return if (raw in VALID_SCREENSAVER_DELAYS) raw else 30
    }

    fun saveScreensaverDelaySec(seconds: Int) {
        val clean = if (seconds in VALID_SCREENSAVER_DELAYS) seconds else 30
        prefs.edit().putInt(KEY_SCREENSAVER_DELAY, clean).apply()
    }

    fun loadVideoRenderMode(): Int =
        VideoRenderModePolicy.normalizeMode(prefs.getInt(KEY_VIDEO_RENDER_MODE, VIDEO_MODE_STANDARD))

    fun saveVideoRenderMode(mode: Int) {
        prefs.edit().putInt(KEY_VIDEO_RENDER_MODE, VideoRenderModePolicy.normalizeMode(mode)).apply()
    }

    companion object {
        const val WALLPAPER_AERIAL = 0
        const val WALLPAPER_STATIC = 1
        const val VIDEO_MODE_STANDARD = 0
        const val VIDEO_MODE_NATIVE_4K = 1

        private const val KEY_DOCK = "dock"
        private const val KEY_GRID_ORDER = "grid_order"
        private const val KEY_HIDDEN = "hidden"
        private const val KEY_LAST_LAUNCHED = "last_launched"
        private const val KEY_GLOW_MODE = "glow_mode"
        private const val KEY_SOUNDS_ENABLED = "sounds_enabled"
        private const val KEY_AERIAL_INTERVAL = "aerial_interval_min"
        private const val KEY_WALLPAPER_SOURCE = "wallpaper_source"
        private const val KEY_STATIC_WALLPAPER_ID = "static_wallpaper_id"
        private const val KEY_ONBOARDING_COMPLETED = "onboarding_completed"
        private const val KEY_SCREENSAVER_DELAY = "screensaver_delay_sec"
        private const val KEY_VIDEO_RENDER_MODE = "video_render_mode"
        private val VALID_INTERVALS = setOf(0, 5, 15, 30)
        private val VALID_SCREENSAVER_DELAYS = setOf(0, 15, 30, 60, 120)
    }
}
