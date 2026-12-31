package com.eduzapa.zlauncher

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Log
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import kotlin.math.min
import kotlin.math.roundToInt

class StaticWallpaperController(
    context: Context,
    private val prefs: StatePrefs,
    private val scope: CoroutineScope,
    private val onSubmitWallpaper: (rgba: ByteArray, width: Int, height: Int, crossfade: Boolean) -> Unit,
    private val onStatusChanged: (status: String, packCount: Int) -> Unit,
) {
    private data class WallpaperItem(
        val id: String,
        val title: String,
        val fileName: String?,
        val localFile: File?,
    )

    private val appContext = context.applicationContext
    private val packDir = File(appContext.filesDir, "static_pack")
    private val manifestFile = File(packDir, "manifest.json")

    private var needsUpload = true
    private var needsSync = true
    private var active = false
    private var resumed = false
    private var rotateIntervalMin = 5
    private var currentId: String = prefs.loadStaticWallpaperId()
    private var items: List<WallpaperItem> = listOf(builtInItem())

    @Volatile private var targetW = DEFAULT_TARGET_W
    @Volatile private var targetH = DEFAULT_TARGET_H

    private var syncJob: Job? = null
    private var rotateJob: Job? = null
    private var decodeJob: Job? = null

    fun setSurfaceSize(width: Int, height: Int, maxW: Int = MAX_TARGET_W, maxH: Int = MAX_TARGET_H) {
        if (width <= 0 || height <= 0) return
        val capW = maxW.coerceIn(MIN_TARGET_W, MAX_TARGET_W)
        val capH = maxH.coerceIn(MIN_TARGET_H, MAX_TARGET_H)
        val newW = width.coerceIn(MIN_TARGET_W, capW)
        val newH = height.coerceIn(MIN_TARGET_H, capH)
        if (newW == targetW && newH == targetH) return
        targetW = newW
        targetH = newH
        Log.i(TAG, "Static wallpaper decode target set to ${targetW}x${targetH}")
    }

    fun getCachedPackCount(): Int = loadLocalInventory().size

    fun activate() {
        if (active) {
            if (needsUpload) uploadItemAsync(resolveCurrentItem(), crossfade = false)
            if (needsSync) ensurePackDownloaded()
            return
        }
        decodeJob?.cancel()
        active = true
        items = loadLocalInventory()
        val chosen = resolveCurrentItem()
        currentId = chosen.id
        uploadItemAsync(chosen, crossfade = false)
        if (items.size > 1) {
            onStatusChanged(packCountStatus(items.size), items.size)
        } else {
            onStatusChanged("Conectando…", items.size)
        }
        ensurePackDownloaded()
        scheduleRotation()
    }

    fun deactivate() {
        active = false
        needsSync = true
        onStop()
    }

    fun onStop() {
        onPause()
        syncJob?.cancel()
        syncJob = null
        decodeJob?.cancel()
        decodeJob = null
    }

    fun onResume() {
        resumed = true
        if (active) scheduleRotation()
    }

    fun onPause() {
        resumed = false
        rotateJob?.cancel()
        rotateJob = null
    }

    fun onDestroy() {
        deactivate()
    }

    fun setRotationIntervalMin(minutes: Int) {
        rotateIntervalMin = minutes
        if (active && resumed) {
            scheduleRotation()
        }
    }

    fun nextWallpaper(crossfade: Boolean = true) {
        if (!active) return
        if (items.size <= 1) {
            if (syncJob?.isActive != true) {
                onStatusChanged("Conectando…", items.size)
                ensurePackDownloaded()
            }
            return
        }
        val curIdx = items.indexOfFirst { it.id == currentId }.takeIf { it >= 0 } ?: 0
        val next = items[(curIdx + 1) % items.size]
        currentId = next.id
        prefs.saveStaticWallpaperId(next.id)
        uploadItemAsync(next, crossfade = crossfade)
        scheduleRotation()
    }

    fun reuploadCurrent() {
        needsUpload = true
        if (decodeJob?.isActive == true) return
        if (active) {
            val item = resolveCurrentItem()
            uploadItemAsync(item, crossfade = false)
        } else {
            uploadBuiltInFallback()
        }
    }

    fun uploadBuiltInFallback() {
        decodeJob?.cancel()
        val reqW = targetW
        val reqH = targetH
        decodeJob = scope.launch(Dispatchers.IO) {
            runCatching {
                // Same screen-sized decode as Static mode: never upscale a subsampled copy.
                val decoded = decodeAdaptive(builtInItem(), reqW, reqH)
                if (isActive) onSubmitWallpaper(decoded.rgba, decoded.width, decoded.height, false)
            }.onFailure {
                if (it is CancellationException) throw it
                Log.w(TAG, "Failed to decode built-in wallpaper fallback", it)
            }
        }
    }

    private fun scheduleRotation() {
        rotateJob?.cancel()
        rotateJob = null
        if (!active || !resumed || rotateIntervalMin <= 0 || items.size <= 1) return
        val intervalMs = rotateIntervalMin * 60_000L
        rotateJob = scope.launch {
            while (isActive && active && resumed) {
                delay(intervalMs)
                if (active && resumed && items.size > 1) {
                    nextWallpaper(crossfade = true)
                }
            }
        }
    }

    private fun resolveCurrentItem(): WallpaperItem =
        items.firstOrNull { it.id == currentId } ?: items.first()

    private fun uploadItemAsync(item: WallpaperItem, crossfade: Boolean) {
        decodeJob?.cancel()
        needsUpload = true
        val reqW = targetW
        val reqH = targetH
        decodeJob = scope.launch(Dispatchers.IO) {
            val decoded = runCatching { decodeAdaptive(item, reqW, reqH) }
                .onFailure {
                    if (it is CancellationException) throw it
                    Log.w(TAG, "Failed to decode static wallpaper ${item.id}", it)
                }
                .getOrNull() ?: return@launch
            if (!isActive) return@launch
            onSubmitWallpaper(decoded.rgba, decoded.width, decoded.height, crossfade)
            withContext(Dispatchers.Main.immediate) { needsUpload = false }
        }
    }

    private fun ensurePackDownloaded() {
        if (syncJob?.isActive == true) return
        needsSync = true
        syncJob = scope.launch {
            val wasBuiltIn = currentId.isEmpty() || currentId == BUILTIN_ID
            try {
                val manifestBytes = withContext(Dispatchers.IO) {
                    downloadBytes(MANIFEST_URL)
                }
                val manifestText = manifestBytes.toString(Charsets.UTF_8)
                val entries = parseManifest(manifestText)
                if (entries.isEmpty()) {
                    throw IOException("Empty static wallpaper manifest")
                }

                withContext(Dispatchers.IO) {
                    if (!packDir.exists() && !packDir.mkdirs()) {
                        throw IOException("Failed to create ${packDir.absolutePath}")
                    }
                }

                val missing = entries.filter { !isValidCachedFile(File(packDir, it.fileName)) }
                if (missing.isEmpty()) {
                    withContext(Dispatchers.IO) { writeFileAtomic(manifestFile, manifestBytes) }
                    items = listOf(builtInItem()) + entries.map {
                        WallpaperItem(it.id, it.title, it.fileName, File(packDir, it.fileName))
                    }
                    needsSync = false
                    if (wasBuiltIn && items.size > 1) {
                        val first = items[1]
                        currentId = first.id
                        prefs.saveStaticWallpaperId(first.id)
                        uploadItemAsync(first, crossfade = true)
                    }
                    onStatusChanged(packCountStatus(items.size), items.size)
                    scheduleRotation()
                    return@launch
                }

                var autoSwitched = !wasBuiltIn
                for ((idx, entry) in missing.withIndex()) {
                    if (!isActive || !active) return@launch
                    onStatusChanged("Descargando (${idx + 1}/${missing.size})…", items.size)
                    val targetFile = File(packDir, entry.fileName)
                    withContext(Dispatchers.IO) {
                        val data = downloadBytes(BASE_URL + entry.fileName)
                        if (data.size < MIN_VALID_FILE_BYTES) {
                            throw IOException("Downloaded file too small: ${entry.fileName} (${data.size} B)")
                        }
                        writeFileAtomic(targetFile, data)
                    }
                    Log.i(TAG, "Downloaded static wallpaper ${entry.fileName} (${idx + 1}/${missing.size})")

                    if (!autoSwitched && active) {
                        autoSwitched = true
                        val firstItem = WallpaperItem(entry.id, entry.title, entry.fileName, targetFile)
                        items = buildCurrentList(entries)
                        currentId = firstItem.id
                        prefs.saveStaticWallpaperId(firstItem.id)
                        uploadItemAsync(firstItem, crossfade = true)
                    }
                }

                withContext(Dispatchers.IO) { writeFileAtomic(manifestFile, manifestBytes) }
                items = buildCurrentList(entries)
                needsSync = false
                onStatusChanged(packCountStatus(items.size), items.size)
                scheduleRotation()
                Log.i(TAG, "Static Pack ready: ${items.size} wallpapers")
            } catch (ce: CancellationException) {
                throw ce
            } catch (e: Exception) {
                Log.w(TAG, "Static Pack sync failed: ${e.message}")
                val cached = loadLocalInventory()
                items = cached
                if (cached.size > 1) {
                    onStatusChanged(packCountStatus(cached.size), cached.size)
                } else {
                    onStatusChanged("Sin conexión · 1 foto", cached.size)
                }
            }
        }
    }

    private fun buildCurrentList(entries: List<ManifestEntry>): List<WallpaperItem> {
        val list = ArrayList<WallpaperItem>(entries.size + 1)
        list.add(builtInItem())
        for (entry in entries) {
            val f = File(packDir, entry.fileName)
            if (isValidCachedFile(f)) {
                list.add(WallpaperItem(entry.id, entry.title, entry.fileName, f))
            }
        }
        return list
    }

    private fun loadLocalInventory(): List<WallpaperItem> {
        val list = ArrayList<WallpaperItem>()
        list.add(builtInItem())
        if (!manifestFile.exists()) return list
        val entries = runCatching { parseManifest(manifestFile.readText(Charsets.UTF_8)) }
            .getOrDefault(emptyList())
        for (entry in entries) {
            val file = File(packDir, entry.fileName)
            if (isValidCachedFile(file)) {
                list.add(WallpaperItem(entry.id, entry.title, entry.fileName, file))
            }
        }
        return list
    }

    private fun parseManifest(jsonText: String): List<ManifestEntry> {
        val root = JSONObject(jsonText)
        val arr: JSONArray = root.optJSONArray("wallpapers") ?: return emptyList()
        val result = ArrayList<ManifestEntry>(arr.length())
        for (i in 0 until arr.length()) {
            val obj = arr.optJSONObject(i) ?: continue
            val id = obj.optString("id").trim()
            val title = obj.optString("title").trim().ifEmpty { id }
            val fileName = obj.optString("file").trim()
            if (id.isEmpty() || !isSafeFileName(fileName)) continue
            result.add(ManifestEntry(id, title, fileName))
        }
        return result
    }

    private fun isSafeFileName(name: String): Boolean {
        if (name.isEmpty()) return false
        if (name.contains('/') || name.contains('\\') || name.contains("..")) return false
        return ALLOWED_EXTS.any { name.endsWith(it, ignoreCase = true) }
    }

    private fun isValidCachedFile(file: File): Boolean =
        file.isFile && file.length() >= MIN_VALID_FILE_BYTES

    private fun downloadBytes(urlString: String): ByteArray {
        val conn = (URL(urlString).openConnection() as HttpURLConnection).apply {
            requestMethod = "GET"
            instanceFollowRedirects = true
            connectTimeout = CONNECT_TIMEOUT_MS
            readTimeout = READ_TIMEOUT_MS
            setRequestProperty("Accept", "application/json, image/*")
            setRequestProperty("User-Agent", "Z-Launcher/AndroidTV")
        }
        return try {
            val code = conn.responseCode
            if (code !in 200..299) {
                throw IOException("HTTP $code for $urlString")
            }
            conn.inputStream.use { it.readBytes() }
        } finally {
            conn.disconnect()
        }
    }

    private fun writeFileAtomic(dest: File, bytes: ByteArray) {
        val parent = dest.parentFile ?: throw IOException("No parent dir for ${dest.absolutePath}")
        if (!parent.exists() && !parent.mkdirs()) {
            throw IOException("Could not create ${parent.absolutePath}")
        }
        val tmp = File(parent, "${dest.name}.tmp")
        try {
            tmp.outputStream().use { out ->
                out.write(bytes)
                out.flush()
            }
            if (dest.exists() && !dest.delete()) {
                throw IOException("Could not replace ${dest.absolutePath}")
            }
            if (!tmp.renameTo(dest)) {
                throw IOException("Could not rename ${tmp.absolutePath} to ${dest.absolutePath}")
            }
        } catch (e: Exception) {
            runCatching { tmp.delete() }
            throw e
        }
    }

    private fun decodeAdaptive(item: WallpaperItem, reqW: Int, reqH: Int): DecodedImage {
        // inScaled=false: res/raw has no density qualifier, so decodeResource would otherwise
        // treat the JPEG as mdpi and upscale it to the TV density before we downscale it again.
        val boundsOpts = BitmapFactory.Options().apply {
            inJustDecodeBounds = true
            inScaled = false
        }
        val local = item.localFile
        if (local != null) {
            BitmapFactory.decodeFile(local.absolutePath, boundsOpts)
        } else {
            BitmapFactory.decodeResource(appContext.resources, R.raw.default_wallpaper, boundsOpts)
        }
        val outW = boundsOpts.outWidth
        val outH = boundsOpts.outHeight
        if (outW <= 0 || outH <= 0) {
            throw IOException("Invalid image bounds for ${item.id}")
        }

        var sampleSize = 1
        while ((outW / (sampleSize * 2)) >= reqW && (outH / (sampleSize * 2)) >= reqH) {
            sampleSize *= 2
        }

        val decodeOpts = BitmapFactory.Options().apply {
            inSampleSize = sampleSize
            inScaled = false
            inPreferredConfig = Bitmap.Config.ARGB_8888
        }
        val decoded = if (local != null) {
            BitmapFactory.decodeFile(local.absolutePath, decodeOpts)
        } else {
            BitmapFactory.decodeResource(appContext.resources, R.raw.default_wallpaper, decodeOpts)
        } ?: throw IOException("BitmapFactory returned null for ${item.id}")

        val finalBmp = if (decoded.width > reqW || decoded.height > reqH) {
            val scale = min(reqW.toFloat() / decoded.width, reqH.toFloat() / decoded.height)
            val scaledW = (decoded.width * scale).roundToInt().coerceAtLeast(1)
            val scaledH = (decoded.height * scale).roundToInt().coerceAtLeast(1)
            val scaled = Bitmap.createScaledBitmap(decoded, scaledW, scaledH, true)
            if (scaled !== decoded) decoded.recycle()
            scaled
        } else {
            decoded
        }

        val rgba = AppCatalog.bitmapToRgba(finalBmp)
        val w = finalBmp.width
        val h = finalBmp.height
        finalBmp.recycle()
        Log.i(TAG, "Decoded static wallpaper ${item.id} (${w}x${h}, sample=$sampleSize)")
        return DecodedImage(rgba, w, h)
    }

    private fun builtInItem(): WallpaperItem = WallpaperItem(
        id = BUILTIN_ID,
        title = "Vestrahorn · Included",
        fileName = null,
        localFile = null,
    )

    private fun packCountStatus(count: Int): String =
        if (count == 1) "Static Pack · 1 foto" else "Static Pack · $count fotos"

    private data class ManifestEntry(
        val id: String,
        val title: String,
        val fileName: String,
    )

    private data class DecodedImage(
        val rgba: ByteArray,
        val width: Int,
        val height: Int,
    )

    private companion object {
        const val TAG = "ZLauncher"
        const val BUILTIN_ID = "builtin_default"
        const val MANIFEST_URL = "https://raw.githubusercontent.com/eduzapa/z-launcher/main/wallpapers/manifest.json"
        const val BASE_URL = "https://raw.githubusercontent.com/eduzapa/z-launcher/main/wallpapers/"
        const val CONNECT_TIMEOUT_MS = 10_000
        const val READ_TIMEOUT_MS = 20_000
        const val MIN_VALID_FILE_BYTES = 16_384L
        const val DEFAULT_TARGET_W = 1920
        const val DEFAULT_TARGET_H = 1080
        const val MIN_TARGET_W = 960
        const val MIN_TARGET_H = 540
        const val MAX_TARGET_W = 3840
        const val MAX_TARGET_H = 2160
        val ALLOWED_EXTS = listOf(".jpg", ".jpeg", ".png", ".webp")
    }
}
