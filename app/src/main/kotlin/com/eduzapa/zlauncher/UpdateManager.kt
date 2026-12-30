package com.eduzapa.zlauncher

import android.app.Activity
import android.app.PendingIntent
import android.content.Intent
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException
import java.lang.ref.WeakReference
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.util.Locale
import javax.net.ssl.HttpsURLConnection

class UpdateManager(
    activity: Activity,
    private val scope: CoroutineScope,
    private val onStateChanged: (state: Int, version: String, subtitle: String, progress: Float) -> Unit,
) {
    private val appContext = activity.applicationContext
    private val activityRef = WeakReference(activity)
    private val updatesDir = File(appContext.cacheDir, "updates")

    val currentVersionName: String = readCurrentVersionName()

    private var state: Int = NativeBridge.UPDATE_NONE
    private var availableRelease: ReleaseCandidate? = null
    private var pendingInstallApk: File? = null
    private var lastCheckElapsedMs: Long = 0L
    private var lastCheckSucceeded: Boolean = false

    private var startupJob: Job? = null
    private var checkJob: Job? = null
    private var actionJob: Job? = null

    private val receiverCallback: (Int, String?, Intent?) -> Unit = { status, message, confirmIntent ->
        scope.launch(Dispatchers.Main.immediate) {
            handleInstallStatus(status, message, confirmIntent)
        }
    }

    fun start() {
        UpdateInstallReceiver.listener = receiverCallback
        scope.launch(Dispatchers.IO) {
            cleanUpdatesCache()
            abandonStaleSessions()
        }
        startupJob?.cancel()
        startupJob = scope.launch {
            delay(STARTUP_CHECK_DELAY_MS)
            val ok = performCheck()
            if (!ok && isActive && state == NativeBridge.UPDATE_NONE) {
                delay(STARTUP_RETRY_DELAY_MS)
                if (isActive && state == NativeBridge.UPDATE_NONE) {
                    performCheck()
                }
            }
        }
    }

    fun onResume() {
        val pending = pendingInstallApk
        if (pending != null && appContext.packageManager.canRequestPackageInstalls()) {
            val release = availableRelease
            pendingInstallApk = null
            if (release != null && pending.exists()) {
                actionJob?.cancel()
                actionJob = scope.launch {
                    val valid = withContext(Dispatchers.IO) { verifyApk(pending, release.asset) }
                    if (valid) {
                        startInstall(pending, release)
                    } else {
                        runCatching { pending.delete() }
                        downloadAndInstall(release)
                    }
                }
                return
            } else if (release != null) {
                downloadAndInstall(release)
                return
            }
        }

        val isIdle = state == NativeBridge.UPDATE_NONE ||
            state == NativeBridge.UPDATE_AVAILABLE ||
            state == NativeBridge.UPDATE_ERROR
        if (!isIdle || checkJob?.isActive == true || actionJob?.isActive == true) {
            return
        }
        if (lastCheckElapsedMs == 0L) return
        val cooldown = if (lastCheckSucceeded) CHECK_SUCCESS_COOLDOWN_MS else CHECK_FAILURE_COOLDOWN_MS
        if (SystemClock.elapsedRealtime() - lastCheckElapsedMs >= cooldown) {
            triggerBackgroundCheck()
        }
    }

    fun onUpdateActionPressed() {
        if (state == NativeBridge.UPDATE_DOWNLOADING || state == NativeBridge.UPDATE_INSTALLING) {
            return
        }
        val release = availableRelease ?: return
        if (state == NativeBridge.UPDATE_NEED_PERMISSION) {
            if (appContext.packageManager.canRequestPackageInstalls()) {
                val apk = pendingInstallApk
                pendingInstallApk = null
                if (apk != null && apk.exists()) {
                    startInstall(apk, release)
                } else {
                    downloadAndInstall(release)
                }
            } else {
                openUnknownSourcesSettings()
            }
            return
        }
        downloadAndInstall(release)
    }

    fun onDestroy() {
        if (UpdateInstallReceiver.listener === receiverCallback) {
            UpdateInstallReceiver.listener = null
        }
        startupJob?.cancel()
        startupJob = null
        checkJob?.cancel()
        checkJob = null
        actionJob?.cancel()
        actionJob = null
        activityRef.clear()
    }

    private fun triggerBackgroundCheck() {
        if (checkJob?.isActive == true) return
        checkJob = scope.launch {
            performCheck()
        }
    }

    private suspend fun performCheck(): Boolean {
        val result = withContext(Dispatchers.IO) {
            runCatching {
                val json = fetchReleasesJson()
                val abis = Build.SUPPORTED_ABIS?.toList().orEmpty()
                ReleaseParser.parseLatestNewerRelease(json, currentVersionName, abis)
            }
        }
        lastCheckElapsedMs = SystemClock.elapsedRealtime()
        return result.fold(
            onSuccess = { candidate ->
                lastCheckSucceeded = true
                if (candidate != null) {
                    val prev = availableRelease
                    availableRelease = candidate
                    val stillBusy = state == NativeBridge.UPDATE_DOWNLOADING ||
                        state == NativeBridge.UPDATE_INSTALLING ||
                        state == NativeBridge.UPDATE_NEED_PERMISSION
                    if (!stillBusy || prev?.tagName != candidate.tagName) {
                        if (!stillBusy) {
                            emitState(
                                NativeBridge.UPDATE_AVAILABLE,
                                candidate.versionName,
                                "Pulsa OK para instalar",
                                0f,
                            )
                        }
                    }
                    Log.i(TAG, "Update available: ${candidate.tagName} (${candidate.asset.name})")
                } else if (state != NativeBridge.UPDATE_DOWNLOADING && state != NativeBridge.UPDATE_INSTALLING) {
                    availableRelease = null
                    pendingInstallApk = null
                    emitState(NativeBridge.UPDATE_NONE, "", "", 0f)
                }
                true
            },
            onFailure = { error ->
                lastCheckSucceeded = false
                Log.w(TAG, "Update check failed: ${error.message}")
                false
            },
        )
    }

    private fun downloadAndInstall(release: ReleaseCandidate) {
        actionJob?.cancel()
        actionJob = scope.launch {
            val safeTag = release.tagName.replace(SAFE_TAG_REGEX, "_")
            val targetApk = File(updatesDir, "z-launcher-$safeTag.apk")
            val tmpApk = File(updatesDir, "z-launcher-$safeTag.apk.tmp")

            val reused = withContext(Dispatchers.IO) {
                targetApk.exists() && verifyApk(targetApk, release.asset)
            }
            if (!reused) {
                emitState(NativeBridge.UPDATE_DOWNLOADING, release.versionName, "Preparando descarga…", 0f)
                try {
                    withContext(Dispatchers.IO) {
                        downloadFile(release, tmpApk, targetApk)
                    }
                } catch (e: CancellationException) {
                    runCatching { tmpApk.delete() }
                    throw e
                } catch (e: Throwable) {
                    runCatching { tmpApk.delete() }
                    Log.w(TAG, "Update download failed", e)
                    emitState(
                        NativeBridge.UPDATE_ERROR,
                        release.versionName,
                        "Error de descarga · Reintentar",
                        0f,
                    )
                    return@launch
                }
            }

            if (!appContext.packageManager.canRequestPackageInstalls()) {
                pendingInstallApk = targetApk
                emitState(
                    NativeBridge.UPDATE_NEED_PERMISSION,
                    release.versionName,
                    "Permite fuentes desconocidas",
                    1f,
                )
                openUnknownSourcesSettings()
                return@launch
            }

            startInstall(targetApk, release)
        }
    }

    private fun startInstall(apkFile: File, release: ReleaseCandidate) {
        actionJob?.cancel()
        actionJob = scope.launch {
            emitState(NativeBridge.UPDATE_INSTALLING, release.versionName, "Abriendo instalador…", 1f)
            try {
                withContext(Dispatchers.IO) {
                    commitInstallSession(apkFile)
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Throwable) {
                Log.w(TAG, "Failed to commit PackageInstaller session", e)
                emitState(
                    NativeBridge.UPDATE_ERROR,
                    release.versionName,
                    "Error al instalar · Reintentar",
                    0f,
                )
            }
        }
    }

    private suspend fun downloadFile(
        release: ReleaseCandidate,
        tmpApk: File,
        targetApk: File,
    ) {
        if (!updatesDir.exists() && !updatesDir.mkdirs()) {
            throw IOException("Could not create updates cache directory")
        }
        runCatching { tmpApk.delete() }
        val conn = openHttpsConnection(
            urlString = release.asset.downloadUrl,
            accept = "application/octet-stream",
            readTimeoutMs = DOWNLOAD_READ_TIMEOUT_MS,
        )
        try {
            val code = conn.responseCode
            if (code != HttpURLConnection.HTTP_OK) {
                throw IOException("HTTP $code downloading APK")
            }
            val totalBytes = conn.contentLengthLong.takeIf { it > 0L } ?: release.asset.sizeBytes
            val digest = MessageDigest.getInstance("SHA-256")
            var downloaded = 0L
            var lastNotifyMs = 0L

            conn.inputStream.use { input ->
                tmpApk.outputStream().use { output ->
                    val buffer = ByteArray(8 * 1024)
                    while (true) {
                        if (!kotlinx.coroutines.currentCoroutineContext().isActive) {
                            throw CancellationException("Download cancelled")
                        }
                        val read = input.read(buffer)
                        if (read < 0) break
                        output.write(buffer, 0, read)
                        digest.update(buffer, 0, read)
                        downloaded += read

                        val now = SystemClock.elapsedRealtime()
                        if (now - lastNotifyMs >= PROGRESS_THROTTLE_MS || (totalBytes > 0L && downloaded >= totalBytes)) {
                            lastNotifyMs = now
                            val progress = if (totalBytes > 0L) {
                                (downloaded.toFloat() / totalBytes.toFloat()).coerceIn(0f, 1f)
                            } else {
                                0f
                            }
                            val subtitle = if (totalBytes > 0L) {
                                val pct = (progress * 100f).toInt().coerceIn(0, 100)
                                "$pct% · ${formatMbValue(downloaded)} / ${formatMbValue(totalBytes)} MB"
                            } else {
                                "${formatMbValue(downloaded)} MB"
                            }
                            withContext(Dispatchers.Main.immediate) {
                                emitState(
                                    NativeBridge.UPDATE_DOWNLOADING,
                                    release.versionName,
                                    subtitle,
                                    progress,
                                )
                            }
                        }
                    }
                    output.fd.sync()
                }
            }

            if (!hasZipMagic(tmpApk)) {
                throw IOException("Downloaded file is not a valid APK archive")
            }
            val expectedSha = release.asset.sha256
            if (expectedSha != null) {
                val actualSha = digest.digest().toHexString()
                if (!actualSha.equals(expectedSha, ignoreCase = true)) {
                    throw IOException("SHA-256 mismatch: expected=$expectedSha actual=$actualSha")
                }
            }
            if (targetApk.exists()) targetApk.delete()
            if (!tmpApk.renameTo(targetApk)) {
                tmpApk.copyTo(targetApk, overwrite = true)
                tmpApk.delete()
            }
            if (!verifyArchivePackage(targetApk)) {
                runCatching { targetApk.delete() }
                throw IOException("APK packageName does not match ${appContext.packageName}")
            }
        } finally {
            conn.disconnect()
        }
    }

    private fun commitInstallSession(apkFile: File) {
        val installer = appContext.packageManager.packageInstaller
        val length = apkFile.length()
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(appContext.packageName)
            setSize(length)
        }
        val sessionId = installer.createSession(params)
        var committed = false
        try {
            installer.openSession(sessionId).use { session ->
                session.openWrite("base.apk", 0L, length).use { out ->
                    apkFile.inputStream().use { input ->
                        input.copyTo(out)
                    }
                    session.fsync(out)
                }
                val callbackIntent = Intent(appContext, UpdateInstallReceiver::class.java).apply {
                    action = UpdateInstallReceiver.ACTION_INSTALL_STATUS
                }
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0
                val pendingIntent = PendingIntent.getBroadcast(appContext, sessionId, callbackIntent, flags)
                session.commit(pendingIntent.intentSender)
                committed = true
            }
        } catch (e: Throwable) {
            if (!committed) {
                runCatching { installer.abandonSession(sessionId) }
            }
            throw e
        }
    }

    private fun handleInstallStatus(status: Int, message: String?, confirmIntent: Intent?) {
        val release = availableRelease
        when (status) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                if (confirmIntent != null) {
                    val activity = activityRef.get()
                    val started = if (activity != null && !activity.isFinishing && !activity.isDestroyed) {
                        runCatching {
                            activity.startActivity(confirmIntent)
                            true
                        }.getOrDefault(false)
                    } else {
                        false
                    }
                    if (!started) {
                        confirmIntent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                        runCatching {
                            appContext.startActivity(confirmIntent)
                        }.onFailure {
                            Log.w(TAG, "Failed to launch installer confirmation", it)
                            if (release != null) {
                                emitState(
                                    NativeBridge.UPDATE_ERROR,
                                    release.versionName,
                                    "Error al instalar · Reintentar",
                                    0f,
                                )
                            }
                        }
                    }
                }
            }
            PackageInstaller.STATUS_SUCCESS -> {
                pendingInstallApk = null
                availableRelease = null
                emitState(NativeBridge.UPDATE_NONE, "", "", 0f)
                scope.launch(Dispatchers.IO) { cleanUpdatesCache() }
            }
            PackageInstaller.STATUS_FAILURE_ABORTED -> {
                if (release != null) {
                    emitState(
                        NativeBridge.UPDATE_AVAILABLE,
                        release.versionName,
                        "Pulsa OK para instalar",
                        0f,
                    )
                }
            }
            PackageInstaller.STATUS_FAILURE_CONFLICT -> {
                Log.w(TAG, "Install conflict: $message")
                if (release != null) {
                    emitState(
                        NativeBridge.UPDATE_ERROR,
                        release.versionName,
                        "Firma incompatible",
                        0f,
                    )
                }
            }
            PackageInstaller.STATUS_FAILURE_STORAGE -> {
                Log.w(TAG, "Install storage failure: $message")
                if (release != null) {
                    emitState(
                        NativeBridge.UPDATE_ERROR,
                        release.versionName,
                        "Sin espacio · Reintentar",
                        0f,
                    )
                }
            }
            else -> {
                Log.w(TAG, "Install failed (status=$status): $message")
                if (release != null) {
                    emitState(
                        NativeBridge.UPDATE_ERROR,
                        release.versionName,
                        "Error al instalar · Reintentar",
                        0f,
                    )
                }
            }
        }
    }

    private fun openUnknownSourcesSettings() {
        val candidates = listOf(
            Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${appContext.packageName}")),
            Intent(Settings.ACTION_SECURITY_SETTINGS),
            Intent(Settings.ACTION_SETTINGS),
        )
        val activity = activityRef.get()?.takeIf { !it.isFinishing && !it.isDestroyed }
        for (intent in candidates) {
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            val launched = runCatching {
                (activity ?: appContext).startActivity(intent)
                true
            }.onFailure {
                Log.w(TAG, "Failed to open settings intent ${intent.action}", it)
            }.getOrDefault(false)
            if (launched) return
        }
    }

    private fun fetchReleasesJson(): String {
        val conn = openHttpsConnection(
            urlString = RELEASES_API_URL,
            accept = "application/vnd.github+json",
            readTimeoutMs = API_READ_TIMEOUT_MS,
        )
        try {
            val code = conn.responseCode
            if (code != HttpURLConnection.HTTP_OK) {
                throw IOException("GitHub API returned HTTP $code")
            }
            return conn.inputStream.bufferedReader(Charsets.UTF_8).use { it.readText() }
        } finally {
            conn.disconnect()
        }
    }

    private fun openHttpsConnection(
        urlString: String,
        accept: String,
        readTimeoutMs: Int,
    ): HttpsURLConnection {
        var currentUrl = urlString
        repeat(MAX_REDIRECTS + 1) {
            val url = URL(currentUrl)
            if (!url.protocol.equals("https", ignoreCase = true)) {
                throw IOException("Refusing non-HTTPS URL: $currentUrl")
            }
            val conn = (url.openConnection() as HttpsURLConnection).apply {
                instanceFollowRedirects = false
                connectTimeout = CONNECT_TIMEOUT_MS
                readTimeout = readTimeoutMs
                requestMethod = "GET"
                setRequestProperty("User-Agent", "Z-Launcher/$currentVersionName")
                setRequestProperty("Accept", accept)
            }
            val code = conn.responseCode
            if (code in REDIRECT_CODES) {
                val location = conn.getHeaderField("Location")
                conn.disconnect()
                if (location.isNullOrBlank()) {
                    throw IOException("Redirect HTTP $code missing Location header")
                }
                currentUrl = URL(url, location).toString()
            } else {
                return conn
            }
        }
        throw IOException("Too many redirects fetching $urlString")
    }

    private fun verifyApk(file: File, asset: ReleaseAsset): Boolean {
        if (!file.isFile || file.length() <= 4L) return false
        if (!hasZipMagic(file)) return false
        val expectedSha = asset.sha256
        if (expectedSha != null) {
            val actualSha = computeSha256(file)
            if (!actualSha.equals(expectedSha, ignoreCase = true)) return false
        }
        return verifyArchivePackage(file)
    }

    private fun verifyArchivePackage(file: File): Boolean {
        val info = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            appContext.packageManager.getPackageArchiveInfo(
                file.absolutePath,
                PackageManager.PackageInfoFlags.of(0L),
            )
        } else {
            @Suppress("DEPRECATION")
            appContext.packageManager.getPackageArchiveInfo(file.absolutePath, 0)
        }
        return info?.packageName == appContext.packageName
    }

    private fun hasZipMagic(file: File): Boolean = runCatching {
        file.inputStream().use { input ->
            val magic = ByteArray(4)
            if (input.read(magic) != 4) return@use false
            magic[0] == 0x50.toByte() &&
                magic[1] == 0x4B.toByte() &&
                magic[2] == 0x03.toByte() &&
                magic[3] == 0x04.toByte()
        }
    }.getOrDefault(false)

    private fun computeSha256(file: File): String {
        val digest = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { input ->
            val buffer = ByteArray(8 * 1024)
            while (true) {
                val read = input.read(buffer)
                if (read < 0) break
                digest.update(buffer, 0, read)
            }
        }
        return digest.digest().toHexString()
    }

    private fun cleanUpdatesCache() {
        val files = updatesDir.listFiles() ?: return
        for (file in files) {
            runCatching { file.delete() }
        }
    }

    private fun abandonStaleSessions() {
        val installer = appContext.packageManager.packageInstaller
        for (session in installer.mySessions) {
            runCatching { installer.abandonSession(session.sessionId) }
        }
    }

    private fun readCurrentVersionName(): String = runCatching {
        val info = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            appContext.packageManager.getPackageInfo(
                appContext.packageName,
                PackageManager.PackageInfoFlags.of(0L),
            )
        } else {
            @Suppress("DEPRECATION")
            appContext.packageManager.getPackageInfo(appContext.packageName, 0)
        }
        info.versionName.orEmpty()
    }.getOrDefault("")

    private fun emitState(newState: Int, version: String, subtitle: String, progress: Float) {
        state = newState
        onStateChanged(newState, version, subtitle, progress.coerceIn(0f, 1f))
    }

    private fun formatMbValue(bytes: Long): String =
        String.format(Locale.US, "%.1f", bytes.toDouble() / (1024.0 * 1024.0))

    private fun ByteArray.toHexString(): String {
        val chars = CharArray(size * 2)
        val hex = "0123456789abcdef"
        for (i in indices) {
            val v = this[i].toInt() and 0xFF
            chars[i * 2] = hex[v ushr 4]
            chars[i * 2 + 1] = hex[v and 0x0F]
        }
        return String(chars)
    }

    private companion object {
        const val TAG = "ZLauncher"
        const val RELEASES_API_URL = "https://api.github.com/repos/eduzapa/z-launcher/releases?per_page=10"
        const val CONNECT_TIMEOUT_MS = 10_000
        const val API_READ_TIMEOUT_MS = 15_000
        const val DOWNLOAD_READ_TIMEOUT_MS = 30_000
        const val MAX_REDIRECTS = 5
        const val PROGRESS_THROTTLE_MS = 60L
        const val STARTUP_CHECK_DELAY_MS = 1_500L
        const val STARTUP_RETRY_DELAY_MS = 15_000L
        const val CHECK_SUCCESS_COOLDOWN_MS = 6L * 60L * 60L * 1000L
        const val CHECK_FAILURE_COOLDOWN_MS = 5L * 60L * 1000L
        val REDIRECT_CODES = setOf(301, 302, 303, 307, 308)
        val SAFE_TAG_REGEX = Regex("[^A-Za-z0-9._-]")
    }
}
