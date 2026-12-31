package com.eduzapa.zlauncher

import android.app.Activity
import android.app.role.RoleManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ResolveInfo
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.drawable.AdaptiveIconDrawable
import android.graphics.drawable.Drawable
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.util.DisplayMetrics
import android.util.Log
import android.util.LruCache
import org.xmlpull.v1.XmlPullParser
import java.nio.ByteBuffer
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.roundToInt

data class AppEntry(
    val packageName: String,
    val label: String,
)

data class AppListSplit(
    val dock: List<AppEntry>,
    val grid: List<AppEntry>,
    val hidden: List<AppEntry>,
)

data class EncodedTileArt(
    val packageName: String,
    val rgba: ByteArray,
    val width: Int,
    val height: Int,
    val fill: Boolean,
    val accentArgb: Int,
)

class AppCatalog(
    private val context: Context,
    private val prefs: StatePrefs,
) {
    private val pm = context.packageManager
    private var roleHomeRejected: Boolean = false

    // Compact 2 MB cache keeps dock icons instant on EGL recovery while minimizing Java heap.
    private val artCache = object : LruCache<String, EncodedTileArt>(2 * 1024) {
        override fun sizeOf(key: String, value: EncodedTileArt): Int = (value.rgba.size / 1024).coerceAtLeast(1)
    }

    fun loadApps(): AppListSplit {
        val byPackage = LinkedHashMap<String, AppEntry>()
        for (category in listOf(Intent.CATEGORY_LEANBACK_LAUNCHER, Intent.CATEGORY_LAUNCHER)) {
            val intent = Intent(Intent.ACTION_MAIN).addCategory(category)
            for (info in pm.queryIntentActivities(intent, 0)) {
                val pkg = info.activityInfo.packageName
                if (pkg == context.packageName || pkg in byPackage) continue
                val label = info.loadLabel(pm)?.toString()?.takeIf { it.isNotBlank() } ?: pkg
                byPackage[pkg] = AppEntry(packageName = pkg, label = label)
            }
        }

        val sortedAll = byPackage.values.sortedBy { it.label.lowercase() }
        val hiddenSet = prefs.loadHidden()
        val hidden = sortedAll.filter { it.packageName in hiddenSet }

        val savedDock = prefs.loadDock()
        val dock = if (savedDock != null) {
            savedDock.mapNotNull { pkg -> byPackage[pkg]?.takeIf { pkg !in hiddenSet } }.toMutableList()
        } else {
            val seeded = DEFAULT_DOCK.mapNotNull { pkg -> byPackage[pkg]?.takeIf { pkg !in hiddenSet } }
                .take(DOCK_COLS)
                .toMutableList()
            if (seeded.size < DOCK_COLS) {
                for (app in sortedAll) {
                    if (seeded.size >= DOCK_COLS) break
                    if (app.packageName !in hiddenSet && seeded.none { it.packageName == app.packageName }) {
                        seeded += app
                    }
                }
            }
            if (seeded.isNotEmpty()) prefs.saveDock(seeded.map { it.packageName })
            seeded
        }

        val dockSet = dock.mapTo(HashSet()) { it.packageName }
        val remaining = sortedAll.filter { it.packageName !in dockSet && it.packageName !in hiddenSet }
        val savedGridOrder = prefs.loadGridOrder()
        val grid = if (savedGridOrder.isEmpty()) {
            remaining
        } else {
            val remainingMap = remaining.associateBy { it.packageName }
            val ordered = ArrayList<AppEntry>(remaining.size)
            val added = HashSet<String>()
            for (pkg in savedGridOrder) {
                val entry = remainingMap[pkg] ?: continue
                if (added.add(pkg)) ordered += entry
            }
            for (app in remaining) {
                if (added.add(app.packageName)) ordered += app
            }
            ordered
        }
        return AppListSplit(dock = dock, grid = grid, hidden = hidden)
    }

    fun openAppInfo(packageName: String) {
        runCatching {
            context.startActivity(
                Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName"))
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK),
            )
        }.onFailure {
            Log.w(TAG, "Failed to open app info for $packageName", it)
        }
    }

    fun uninstall(packageName: String) {
        runCatching {
            context.startActivity(
                Intent(Intent.ACTION_DELETE, Uri.parse("package:$packageName"))
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK),
            )
        }.onFailure {
            Log.w(TAG, "Failed to uninstall $packageName", it)
        }
    }

    fun launch(packageName: String) {
        val intent = pm.getLeanbackLaunchIntentForPackage(packageName)
            ?: pm.getLaunchIntentForPackage(packageName)
            ?: return
        prefs.markLaunched(packageName)
        runCatching {
            context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        }.onFailure {
            Log.w(TAG, "Failed to launch $packageName", it)
        }
    }

    fun openAndroidSettings() {
        runCatching {
            context.startActivity(
                Intent(Settings.ACTION_SETTINGS)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK),
            )
        }.onFailure {
            Log.w(TAG, "Failed to open Android settings", it)
        }
    }

    private fun resolveActivityCompat(intent: Intent, flags: Int): ResolveInfo? =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            pm.resolveActivity(intent, PackageManager.ResolveInfoFlags.of(flags.toLong()))
        } else {
            @Suppress("DEPRECATION")
            pm.resolveActivity(intent, flags)
        }

    private fun queryIntentActivitiesCompat(intent: Intent, flags: Int): List<ResolveInfo> =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            pm.queryIntentActivities(intent, PackageManager.ResolveInfoFlags.of(flags.toLong()))
        } else {
            @Suppress("DEPRECATION")
            pm.queryIntentActivities(intent, flags)
        }

    private fun getActivitiesCompat(packageName: String): List<ActivityCandidate> = runCatching {
        val info = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            pm.getPackageInfo(
                packageName,
                PackageManager.PackageInfoFlags.of(PackageManager.GET_ACTIVITIES.toLong()),
            )
        } else {
            @Suppress("DEPRECATION")
            pm.getPackageInfo(packageName, PackageManager.GET_ACTIVITIES)
        }
        info.activities.orEmpty().map { ai ->
            ActivityCandidate(
                packageName = ai.packageName,
                className = ai.name,
                exported = ai.exported,
                enabled = ai.enabled,
                permission = ai.permission,
            )
        }
    }.getOrDefault(emptyList())

    private fun resolvedHomePackage(): String? {
        val homeIntent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME)
        return resolveActivityCompat(homeIntent, PackageManager.MATCH_DEFAULT_ONLY)?.activityInfo?.packageName
    }

    fun isAerialViewsInstalled(): Boolean = runCatching {
        val info = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            pm.getApplicationInfo(
                AerialVideoController.PACKAGE_NAME,
                PackageManager.ApplicationInfoFlags.of(0L),
            )
        } else {
            @Suppress("DEPRECATION")
            pm.getApplicationInfo(AerialVideoController.PACKAGE_NAME, 0)
        }
        info.enabled
    }.getOrDefault(false)

    fun openAerialViewsStore(): Boolean {
        val pkg = AerialVideoController.PACKAGE_NAME
        val marketUri = Uri.parse("market://details?id=$pkg")
        val playWebUri = Uri.parse("https://play.google.com/store/apps/details?id=$pkg")
        val candidates = listOf(
            "PlayStore(market)" to Intent(Intent.ACTION_VIEW, marketUri).setPackage(PLAY_STORE_PACKAGE),
            "PlayStore(https)" to Intent(Intent.ACTION_VIEW, playWebUri).setPackage(PLAY_STORE_PACKAGE),
            "Market" to Intent(Intent.ACTION_VIEW, marketUri),
            "PlayStore(web)" to Intent(Intent.ACTION_VIEW, playWebUri),
            "GitHub(web)" to Intent(Intent.ACTION_VIEW, Uri.parse(AERIAL_VIEWS_GITHUB_URL)),
        )
        for ((name, intent) in candidates) {
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            val launched = runCatching {
                context.startActivity(intent)
                Log.i(TAG, "Opened Aerial Views store link via $name")
                true
            }.onFailure {
                Log.w(TAG, "Failed to open Aerial Views via $name", it)
            }.getOrDefault(false)
            if (launched) return true
        }
        return false
    }

    fun isSystemDefaultLauncher(): Boolean {
        val roleHeld = runCatching {
            context.getSystemService(RoleManager::class.java)?.isRoleHeld(RoleManager.ROLE_HOME) == true
        }.getOrDefault(false)
        return roleHeld || resolvedHomePackage() == context.packageName
    }

    fun isAccessibilityOverrideEnabled(): Boolean = HomeAccessibilityService.isEnabled(context)

    fun defaultLauncherMode(): Int = DefaultLauncherPolicy.computeMode(
        isSystemDefault = isSystemDefaultLauncher(),
        isAccessibilityEnabled = isAccessibilityOverrideEnabled(),
    )

    fun isDefaultLauncher(): Boolean = defaultLauncherMode() != NativeBridge.DEFAULT_LAUNCHER_NONE

    fun markRoleHomeRejected() {
        roleHomeRejected = true
    }

    fun canRequestHomeRole(): Boolean {
        if (roleHomeRejected) return false
        val roleManager = context.getSystemService(RoleManager::class.java) ?: return false
        val available = runCatching { roleManager.isRoleAvailable(RoleManager.ROLE_HOME) }.getOrDefault(false)
        if (!available) return false
        val intent = runCatching { roleManager.createRequestRoleIntent(RoleManager.ROLE_HOME) }.getOrNull()
            ?: return false
        val resolved = resolveActivityCompat(intent, PackageManager.MATCH_DEFAULT_ONLY) ?: return false
        return !DefaultLauncherPolicy.isFrameworkStub(resolved.activityInfo?.packageName, resolved.activityInfo?.name)
    }

    fun usesAccessibilityFallback(): Boolean = !isSystemDefaultLauncher() && !canRequestHomeRole()

    @Suppress("DEPRECATION")
    fun openDefaultLauncherSettings(activity: Activity, requestCode: Int): Boolean {
        if (isSystemDefaultLauncher()) {
            openHomeSettingsFallback()
            return false
        }
        if (!roleHomeRejected) {
            val roleManager = context.getSystemService(RoleManager::class.java)
            if (roleManager != null && runCatching { roleManager.isRoleAvailable(RoleManager.ROLE_HOME) }.getOrDefault(false)) {
                val intent = runCatching { roleManager.createRequestRoleIntent(RoleManager.ROLE_HOME) }.getOrNull()
                val resolved = intent?.let { resolveActivityCompat(it, PackageManager.MATCH_DEFAULT_ONLY) }
                if (
                    intent != null &&
                    resolved != null &&
                    !DefaultLauncherPolicy.isFrameworkStub(resolved.activityInfo?.packageName, resolved.activityInfo?.name)
                ) {
                    val started = runCatching {
                        activity.startActivityForResult(intent, requestCode)
                        Log.i(TAG, "Opened default launcher settings via RoleManager.ROLE_HOME")
                        true
                    }.onFailure {
                        Log.w(TAG, "RoleManager.ROLE_HOME request failed, falling back", it)
                    }.getOrDefault(false)
                    if (started) return true
                } else {
                    Log.i(TAG, "RoleManager.ROLE_HOME unavailable or resolved to stub (${resolved?.activityInfo?.packageName}/${resolved?.activityInfo?.name})")
                }
            }
            roleHomeRejected = true
        }
        openAccessibilitySettings()
        return false
    }

    private fun launchImplicitNonStub(name: String, intent: Intent): Boolean {
        val matches = queryIntentActivitiesCompat(intent, PackageManager.MATCH_DEFAULT_ONLY)
        for (info in matches) {
            val ai = info.activityInfo ?: continue
            val candidate = ActivityCandidate(
                packageName = ai.packageName,
                className = ai.name,
                exported = ai.exported,
                enabled = ai.enabled,
                permission = ai.permission,
            )
            if (!DefaultLauncherPolicy.isLaunchableRealActivity(candidate)) continue
            val target = Intent(intent).apply {
                component = ComponentName(ai.packageName, ai.name)
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            val launched = runCatching {
                context.startActivity(target)
                Log.i(TAG, "Opened $name via ${ai.packageName}/${ai.name}")
                true
            }.onFailure {
                Log.w(TAG, "Failed to open $name via ${ai.packageName}/${ai.name}", it)
            }.getOrDefault(false)
            if (launched) return true
        }
        return false
    }

    private fun launchExplicitComponent(name: String, pkg: String, cls: String): Boolean {
        val intent = Intent().apply {
            component = ComponentName(pkg, cls)
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        // Use flag 0 so explicit TvSettings activities without an intent-filter/CATEGORY_DEFAULT resolve.
        val resolved = resolveActivityCompat(intent, 0) ?: return false
        val ai = resolved.activityInfo ?: return false
        val candidate = ActivityCandidate(
            packageName = ai.packageName,
            className = ai.name,
            exported = ai.exported,
            enabled = ai.enabled,
            permission = ai.permission,
        )
        if (!DefaultLauncherPolicy.isLaunchableRealActivity(candidate)) return false
        return runCatching {
            context.startActivity(intent)
            Log.i(TAG, "Opened $name via ${ai.packageName}/${ai.name}")
            true
        }.onFailure {
            Log.w(TAG, "Failed to open $name via ${ai.packageName}/${ai.name}", it)
        }.getOrDefault(false)
    }

    fun openAccessibilitySettings() {
        if (launchImplicitNonStub("ACTION_ACCESSIBILITY_SETTINGS", Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS))) {
            return
        }
        val explicitCandidates = listOf(
            Triple("TvSettings.system.AccessibilityActivity", "com.android.tv.settings", "com.android.tv.settings.system.AccessibilityActivity"),
            Triple("TvSettings.oemlink.AccessibilitySettingsActivity", "com.android.tv.settings", "com.android.tv.settings.oemlink.AccessibilitySettingsActivity"),
            Triple("TvSettings.accessibility.AccessibilityActivity", "com.android.tv.settings", "com.android.tv.settings.accessibility.AccessibilityActivity"),
            Triple("TvSettings.device.accessibility.AccessibilityActivity", "com.android.tv.settings", "com.android.tv.settings.device.accessibility.AccessibilityActivity"),
        )
        for ((name, pkg, cls) in explicitCandidates) {
            if (launchExplicitComponent(name, pkg, cls)) return
        }
        val settingsPackages = LinkedHashSet<String>()
        for (info in queryIntentActivitiesCompat(Intent(Settings.ACTION_SETTINGS), PackageManager.MATCH_DEFAULT_ONLY)) {
            val ai = info.activityInfo ?: continue
            if (!DefaultLauncherPolicy.isFrameworkStub(ai.packageName, ai.name)) {
                settingsPackages.add(ai.packageName)
            }
        }
        settingsPackages.add("com.android.tv.settings")
        for (pkg in settingsPackages) {
            val picked = DefaultLauncherPolicy.pickAccessibilityActivity(getActivitiesCompat(pkg)) ?: continue
            if (launchExplicitComponent("DynamicAccessibility($pkg)", picked.packageName, picked.className)) return
        }
        if (launchImplicitNonStub("ACTION_SETTINGS", Intent(Settings.ACTION_SETTINGS))) {
            return
        }
        runCatching {
            context.startActivity(Intent(Settings.ACTION_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            Log.i(TAG, "Opened Accessibility fallback via raw ACTION_SETTINGS")
        }.onFailure {
            Log.w(TAG, "Failed to open Accessibility fallback via raw ACTION_SETTINGS", it)
        }
    }

    fun openHomeSettingsFallback() {
        val candidates = listOf(
            "ACTION_HOME_SETTINGS" to Intent(Settings.ACTION_HOME_SETTINGS),
            "ACTION_MANAGE_DEFAULT_APPS_SETTINGS" to Intent(Settings.ACTION_MANAGE_DEFAULT_APPS_SETTINGS),
            "ACTION_APPLICATION_DETAILS_SETTINGS(self)" to Intent(
                Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                Uri.parse("package:${context.packageName}"),
            ),
            "ACTION_SETTINGS" to Intent(Settings.ACTION_SETTINGS),
        )
        for ((name, intent) in candidates) {
            if (launchImplicitNonStub(name, intent)) return
        }
        runCatching {
            context.startActivity(Intent(Settings.ACTION_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            Log.i(TAG, "Opened default launcher fallback via raw ACTION_SETTINGS")
        }.onFailure {
            Log.w(TAG, "Failed to open default launcher fallback via raw ACTION_SETTINGS", it)
        }
    }

    fun loadProjectivyPackMap(): Map<String, String> {
        val installed = runCatching { pm.getPackageInfo(PROJECTIVY_PACK, 0) }.isSuccess
        if (!installed) return emptyMap()
        return runCatching {
            val res = pm.getResourcesForApplication(PROJECTIVY_PACK)
            val id = res.getIdentifier("appfilter", "xml", PROJECTIVY_PACK)
            if (id == 0) return@runCatching emptyMap()
            val byApp = LinkedHashMap<String, String>()
            val parser = res.getXml(id)
            while (parser.next() != XmlPullParser.END_DOCUMENT) {
                if (parser.eventType != XmlPullParser.START_TAG || parser.name != "item") continue
                val component = parser.getAttributeValue(null, "component") ?: continue
                val drawable = parser.getAttributeValue(null, "drawable") ?: continue
                val inside = component.substringAfter("ComponentInfo{", "").substringBefore("}")
                val app = inside.substringBefore('/').takeIf { it.isNotEmpty() } ?: continue
                byApp.putIfAbsent(app, drawable)
            }
            parser.close()
            byApp
        }.getOrDefault(emptyMap())
    }

    fun getOrLoadArt(packageName: String, packMap: Map<String, String>): EncodedTileArt? {
        artCache.get(packageName)?.let { return it }
        val encoded = decodeArt(packageName, packMap) ?: return null
        artCache.put(packageName, encoded)
        return encoded
    }

    fun getCachedArt(packageName: String): EncodedTileArt? = artCache.get(packageName)

    fun forget(packageName: String) {
        artCache.remove(packageName)
    }

    fun trimMemory() {
        artCache.trimToSize(artCache.maxSize() / 2)
    }

    private fun decodeArt(packageName: String, packMap: Map<String, String>): EncodedTileArt? {
        val packEntry = packMap[packageName]
        val packBitmap = packEntry?.let { loadPackDrawable(it) }
        val bitmap: Bitmap
        val fill: Boolean

        if (packBitmap != null) {
            bitmap = packBitmap
            fill = false
        } else {
            val banner = loadBanner(packageName)
            if (banner != null) {
                bitmap = banner
                fill = true
            } else {
                val icon = loadIconArtwork(packageName) ?: return null
                bitmap = icon
                fill = false
            }
        }

        val accent = extractAccentColor(bitmap)
        val rgba = bitmapToRgba(bitmap)
        val w = bitmap.width
        val h = bitmap.height
        bitmap.recycle()
        return EncodedTileArt(
            packageName = packageName,
            rgba = rgba,
            width = w,
            height = h,
            fill = fill,
            accentArgb = accent,
        )
    }

    private fun loadPackDrawable(name: String): Bitmap? = runCatching {
        val res = pm.getResourcesForApplication(PROJECTIVY_PACK)
        val id = res.getIdentifier(name, "drawable", PROJECTIVY_PACK).takeIf { it != 0 } ?: return null
        val drawable = runCatching { res.getDrawableForDensity(id, DisplayMetrics.DENSITY_XXXHIGH, null) }
            .getOrNull() ?: res.getDrawable(id, null)
        val w = drawable.intrinsicWidth.takeIf { it > 0 } ?: 384
        val h = drawable.intrinsicHeight.takeIf { it > 0 } ?: 384
        trimAndFit(drawableToBitmap(drawable, w.coerceAtMost(512), h.coerceAtMost(512)), LOGO_MAX_W, LOGO_MAX_H)
    }.getOrNull()

    private fun loadBanner(packageName: String): Bitmap? = try {
        val comp = (pm.getLeanbackLaunchIntentForPackage(packageName)
            ?: pm.getLaunchIntentForPackage(packageName))?.component
        val drawable = comp?.let { runCatching { pm.getActivityBanner(it) }.getOrNull() }
            ?: pm.getApplicationBanner(packageName)
            ?: return null
        val dw = drawable.intrinsicWidth.takeIf { it > 0 } ?: BANNER_MAX_W
        val dh = drawable.intrinsicHeight.takeIf { it > 0 } ?: BANNER_MAX_H
        val (tw, th) = coverSize(dw, dh, BANNER_MAX_W, BANNER_MAX_H)
        drawableToBitmap(drawable, tw, th)
    } catch (_: PackageManager.NameNotFoundException) {
        null
    }

    private fun loadIconArtwork(packageName: String): Bitmap? = try {
        val info = pm.getApplicationInfo(packageName, 0)
        val drawable = runCatching {
            pm.getResourcesForApplication(info)
                .getDrawableForDensity(info.icon, DisplayMetrics.DENSITY_XXXHIGH, null)
        }.getOrNull() ?: pm.getApplicationIcon(info)
        val art = (drawable as? AdaptiveIconDrawable)?.foreground ?: drawable
        trimAndFit(drawableToBitmap(art, ICON_RAW_SIZE, ICON_RAW_SIZE), LOGO_MAX_W, LOGO_MAX_H)
    } catch (_: PackageManager.NameNotFoundException) {
        null
    }

    private fun trimAndFit(src: Bitmap, maxW: Int, maxH: Int): Bitmap {
        val trimmed = trimTransparent(src)
        if (trimmed !== src) src.recycle()
        val (fw, fh) = fitSize(trimmed.width, trimmed.height, maxW, maxH)
        if (fw == trimmed.width && fh == trimmed.height) return trimmed
        val scaled = Bitmap.createScaledBitmap(trimmed, fw, fh, true)
        if (scaled !== trimmed) trimmed.recycle()
        return scaled
    }

    private fun trimTransparent(src: Bitmap): Bitmap {
        val w = src.width
        val h = src.height
        val pixels = IntArray(w * h)
        src.getPixels(pixels, 0, w, 0, 0, w, h)
        var left = w
        var top = h
        var right = -1
        var bottom = -1
        for (y in 0 until h) {
            val row = y * w
            for (x in 0 until w) {
                if ((pixels[row + x] ushr 24) > 12) {
                    if (x < left) left = x
                    if (x > right) right = x
                    if (y < top) top = y
                    if (y > bottom) bottom = y
                }
            }
        }
        if (right < left || bottom < top) return src
        return Bitmap.createBitmap(src, left, top, right - left + 1, bottom - top + 1)
    }

    private fun coverSize(srcW: Int, srcH: Int, dstW: Int, dstH: Int): Pair<Int, Int> {
        val scale = max(dstW.toFloat() / srcW, dstH.toFloat() / srcH).coerceAtMost(1f)
        val w = (srcW * scale).roundToInt().coerceAtLeast(1)
        val h = (srcH * scale).roundToInt().coerceAtLeast(1)
        return w to h
    }

    private fun fitSize(srcW: Int, srcH: Int, maxW: Int, maxH: Int): Pair<Int, Int> {
        val scale = min(maxW.toFloat() / srcW, maxH.toFloat() / srcH).coerceAtMost(1f)
        val w = (srcW * scale).roundToInt().coerceAtLeast(1)
        val h = (srcH * scale).roundToInt().coerceAtLeast(1)
        return w to h
    }

    companion object {
        private const val TAG = "ZLauncher"
        private const val PROJECTIVY_PACK = "dev.projectivy.blueprint.app"
        private const val PLAY_STORE_PACKAGE = "com.android.vending"
        private const val AERIAL_VIEWS_GITHUB_URL = "https://github.com/theothernt/AerialViews/releases"
        private const val DOCK_COLS = 6
        private const val BANNER_MAX_W = 292
        private const val BANNER_MAX_H = 176
        private const val LOGO_MAX_W = 224
        private const val LOGO_MAX_H = 120
        private const val ICON_RAW_SIZE = 256

        private val DEFAULT_DOCK = listOf(
            "com.google.android.youtube.tv",
            "com.netflix.ninja",
            "com.amazon.amazonvideo.livingroom",
            "com.disney.disneyplus",
            "com.wbd.stream",
            "com.hulu.livingroomplus",
            "com.plexapp.android",
            "com.spotify.tv.android",
        )

        fun drawableToBitmap(drawable: Drawable, width: Int, height: Int): Bitmap {
            val bitmap = Bitmap.createBitmap(width.coerceAtLeast(1), height.coerceAtLeast(1), Bitmap.Config.ARGB_8888)
            val canvas = Canvas(bitmap)
            drawable.setBounds(0, 0, canvas.width, canvas.height)
            drawable.draw(canvas)
            return bitmap
        }

        fun bitmapToRgba(bitmap: Bitmap): ByteArray {
            val rgbaBitmap = if (bitmap.config == Bitmap.Config.ARGB_8888) {
                bitmap
            } else {
                bitmap.copy(Bitmap.Config.ARGB_8888, false)
            }
            val bytes = ByteArray(rgbaBitmap.width * rgbaBitmap.height * 4)
            rgbaBitmap.copyPixelsToBuffer(ByteBuffer.wrap(bytes))
            if (rgbaBitmap !== bitmap) rgbaBitmap.recycle()
            return bytes
        }

        /** Port of MonLauncher's AccentColor.kt sampled at half resolution for speed. */
        private fun extractAccentColor(bitmap: Bitmap): Int {
            val srcW = bitmap.width
            val srcH = bitmap.height
            if (srcW < 6 || srcH < 6) return WHITE
            val full = IntArray(srcW * srcH)
            bitmap.getPixels(full, 0, srcW, 0, 0, srcW, srcH)
            val w = srcW / 2
            val h = srcH / 2
            val pixels = IntArray(w * h) { i ->
                val x = (i % w) * 2
                val y = (i / w) * 2
                full[y * srcW + x]
            }
            return accentColor(pixels, w, h)
        }

        private const val WHITE = 0xFFFFFFFF.toInt()
        private const val HUES = 24
        private const val STEP = 10
        private const val FLAT = 24
        private const val SAME_COLOR = 32
        private const val COLORFUL = 48
        private const val TINTED = 10
        private const val MIN_LUMINANCE = 0.2
        private val LINEAR = DoubleArray(256) { (it / 255.0).pow(2.2) }

        private class Average {
            var weight = 0.0
            private var red = 0.0
            private var green = 0.0
            private var blue = 0.0

            fun add(p: Int, w: Double) {
                weight += w
                red += w * r(p)
                green += w * g(p)
                blue += w * b(p)
            }

            fun add(other: Average) {
                weight += other.weight
                red += other.red
                green += other.green
                blue += other.blue
            }

            val color get() = rgb(red / weight, green / weight, blue / weight)
        }

        private fun accentColor(pixels: IntArray, width: Int, height: Int): Int {
            if (width < 3 || height < 3) return WHITE
            val background = backgroundMask(pixels, width, height)
            val edge = commonEdgeColor(pixels, width, height)
            val edgeHue = edge?.takeIf { chroma(it) >= COLORFUL }?.let(::hue)

            val hues = Array(HUES) { Average() }
            val light = Average()
            val dark = Average()
            var opaque = 0
            var inside = 0
            var colored = 0
            for (y in 1 until height - 1) {
                for (x in 1 until width - 1) {
                    val i = y * width + x
                    val p = pixels[i]
                    if (!isOpaque(p)) continue
                    opaque++
                    if (background[i] || (edge != null && distance(p, edge) < SAME_COLOR)) continue
                    inside++
                    val flat = distance(p, pixels[i + 1]) <= FLAT && distance(p, pixels[i + width]) <= FLAT
                    val c = chroma(p)
                    if (c < COLORFUL) {
                        if (flat) (if (luminance(p) > 0.4) light else dark).add(p, 1.0)
                        continue
                    }
                    if (!flat && edgeHue != null && hueDistance(hue(p), edgeHue) < 0.08) continue
                    colored++
                    val strength = c / 255.0
                    hues[(hue(p) * HUES).toInt().coerceIn(0, HUES - 1)].add(p, strength * strength * if (flat) 4 else 1)
                }
            }

            val enough = max(4, opaque / 500)
            if (colored >= enough && colored >= inside * 0.01) {
                val sums = hues.indices.map { idx ->
                    Average().apply {
                        for (d in -1..1) add(hues[(idx + d + HUES) % HUES])
                    }
                }
                return readable(sums.maxBy { it.weight }.color)
            }
            val shade = if (light.weight >= dark.weight) light else dark
            if (shade === dark && shade.weight >= enough && chroma(shade.color) >= TINTED) return vivid(shade.color)
            if (light.weight >= enough) return readable(light.color)
            return if (edgeHue != null) readable(edge) else WHITE
        }

        private fun backgroundMask(pixels: IntArray, width: Int, height: Int): BooleanArray {
            val mask = BooleanArray(pixels.size)
            val queue = IntArray(pixels.size)
            var end = 0
            fun add(i: Int) {
                if (!mask[i] && isOpaque(pixels[i])) {
                    mask[i] = true
                    queue[end++] = i
                }
            }
            for (x in 0 until width) {
                add(x)
                add((height - 1) * width + x)
            }
            for (y in 0 until height) {
                add(y * width)
                add(y * width + width - 1)
            }
            var next = 0
            while (next < end) {
                val i = queue[next++]
                val x = i % width
                if (x > 0 && distance(pixels[i], pixels[i - 1]) <= STEP) add(i - 1)
                if (x < width - 1 && distance(pixels[i], pixels[i + 1]) <= STEP) add(i + 1)
                if (i >= width && distance(pixels[i], pixels[i - width]) <= STEP) add(i - width)
                if (i < width * (height - 1) && distance(pixels[i], pixels[i + width]) <= STEP) add(i + width)
            }
            return mask
        }

        private fun commonEdgeColor(pixels: IntArray, width: Int, height: Int): Int? {
            val counts = HashMap<Int, IntArray>()
            fun count(p: Int) {
                if (!isOpaque(p)) return
                val key = ((r(p) shr 5) shl 6) or ((g(p) shr 5) shl 3) or (b(p) shr 5)
                val sum = counts.getOrPut(key) { IntArray(4) }
                sum[0]++
                sum[1] += r(p)
                sum[2] += g(p)
                sum[3] += b(p)
            }
            for (x in 0 until width) {
                count(pixels[x])
                count(pixels[(height - 1) * width + x])
            }
            for (y in 1 until height - 1) {
                count(pixels[y * width])
                count(pixels[y * width + width - 1])
            }
            val sum = counts.values.maxByOrNull { it[0] } ?: return null
            return rgb(sum[1].toDouble() / sum[0], sum[2].toDouble() / sum[0], sum[3].toDouble() / sum[0])
        }

        private fun readable(color: Int): Int {
            var mixed = color
            val brightest = 255.0 / max(1, max(r(color), max(g(color), b(color))))
            var step = 0
            while (luminance(mixed) < MIN_LUMINANCE && step < 50) {
                step++
                val gain = 1 + (brightest - 1) * min(step / 25.0, 1.0)
                val white = max(step - 25, 0) / 25.0
                fun lift(v: Int) = v * gain + (255 - v * gain) * white
                mixed = rgb(lift(r(color)), lift(g(color)), lift(b(color)))
            }
            return mixed
        }

        private fun vivid(color: Int): Int {
            val strongest = max(r(color), max(g(color), b(color)))
            val spread = 110.0 / chroma(color)
            fun lift(v: Int) = 225 - (strongest - v) * spread
            return readable(rgb(lift(r(color)), lift(g(color)), lift(b(color))))
        }

        private fun r(p: Int) = (p shr 16) and 0xFF
        private fun g(p: Int) = (p shr 8) and 0xFF
        private fun b(p: Int) = p and 0xFF
        private fun isOpaque(p: Int) = (p ushr 24) > 200
        private fun rgb(r: Double, g: Double, b: Double) =
            (0xFF shl 24) or (r.roundToInt().coerceIn(0, 255) shl 16) or
                (g.roundToInt().coerceIn(0, 255) shl 8) or b.roundToInt().coerceIn(0, 255)
        private fun distance(a: Int, b: Int) = max(abs(r(a) - r(b)), max(abs(g(a) - g(b)), abs(b(a) - b(b))))
        private fun chroma(p: Int) = max(r(p), max(g(p), b(p))) - min(r(p), min(g(p), b(p)))
        private fun hue(p: Int): Double {
            val c = chroma(p).toDouble()
            val sixth = when (max(r(p), max(g(p), b(p)))) {
                r(p) -> ((g(p) - b(p)) / c + 6) % 6
                g(p) -> (b(p) - r(p)) / c + 2
                else -> (r(p) - g(p)) / c + 4
            }
            return sixth / 6
        }
        private fun hueDistance(a: Double, b: Double) = abs(a - b).let { min(it, 1 - it) }
        private fun luminance(p: Int) = 0.2126 * LINEAR[r(p)] + 0.7152 * LINEAR[g(p)] + 0.0722 * LINEAR[b(p)]
    }
}
