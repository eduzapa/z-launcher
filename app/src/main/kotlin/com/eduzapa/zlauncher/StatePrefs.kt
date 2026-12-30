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

    private companion object {
        const val KEY_DOCK = "dock"
        const val KEY_GRID_ORDER = "grid_order"
        const val KEY_HIDDEN = "hidden"
        const val KEY_LAST_LAUNCHED = "last_launched"
        const val KEY_GLOW_MODE = "glow_mode"
        const val KEY_SOUNDS_ENABLED = "sounds_enabled"
        const val KEY_AERIAL_INTERVAL = "aerial_interval_min"
        val VALID_INTERVALS = setOf(0, 5, 15, 30)
    }
}
