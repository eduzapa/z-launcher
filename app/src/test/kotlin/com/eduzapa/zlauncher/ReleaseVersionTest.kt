package com.eduzapa.zlauncher

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ReleaseVersionTest {
    @Test
    fun semVerEqualityAndOrdering() {
        assertEquals(SemVer.parse("v0.1.0-alpha"), SemVer.parse("0.1.0-alpha"))
        assertEquals(SemVer.parse("V1.2.3+build.45"), SemVer.parse("1.2.3"))
        assertFalse(SemVer.isNewer("v0.1.0-alpha", "0.1.0-alpha"))
        assertFalse(SemVer.isNewer("0.1.0-alpha", "v0.1.0-alpha"))

        assertTrue(SemVer.isNewer("0.1.0-alpha.2", "0.1.0-alpha"))
        assertTrue(SemVer.isNewer("0.1.0-alpha.10", "0.1.0-alpha.2"))
        assertTrue(SemVer.isNewer("0.1.0-beta", "0.1.0-alpha"))
        assertTrue(SemVer.isNewer("0.1.0", "0.1.0-alpha"))
        assertTrue(SemVer.isNewer("0.1.1-alpha", "0.1.0-alpha"))
        assertTrue(SemVer.isNewer("0.2.0", "0.1.9"))
        assertTrue(SemVer.isNewer("0.10.0", "0.2.0"))
        assertTrue(SemVer.isNewer("1.0.0-alpha", "0.99.99"))

        assertFalse(SemVer.isNewer("0.1.0-alpha", "0.1.0"))
        assertFalse(SemVer.isNewer("0.1.0-alpha", "0.1.0-beta"))
        assertFalse(SemVer.isNewer("0.2.0", "0.10.0"))
    }

    @Test
    fun semVerRejectsInvalidStrings() {
        assertNull(SemVer.parse(""))
        assertNull(SemVer.parse("latest"))
        assertNull(SemVer.parse("v"))
        assertNull(SemVer.parse("0.1.x"))
        assertNull(SemVer.parse("0.1.0-"))
        assertFalse(SemVer.isNewer("invalid", "0.1.0-alpha"))
        assertFalse(SemVer.isNewer("0.2.0", "invalid"))
    }

    @Test
    fun parserReturnsNullWhenOnlySameVersionExists() {
        val json = """
            [
              {
                "tag_name": "v0.1.0-alpha",
                "draft": false,
                "prerelease": true,
                "assets": [
                  {
                    "name": "z-launcher-v0.1.0-alpha-universal.apk",
                    "browser_download_url": "https://github.com/eduzapa/z-launcher/releases/download/v0.1.0-alpha/z-launcher-v0.1.0-alpha-universal.apk",
                    "size": 3317646,
                    "digest": "sha256:4756d4394d31022aaf261d437e0c5074f42c07fe5b98b5cde7d098eb04e8b0a8"
                  }
                ]
              }
            ]
        """.trimIndent()
        assertNull(ReleaseParser.parseLatestNewerRelease(json, "0.1.0-alpha", listOf("armeabi-v7a")))
    }

    @Test
    fun parserSkipsDraftsAndPicksHighestNewerPreReleaseWithDigest() {
        val shaDraft = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        val shaNext = "4756d4394d31022aaf261d437e0c5074f42c07fe5b98b5cde7d098eb04e8b0a8"
        val json = """
            [
              {
                "tag_name": "v9.9.9",
                "draft": true,
                "prerelease": false,
                "assets": [
                  {
                    "name": "z-launcher-v9.9.9-universal.apk",
                    "browser_download_url": "https://github.com/eduzapa/z-launcher/releases/download/v9.9.9/z-launcher-v9.9.9-universal.apk",
                    "size": 3400000,
                    "digest": "sha256:$shaDraft"
                  }
                ]
              },
              {
                "tag_name": "v0.2.0-alpha",
                "draft": false,
                "prerelease": true,
                "assets": [
                  {
                    "name": "z-launcher-v0.2.0-alpha-universal.apk",
                    "browser_download_url": "https://github.com/eduzapa/z-launcher/releases/download/v0.2.0-alpha/z-launcher-v0.2.0-alpha-universal.apk",
                    "size": 3350000,
                    "digest": "sha256:${shaNext.uppercase()}"
                  }
                ]
              },
              {
                "tag_name": "v0.1.1-alpha",
                "draft": false,
                "prerelease": true,
                "assets": [
                  {
                    "name": "z-launcher-v0.1.1-alpha-universal.apk",
                    "browser_download_url": "https://github.com/eduzapa/z-launcher/releases/download/v0.1.1-alpha/z-launcher-v0.1.1-alpha-universal.apk",
                    "size": 3320000,
                    "digest": null
                  }
                ]
              }
            ]
        """.trimIndent()

        val result = ReleaseParser.parseLatestNewerRelease(json, "0.1.0-alpha", listOf("arm64-v8a", "armeabi-v7a"))
        assertNotNull(result)
        assertEquals("v0.2.0-alpha", result!!.tagName)
        assertEquals("0.2.0-alpha", result.versionName)
        assertEquals("z-launcher-v0.2.0-alpha-universal.apk", result.asset.name)
        assertEquals(3350000L, result.asset.sizeBytes)
        assertEquals(shaNext, result.asset.sha256)
    }

    @Test
    fun abiSelectionProtects32BitAndPrefersExactAbiOn64Bit() {
        val arm64Only = listOf(
            ReleaseAsset("z-launcher-v0.2.0-arm64-v8a.apk", "https://example.com/arm64.apk", 100L, null),
        )
        assertNull(ReleaseParser.selectBestApkAsset(arm64Only, listOf("armeabi-v7a")))

        val arm64AndUniversal = listOf(
            ReleaseAsset("z-launcher-v0.2.0-universal.apk", "https://example.com/univ.apk", 200L, null),
            ReleaseAsset("z-launcher-v0.2.0-arm64-v8a.apk", "https://example.com/arm64.apk", 100L, null),
        )
        assertEquals(
            "z-launcher-v0.2.0-universal.apk",
            ReleaseParser.selectBestApkAsset(arm64AndUniversal, listOf("armeabi-v7a"))?.name,
        )
        assertEquals(
            "z-launcher-v0.2.0-arm64-v8a.apk",
            ReleaseParser.selectBestApkAsset(arm64AndUniversal, listOf("arm64-v8a", "armeabi-v7a"))?.name,
        )

        val x8664Only = listOf(
            ReleaseAsset("z-launcher-v0.2.0-x86_64.apk", "https://example.com/x86_64.apk", 100L, null),
        )
        assertNull(ReleaseParser.selectBestApkAsset(x8664Only, listOf("x86")))

        val httpRejected = listOf(
            ReleaseAsset("z-launcher-v0.2.0-universal.apk", "http://example.com/univ.apk", 100L, null),
        )
        assertNull(ReleaseParser.selectBestApkAsset(httpRejected, listOf("armeabi-v7a")))

        val genericFallback = listOf(
            ReleaseAsset("z-launcher-v0.2.0.apk", "https://example.com/generic.apk", 150L, null),
        )
        assertEquals(
            "z-launcher-v0.2.0.apk",
            ReleaseParser.selectBestApkAsset(genericFallback, listOf("armeabi-v7a"))?.name,
        )
    }
}
