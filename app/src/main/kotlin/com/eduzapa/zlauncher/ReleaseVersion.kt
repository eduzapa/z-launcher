package com.eduzapa.zlauncher

import org.json.JSONArray
import java.util.Locale

data class SemVer(
    val core: List<Int>,
    val preRelease: List<String>,
) : Comparable<SemVer> {
    override fun compareTo(other: SemVer): Int {
        val maxCore = maxOf(core.size, other.core.size)
        for (i in 0 until maxCore) {
            val a = core.getOrElse(i) { 0 }
            val b = other.core.getOrElse(i) { 0 }
            if (a != b) return a.compareTo(b)
        }
        val aPre = preRelease
        val bPre = other.preRelease
        if (aPre.isEmpty() && bPre.isEmpty()) return 0
        if (aPre.isEmpty()) return 1
        if (bPre.isEmpty()) return -1

        val minPre = minOf(aPre.size, bPre.size)
        for (i in 0 until minPre) {
            val idA = aPre[i]
            val idB = bPre[i]
            if (idA == idB) continue
            val aNum = idA.all { it in '0'..'9' }
            val bNum = idB.all { it in '0'..'9' }
            if (aNum && bNum) {
                val normA = idA.trimStart('0').ifEmpty { "0" }
                val normB = idB.trimStart('0').ifEmpty { "0" }
                if (normA.length != normB.length) return normA.length.compareTo(normB.length)
                return normA.compareTo(normB)
            }
            if (aNum) return -1
            if (bNum) return 1
            return idA.compareTo(idB)
        }
        return aPre.size.compareTo(bPre.size)
    }

    companion object {
        private val PRE_ID_REGEX = Regex("^[0-9A-Za-z-]+$")

        fun parse(raw: String): SemVer? {
            val trimmed = raw.trim()
            if (trimmed.isEmpty()) return null
            val withoutV = if (trimmed.startsWith('v') || trimmed.startsWith('V')) {
                trimmed.substring(1)
            } else {
                trimmed
            }
            val withoutBuild = withoutV.substringBefore('+')
            if (withoutBuild.isEmpty()) return null

            val dashIdx = withoutBuild.indexOf('-')
            val corePart = if (dashIdx >= 0) withoutBuild.substring(0, dashIdx) else withoutBuild
            val prePart = if (dashIdx >= 0) withoutBuild.substring(dashIdx + 1) else null

            val coreSegments = corePart.split('.')
            if (coreSegments.isEmpty()) return null
            val core = ArrayList<Int>(coreSegments.size)
            for (seg in coreSegments) {
                if (seg.isEmpty() || !seg.all { it in '0'..'9' }) return null
                val num = seg.toIntOrNull() ?: return null
                if (num < 0) return null
                core.add(num)
            }

            val pre = if (prePart != null) {
                if (prePart.isEmpty()) return null
                val ids = prePart.split('.')
                for (id in ids) {
                    if (!PRE_ID_REGEX.matches(id)) return null
                }
                ids
            } else {
                emptyList()
            }

            return SemVer(core = core, preRelease = pre)
        }

        fun isNewer(candidate: String, current: String): Boolean {
            val cand = parse(candidate) ?: return false
            val cur = parse(current) ?: return false
            return cand > cur
        }
    }
}

data class ReleaseAsset(
    val name: String,
    val downloadUrl: String,
    val sizeBytes: Long,
    val sha256: String?,
)

data class ReleaseCandidate(
    val tagName: String,
    val versionName: String,
    val asset: ReleaseAsset,
)

object ReleaseParser {
    private val SHA256_DIGEST_REGEX = Regex("^sha256:([0-9a-fA-F]{64})$")
    private val ABI_PATTERNS = listOf(
        "arm64-v8a" to Regex("(^|[^a-z0-9])arm64-v8a([^a-z0-9]|$)"),
        "armeabi-v7a" to Regex("(^|[^a-z0-9])armeabi-v7a([^a-z0-9]|$)"),
        "x86_64" to Regex("(^|[^a-z0-9])x86[_-]64([^a-z0-9]|$)"),
        "x86" to Regex("(^|[^a-z0-9])x86(?![_-]?64)([^a-z0-9]|$)"),
    )

    fun selectBestApkAsset(
        assets: List<ReleaseAsset>,
        supportedAbis: List<String>,
    ): ReleaseAsset? {
        val apks = assets.filter { asset ->
            asset.name.endsWith(".apk", ignoreCase = true) &&
                asset.downloadUrl.startsWith("https://", ignoreCase = true)
        }
        if (apks.isEmpty()) return null

        val normalizedSupported = supportedAbis.map { it.lowercase(Locale.ROOT) }
        var bestAbiAsset: ReleaseAsset? = null
        var bestAbiRank = Int.MAX_VALUE
        var universalAsset: ReleaseAsset? = null
        var genericAsset: ReleaseAsset? = null

        for (asset in apks) {
            val lower = asset.name.lowercase(Locale.ROOT)
            val matchedAbis = ABI_PATTERNS.mapNotNull { (abi, regex) ->
                if (regex.containsMatchIn(lower)) abi else null
            }
            if (matchedAbis.isNotEmpty()) {
                for (abi in matchedAbis) {
                    val rank = normalizedSupported.indexOf(abi)
                    if (rank in 0 until bestAbiRank) {
                        bestAbiRank = rank
                        bestAbiAsset = asset
                    }
                }
            } else if (lower.contains("universal")) {
                if (universalAsset == null) universalAsset = asset
            } else {
                if (genericAsset == null) genericAsset = asset
            }
        }

        return bestAbiAsset ?: universalAsset ?: genericAsset
    }

    fun parseLatestNewerRelease(
        releasesJson: String,
        currentVersion: String,
        supportedAbis: List<String>,
    ): ReleaseCandidate? {
        val currentSemVer = SemVer.parse(currentVersion) ?: return null
        val releases = JSONArray(releasesJson)
        var bestSemVer: SemVer? = null
        var bestCandidate: ReleaseCandidate? = null

        for (i in 0 until releases.length()) {
            val obj = releases.optJSONObject(i) ?: continue
            if (obj.optBoolean("draft", false)) continue

            val tagName = obj.optString("tag_name", "").trim()
            if (tagName.isEmpty()) continue
            val semver = SemVer.parse(tagName) ?: continue
            if (semver <= currentSemVer) continue

            val assetsJson = obj.optJSONArray("assets") ?: continue
            val assets = ArrayList<ReleaseAsset>(assetsJson.length())
            for (j in 0 until assetsJson.length()) {
                val a = assetsJson.optJSONObject(j) ?: continue
                val name = a.optString("name", "").trim()
                val url = a.optString("browser_download_url", "").trim()
                if (name.isEmpty() || url.isEmpty()) continue
                val size = a.optLong("size", 0L).coerceAtLeast(0L)
                val rawDigest = if (a.isNull("digest")) "" else a.optString("digest", "").trim()
                val sha256 = SHA256_DIGEST_REGEX.matchEntire(rawDigest)
                    ?.groupValues
                    ?.get(1)
                    ?.lowercase(Locale.ROOT)
                assets.add(ReleaseAsset(name = name, downloadUrl = url, sizeBytes = size, sha256 = sha256))
            }

            val chosen = selectBestApkAsset(assets, supportedAbis) ?: continue
            if (bestSemVer == null || semver > bestSemVer) {
                bestSemVer = semver
                val versionName = tagName.removePrefix("v").removePrefix("V")
                bestCandidate = ReleaseCandidate(
                    tagName = tagName,
                    versionName = versionName,
                    asset = chosen,
                )
            }
        }

        return bestCandidate
    }
}
