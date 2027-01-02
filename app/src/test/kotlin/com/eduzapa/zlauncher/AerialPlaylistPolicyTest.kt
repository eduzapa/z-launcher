package com.eduzapa.zlauncher

import com.eduzapa.zlauncher.AerialVideoController.Companion.PlaylistUpdate
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AerialPlaylistPolicyTest {
    @Test
    fun sameUriSetInDifferentOrderIsUnchanged() {
        val result = AerialVideoController.reconcilePlaylist(
            current = "apple://1",
            previousCatalog = setOf("apple://1", "apple://2", "amazon://1"),
            freshShuffled = listOf("amazon://1", "apple://2", "apple://1"),
        )
        assertEquals(PlaylistUpdate.Unchanged, result)
    }

    @Test
    fun emptyFreshListIsUnchanged() {
        val result = AerialVideoController.reconcilePlaylist(
            current = "apple://1",
            previousCatalog = setOf("apple://1", "apple://2"),
            freshShuffled = emptyList(),
        )
        assertEquals(PlaylistUpdate.Unchanged, result)
    }

    @Test
    fun removedSourceKeepingCurrentUpdatesQueueOnly() {
        val result = AerialVideoController.reconcilePlaylist(
            current = "apple://1",
            previousCatalog = setOf("apple://1", "apple://2", "amazon://1"),
            freshShuffled = listOf("apple://2", "apple://1", "apple://3"),
        )
        assertEquals(
            PlaylistUpdate.QueueOnly(listOf("apple://2", "apple://3")),
            result,
        )
    }

    @Test
    fun removedSourceDroppingCurrentSwitchesVideo() {
        val result = AerialVideoController.reconcilePlaylist(
            current = "amazon://1",
            previousCatalog = setOf("amazon://1", "apple://1", "apple://2"),
            freshShuffled = listOf("apple://2", "apple://1"),
        )
        assertEquals(
            PlaylistUpdate.SwitchVideo(next = "apple://2", upcoming = listOf("apple://1")),
            result,
        )
    }

    @Test
    fun singleItemCatalogHandlesContainingAndMissingCurrent() {
        val keep = AerialVideoController.reconcilePlaylist(
            current = "apple://only",
            previousCatalog = setOf("apple://only", "amazon://old"),
            freshShuffled = listOf("apple://only"),
        )
        assertEquals(PlaylistUpdate.QueueOnly(listOf("apple://only")), keep)

        val switch = AerialVideoController.reconcilePlaylist(
            current = "amazon://old",
            previousCatalog = setOf("amazon://old", "apple://other"),
            freshShuffled = listOf("apple://only"),
        )
        assertEquals(
            PlaylistUpdate.SwitchVideo(next = "apple://only", upcoming = listOf("apple://only")),
            switch,
        )
    }

    @Test
    fun canStartPlayerBlocksExternalModeWithoutSurface() {
        assertTrue(AerialVideoController.canStartPlayer(externalSurfaceMode = false, hasExternalSurface = false))
        assertTrue(AerialVideoController.canStartPlayer(externalSurfaceMode = false, hasExternalSurface = true))
        assertFalse(AerialVideoController.canStartPlayer(externalSurfaceMode = true, hasExternalSurface = false))
        assertTrue(AerialVideoController.canStartPlayer(externalSurfaceMode = true, hasExternalSurface = true))
    }

    @Test
    fun keepExternalRenderingOnClipSwitchRequiresAllConditions() {
        assertTrue(
            AerialVideoController.shouldKeepExternalRenderingOnClipSwitch(
                externalSurfaceMode = true,
                hasExternalSurface = true,
                externalRendering = true,
            ),
        )
        assertFalse(
            AerialVideoController.shouldKeepExternalRenderingOnClipSwitch(
                externalSurfaceMode = false,
                hasExternalSurface = true,
                externalRendering = true,
            ),
        )
        assertFalse(
            AerialVideoController.shouldKeepExternalRenderingOnClipSwitch(
                externalSurfaceMode = true,
                hasExternalSurface = false,
                externalRendering = true,
            ),
        )
        assertFalse(
            AerialVideoController.shouldKeepExternalRenderingOnClipSwitch(
                externalSurfaceMode = true,
                hasExternalSurface = true,
                externalRendering = false,
            ),
        )
    }

    @Test
    fun shouldSaveResumePositionRequiresUriFirstFrameAndSeekable() {
        assertTrue(
            AerialVideoController.shouldSaveResumePosition(
                hasCurrentUri = true,
                renderedFirstFrame = true,
                isSeekable = true,
            ),
        )
        assertFalse(
            AerialVideoController.shouldSaveResumePosition(
                hasCurrentUri = false,
                renderedFirstFrame = true,
                isSeekable = true,
            ),
        )
        assertFalse(
            AerialVideoController.shouldSaveResumePosition(
                hasCurrentUri = true,
                renderedFirstFrame = false,
                isSeekable = true,
            ),
        )
        assertFalse(
            AerialVideoController.shouldSaveResumePosition(
                hasCurrentUri = true,
                renderedFirstFrame = true,
                isSeekable = false,
            ),
        )
    }

    @Test
    fun shouldPlayNowRespectsLifecycleGridAndResumeHold() {
        assertTrue(
            AerialVideoController.shouldPlayNow(
                started = true,
                resumed = true,
                pausedForGrid = false,
                resumeHoldActive = false,
            ),
        )
        assertFalse(
            AerialVideoController.shouldPlayNow(
                started = true,
                resumed = true,
                pausedForGrid = false,
                resumeHoldActive = true,
            ),
        )
        assertFalse(
            AerialVideoController.shouldPlayNow(
                started = true,
                resumed = true,
                pausedForGrid = true,
                resumeHoldActive = false,
            ),
        )
        assertFalse(
            AerialVideoController.shouldPlayNow(
                started = true,
                resumed = false,
                pausedForGrid = false,
                resumeHoldActive = false,
            ),
        )
        assertFalse(
            AerialVideoController.shouldPlayNow(
                started = false,
                resumed = true,
                pausedForGrid = false,
                resumeHoldActive = false,
            ),
        )
    }
}
