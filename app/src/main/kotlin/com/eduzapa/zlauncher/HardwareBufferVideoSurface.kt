package com.eduzapa.zlauncher

import android.graphics.ImageFormat
import android.graphics.Rect
import android.hardware.DataSpace
import android.hardware.HardwareBuffer
import android.hardware.SyncFence
import android.media.Image
import android.media.ImageReader
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.Process
import android.util.Log
import android.view.Surface
import android.view.SurfaceControl
import android.view.SurfaceHolder
import android.view.SurfaceView
import androidx.annotation.RequiresApi
import java.time.Duration
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import kotlin.math.roundToInt

internal object VideoSurfaceGeometry {
    /** Returns centered aspect-fit `[left, top, right, bottom]` inside `dstW x dstH`. */
    fun computeAspectFitRect(srcW: Int, srcH: Int, dstW: Int, dstH: Int): IntArray {
        if (srcW <= 0 || srcH <= 0 || dstW <= 0 || dstH <= 0) {
            return intArrayOf(0, 0, dstW.coerceAtLeast(0), dstH.coerceAtLeast(0))
        }
        val srcAspect = srcW.toDouble() / srcH.toDouble()
        val dstAspect = dstW.toDouble() / dstH.toDouble()
        val fitW: Int
        val fitH: Int
        if (srcAspect > dstAspect) {
            fitW = dstW
            fitH = (dstW.toDouble() / srcAspect).roundToInt().coerceIn(1, dstH)
        } else {
            fitH = dstH
            fitW = (dstH.toDouble() * srcAspect).roundToInt().coerceIn(1, dstW)
        }
        val left = (dstW - fitW) / 2
        val top = (dstH - fitH) / 2
        return intArrayOf(left, top, left + fitW, top + fitH)
    }

    fun shouldSampleBackdrop(
        firstPending: Boolean,
        samplingAllowed: Boolean,
        nowNs: Long,
        lastSampleNs: Long,
        intervalNs: Long,
    ): Boolean {
        if (!samplingAllowed) return false
        if (firstPending) return true
        return lastSampleNs <= 0L || (nowNs - lastSampleNs) >= intervalNs
    }

    fun staleEntriesToReclaim(activeCount: Int, keepNewest: Int): Int =
        (activeCount - keepNewest.coerceAtLeast(0)).coerceAtLeast(0)

    fun shouldClearPendingGlSampleOnClipReset(fromResumeSnapshot: Boolean): Boolean =
        !fromResumeSnapshot
}

/**
 * Zero-copy 4K video presentation pipeline for Android 13+ (API 33+).
 *
 * ExoPlayer decodes into a per-attachment [ImageReader] allocated with
 * `USAGE_GPU_SAMPLED_IMAGE` (without `USAGE_COMPOSER_OVERLAY`) so Amlogic
 * `c2.amlogic.hevc.decoder` emits uncompressed (`compress=0`) 4K UVM buffers
 * readable by both the `HwcVideo` plane and Mali-G310 `EGLImage`. Every frame
 * is forwarded immediately to a child [SurfaceControl] (hardware video plane),
 * while at most one frame per 650 ms (plus the first frame of each clip) is
 * shared with the GL thread for the Liquid Glass Gaussian blur pyramid and
 * fallback snapshot. The most recently presented 4K buffer is also retained
 * across detach/re-attach so app returns resume directly on native 4K.
 */
@RequiresApi(Build.VERSION_CODES.TIRAMISU)
class HardwareBufferVideoSurface(
    private val surfaceView: SurfaceView,
    private val isBackdropSamplingAllowed: () -> Boolean,
    private val onInputSurfaceChanged: (Surface?, Boolean) -> Unit,
    private val onBackdropFrameReady: () -> Unit,
    private val onFirstFramePresented: () -> Unit = {},
) {
    data class FrameData(
        val hardwareBuffer: HardwareBuffer,
        val cropLeft: Int,
        val cropTop: Int,
        val cropRight: Int,
        val cropBottom: Int,
        val bufferWidth: Int,
        val bufferHeight: Int,
    )

    private class FrameEntry(
        val image: Image,
        val data: FrameData,
        hasInitialGlRef: Boolean,
    ) {
        private val closeLock = Any()
        private var sfActive = true
        private var holdActive = true
        private var glActiveCount = if (hasInitialGlRef) 1 else 0
        private var releaseFence: SyncFence? = null
        private var closed = false

        fun isClosed(): Boolean = synchronized(closeLock) { closed }

        fun retainForGl(): Boolean = synchronized(closeLock) {
            if (closed) {
                false
            } else {
                glActiveCount += 1
                true
            }
        }

        fun releaseFromSurfaceFlinger(fence: SyncFence?) {
            val shouldClose: Boolean
            val fenceToClose: SyncFence?
            synchronized(closeLock) {
                if (closed || !sfActive) {
                    shouldClose = false
                    fenceToClose = fence
                } else {
                    sfActive = false
                    val prev = releaseFence
                    releaseFence = fence
                    fenceToClose = prev
                    shouldClose = !sfActive && !holdActive && glActiveCount == 0
                    if (shouldClose) closed = true
                }
            }
            if (fenceToClose != null) {
                runCatching { fenceToClose.close() }
            }
            if (shouldClose) closeFinal()
        }

        fun releaseFromGl() {
            val shouldClose: Boolean
            synchronized(closeLock) {
                if (closed || glActiveCount <= 0) {
                    shouldClose = false
                } else {
                    glActiveCount -= 1
                    shouldClose = !sfActive && !holdActive && glActiveCount == 0
                    if (shouldClose) closed = true
                }
            }
            if (shouldClose) closeFinal()
        }

        fun releaseFromHold() {
            val shouldClose: Boolean
            synchronized(closeLock) {
                if (closed || !holdActive) {
                    shouldClose = false
                } else {
                    holdActive = false
                    shouldClose = !sfActive && !holdActive && glActiveCount == 0
                    if (shouldClose) closed = true
                }
            }
            if (shouldClose) closeFinal()
        }

        private fun closeFinal() {
            val fence = synchronized(closeLock) {
                val f = releaseFence
                releaseFence = null
                f
            }
            if (fence != null) {
                runCatching {
                    if (fence.isValid) {
                        image.setFence(fence)
                    } else {
                        fence.close()
                    }
                }.onFailure {
                    runCatching { fence.close() }
                }
            }
            runCatching { data.hardwareBuffer.close() }
            runCatching { image.close() }
        }
    }

    private class PendingGlSample(
        val entry: FrameEntry,
        val forceImmediate: Boolean,
        val fromResumeSnapshot: Boolean,
    )

    private class ResumeSnapshot(
        val entry: FrameEntry,
        val reader: ImageReader,
        val crop: Rect,
        val dataSpace: Int,
    ) {
        val closed = AtomicBoolean(false)
    }

    private val mainHandler = Handler(Looper.getMainLooper())
    private val workerThread = HandlerThread("ZLauncher4KVideo", Process.THREAD_PRIORITY_DISPLAY).apply {
        start()
    }
    private val workerHandler = Handler(workerThread.looper)

    // Omit USAGE_COMPOSER_OVERLAY so Amlogic C2Vdec enables mUseSurfaceTexture (compress=0).
    private val readerUsage = HardwareBuffer.USAGE_GPU_SAMPLED_IMAGE

    // Lock ordering: always acquire `glFrameLock` before `stateLock`.
    private val glFrameLock = Any()
    private val stateLock = Any()
    private val released = AtomicBoolean(false)

    private var imageReader: ImageReader? = null
    private var childControl: SurfaceControl? = null
    private var parentWidth = 0
    private var parentHeight = 0
    private var lastAppliedCropW = -1
    private var lastAppliedCropH = -1
    private var lastAppliedDstW = -1
    private var lastAppliedDstH = -1
    private var lastAppliedDataSpace = DataSpace.DATASPACE_UNKNOWN
    private var pendingGlFrame: PendingGlSample? = null
    private val activeSfEntries = LinkedHashSet<FrameEntry>()
    private var lastPresentedEntry: FrameEntry? = null
    private var lastPresentedCrop: Rect? = null
    private var lastPresentedDataSpace: Int = DataSpace.DATASPACE_UNKNOWN
    private var pendingResumeSnapshot: ResumeSnapshot? = null
    private var displayedResumeSnapshot: ResumeSnapshot? = null

    private val firstBackdropPending = AtomicBoolean(true)
    private val clipFirstFramePresented = AtomicBoolean(false)
    private val clipFrameCount = AtomicInteger(0)
    @Volatile private var lastBackdropQueueNs = 0L
    private val imageErrorCount = AtomicInteger(0)

    private var drainRetryScheduled = false
    private var pendingDrainReader: ImageReader? = null
    private val drainRetryRunnable = Runnable {
        val reader = synchronized(stateLock) {
            drainRetryScheduled = false
            val target = pendingDrainReader
            pendingDrainReader = null
            if (!released.get() && target != null && target === imageReader) target else null
        } ?: return@Runnable
        onImageAvailable(reader)
    }

    private val clipWatchdogRunnable = Runnable {
        if (released.get() || clipFrameCount.get() > 0) return@Runnable
        val reader = synchronized(stateLock) {
            if (!released.get() && childControl?.isValid == true) imageReader else null
        } ?: return@Runnable
        Log.i(TAG, "Clip watchdog probing ImageReader for stalled initial frame")
        onImageAvailable(reader)
    }

    private val holderCallback = object : SurfaceHolder.Callback {
        override fun surfaceCreated(holder: SurfaceHolder) {
            attachChildSurfaceControl(holder)
        }

        override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
            synchronized(stateLock) {
                parentWidth = width
                parentHeight = height
                lastAppliedDstW = -1
                lastAppliedDstH = -1
            }
        }

        override fun surfaceDestroyed(holder: SurfaceHolder) {
            detachChildSurfaceControl()
        }
    }

    init {
        surfaceView.holder.addCallback(holderCallback)
        if (surfaceView.holder.surface?.isValid == true && surfaceView.surfaceControl.isValid) {
            attachChildSurfaceControl(surfaceView.holder)
        }
    }

    fun currentInputSurface(): Surface? {
        if (released.get()) return null
        return synchronized(stateLock) {
            if (childControl?.isValid == true) imageReader?.surface else null
        }
    }

    fun resetForNewClip() {
        firstBackdropPending.set(true)
        lastBackdropQueueNs = 0L
        clipFirstFramePresented.set(false)
        clipFrameCount.set(0)
        val old = synchronized(stateLock) {
            val prev = pendingGlFrame
            if (prev != null && VideoSurfaceGeometry.shouldClearPendingGlSampleOnClipReset(prev.fromResumeSnapshot)) {
                pendingGlFrame = null
                prev
            } else {
                null
            }
        }
        old?.entry?.releaseFromGl()
        workerHandler.removeCallbacks(clipWatchdogRunnable)
        if (!released.get()) {
            workerHandler.postDelayed(clipWatchdogRunnable, CLIP_WATCHDOG_MS)
        }
    }

    fun clearResumeSnapshot() {
        val pendingStash: ResumeSnapshot?
        val displayedStash: ResumeSnapshot?
        synchronized(stateLock) {
            pendingStash = pendingResumeSnapshot
            pendingResumeSnapshot = null
            displayedStash = if (childControl == null) {
                val d = displayedResumeSnapshot
                displayedResumeSnapshot = null
                d
            } else {
                null
            }
        }
        pendingStash?.let(::postCloseSnapshot)
        displayedStash?.let(::postCloseSnapshot)
    }

    fun consumePendingGlFrame(block: (FrameData, Boolean) -> Unit) {
        synchronized(glFrameLock) {
            val sample = synchronized(stateLock) {
                val next = pendingGlFrame
                pendingGlFrame = null
                next
            } ?: return
            try {
                if (!released.get()) {
                    block(sample.entry.data, sample.forceImmediate)
                }
            } finally {
                sample.entry.releaseFromGl()
            }
        }
    }

    fun release() {
        if (!released.compareAndSet(false, true)) return
        surfaceView.holder.removeCallback(holderCallback)
        workerHandler.removeCallbacks(clipWatchdogRunnable)
        workerHandler.removeCallbacks(drainRetryRunnable)
        val pending: PendingGlSample?
        val held: FrameEntry?
        val sc: SurfaceControl?
        val oldReader: ImageReader?
        val orphaned: List<FrameEntry>
        val pendingStash: ResumeSnapshot?
        val displayedStash: ResumeSnapshot?
        synchronized(stateLock) {
            pending = pendingGlFrame
            pendingGlFrame = null
            held = lastPresentedEntry
            lastPresentedEntry = null
            lastPresentedCrop = null
            lastPresentedDataSpace = DataSpace.DATASPACE_UNKNOWN
            sc = childControl
            childControl = null
            oldReader = imageReader
            imageReader = null
            orphaned = activeSfEntries.toList()
            activeSfEntries.clear()
            pendingStash = pendingResumeSnapshot
            pendingResumeSnapshot = null
            displayedStash = displayedResumeSnapshot
            displayedResumeSnapshot = null
            drainRetryScheduled = false
            pendingDrainReader = null
        }
        pending?.entry?.releaseFromGl()
        releaseSurfaceControl(sc)
        runCatching { oldReader?.setOnImageAvailableListener(null, null) }
        workerThread.quitSafely()
        runCatching { workerThread.join(500L) }
        held?.releaseFromHold()
        closeImageReaderSafe(oldReader, orphaned)
        pendingStash?.let(::closeSnapshotSafe)
        displayedStash?.let(::closeSnapshotSafe)
    }

    private fun attachChildSurfaceControl(holder: SurfaceHolder) {
        if (released.get()) return
        val parentSc = surfaceView.surfaceControl
        if (!parentSc.isValid) return

        val newSc = SurfaceControl.Builder()
            .setParent(parentSc)
            .setName(LAYER_NAME)
            .setOpaque(true)
            .build()
        val newReader = ImageReader.newInstance(
            16,
            16,
            ImageFormat.PRIVATE,
            MAX_IMAGES,
            readerUsage,
        )
        newReader.setOnImageAvailableListener(::onImageAvailable, workerHandler)
        workerHandler.removeCallbacks(clipWatchdogRunnable)
        workerHandler.removeCallbacks(drainRetryRunnable)

        val frame = holder.surfaceFrame
        val w = surfaceView.width.takeIf { it > 0 } ?: frame.width()
        val h = surfaceView.height.takeIf { it > 0 } ?: frame.height()
        val oldSc: SurfaceControl?
        val oldReader: ImageReader?
        val oldPending: PendingGlSample?
        val oldHeld: FrameEntry?
        val orphaned: List<FrameEntry>
        val stash: ResumeSnapshot?
        val prevDisplayed: ResumeSnapshot?
        synchronized(stateLock) {
            oldSc = childControl
            childControl = newSc
            oldReader = imageReader
            imageReader = newReader
            oldPending = pendingGlFrame
            pendingGlFrame = null
            oldHeld = lastPresentedEntry
            lastPresentedEntry = null
            lastPresentedCrop = null
            lastPresentedDataSpace = DataSpace.DATASPACE_UNKNOWN
            orphaned = activeSfEntries.toList()
            activeSfEntries.clear()
            stash = pendingResumeSnapshot
            pendingResumeSnapshot = null
            prevDisplayed = displayedResumeSnapshot
            displayedResumeSnapshot = null
            drainRetryScheduled = false
            pendingDrainReader = null
            parentWidth = w
            parentHeight = h
            lastAppliedCropW = -1
            lastAppliedCropH = -1
            lastAppliedDstW = -1
            lastAppliedDstH = -1
            lastAppliedDataSpace = DataSpace.DATASPACE_UNKNOWN
        }
        firstBackdropPending.set(true)
        lastBackdropQueueNs = 0L
        clipFirstFramePresented.set(false)
        clipFrameCount.set(0)

        oldPending?.entry?.releaseFromGl()
        oldHeld?.releaseFromHold()
        releaseSurfaceControl(oldSc)
        if (oldReader != null || orphaned.isNotEmpty()) {
            runCatching { oldReader?.setOnImageAvailableListener(null, null) }
            workerHandler.post { closeImageReaderSafe(oldReader, orphaned) }
        }
        prevDisplayed?.let(::postCloseSnapshot)

        val presentedStash = if (stash != null && !stash.closed.get() && !stash.entry.isClosed()) {
            synchronized(stateLock) {
                displayedResumeSnapshot = stash
            }
            runCatching {
                SurfaceControl.Transaction().use { tx ->
                    val dest = VideoSurfaceGeometry.computeAspectFitRect(
                        stash.crop.width(),
                        stash.crop.height(),
                        w,
                        h,
                    )
                    tx.setLayer(newSc, 1)
                    tx.setOpaque(newSc, true)
                    tx.setVisibility(newSc, true)
                    if (w > 0 && h > 0) {
                        tx.setGeometry(
                            newSc,
                            stash.crop,
                            Rect(dest[0], dest[1], dest[2], dest[3]),
                            SurfaceControl.BUFFER_TRANSFORM_IDENTITY,
                        )
                    } else {
                        tx.setCrop(newSc, stash.crop)
                    }
                    if (stash.dataSpace != DataSpace.DATASPACE_UNKNOWN) {
                        tx.setDataSpace(newSc, stash.dataSpace)
                    }
                    tx.setBuffer(newSc, stash.entry.data.hardwareBuffer, null) { releaseFence ->
                        runCatching { releaseFence?.close() }
                        onResumeSnapshotReleasedBySf(stash)
                    }
                    tx.apply()
                }
                true
            }.onFailure {
                Log.w(TAG, "Failed to restore 4K snapshot buffer: ${it.message}")
                synchronized(stateLock) {
                    if (displayedResumeSnapshot === stash) {
                        displayedResumeSnapshot = null
                    }
                }
                postCloseSnapshot(stash)
            }.getOrDefault(false)
        } else {
            stash?.let(::postCloseSnapshot)
            false
        }

        if (presentedStash && stash != null && stash.entry.retainForGl()) {
            val prevPending: PendingGlSample?
            val accepted: Boolean
            synchronized(stateLock) {
                if (!released.get() && displayedResumeSnapshot === stash) {
                    prevPending = pendingGlFrame
                    pendingGlFrame = PendingGlSample(
                        entry = stash.entry,
                        forceImmediate = true,
                        fromResumeSnapshot = true,
                    )
                    accepted = true
                } else {
                    prevPending = null
                    accepted = false
                }
            }
            prevPending?.entry?.releaseFromGl()
            if (accepted) {
                onBackdropFrameReady()
            } else {
                stash.entry.releaseFromGl()
            }
        }

        if (!presentedStash) {
            runCatching {
                SurfaceControl.Transaction().use { tx ->
                    tx.setLayer(newSc, 1)
                    tx.setOpaque(newSc, true)
                    tx.setVisibility(newSc, true)
                    tx.apply()
                }
            }
        }
        Log.i(TAG, "Attached $LAYER_NAME SurfaceControl (${w}x${h}, restored4kSnapshot=$presentedStash)")
        notifyInputSurfaceChanged(newReader.surface, presentedStash)
    }

    private fun detachChildSurfaceControl() {
        notifyInputSurfaceChanged(null, false)
        workerHandler.removeCallbacks(clipWatchdogRunnable)
        workerHandler.removeCallbacks(drainRetryRunnable)
        val pending: PendingGlSample?
        val heldEntry: FrameEntry?
        val sc: SurfaceControl?
        val oldReader: ImageReader?
        val orphaned: List<FrameEntry>
        val oldPendingStash: ResumeSnapshot?
        var oldDisplayedStash: ResumeSnapshot?
        val stashUsesOldReader: Boolean
        val stashed: Boolean
        synchronized(stateLock) {
            pending = pendingGlFrame
            pendingGlFrame = null
            sc = childControl
            childControl = null
            oldReader = imageReader
            imageReader = null
            orphaned = activeSfEntries.toList()
            activeSfEntries.clear()
            heldEntry = lastPresentedEntry
            val heldCrop = lastPresentedCrop
            val heldDataSpace = lastPresentedDataSpace
            lastPresentedEntry = null
            lastPresentedCrop = null
            lastPresentedDataSpace = DataSpace.DATASPACE_UNKNOWN
            oldPendingStash = pendingResumeSnapshot
            pendingResumeSnapshot = null
            oldDisplayedStash = displayedResumeSnapshot
            displayedResumeSnapshot = null
            if (!released.get() && oldReader != null && heldEntry != null && !heldEntry.isClosed() && heldCrop != null) {
                pendingResumeSnapshot = ResumeSnapshot(heldEntry, oldReader, heldCrop, heldDataSpace)
                stashUsesOldReader = true
                stashed = true
            } else if (!released.get() && oldDisplayedStash != null && !oldDisplayedStash.closed.get() && !oldDisplayedStash.entry.isClosed()) {
                // Rapid back-to-back app switch before live Frame #1 arrived: keep previous 4K snapshot.
                pendingResumeSnapshot = oldDisplayedStash
                oldDisplayedStash = null
                stashUsesOldReader = false
                stashed = true
            } else {
                stashUsesOldReader = false
                stashed = false
            }
            drainRetryScheduled = false
            pendingDrainReader = null
            lastAppliedCropW = -1
            lastAppliedCropH = -1
            lastAppliedDstW = -1
            lastAppliedDstH = -1
            lastAppliedDataSpace = DataSpace.DATASPACE_UNKNOWN
        }
        firstBackdropPending.set(true)
        lastBackdropQueueNs = 0L
        clipFirstFramePresented.set(false)
        clipFrameCount.set(0)

        pending?.entry?.releaseFromGl()
        releaseSurfaceControl(sc)
        oldPendingStash?.let(::postCloseSnapshot)
        oldDisplayedStash?.let(::postCloseSnapshot)
        if (stashUsesOldReader) {
            runCatching { oldReader?.setOnImageAvailableListener(null, null) }
            workerHandler.post {
                synchronized(glFrameLock) {
                    for (entry in orphaned) {
                        entry.releaseFromSurfaceFlinger(null)
                    }
                    runCatching { oldReader?.discardFreeBuffers() }
                }
            }
        } else {
            heldEntry?.releaseFromHold()
            if (oldReader != null || orphaned.isNotEmpty()) {
                runCatching { oldReader?.setOnImageAvailableListener(null, null) }
                workerHandler.post { closeImageReaderSafe(oldReader, orphaned) }
            }
        }
        Log.i(TAG, "Detached $LAYER_NAME SurfaceControl (orphanedSf=${orphaned.size}, stashed4k=$stashed)")
    }

    private fun onResumeSnapshotReleasedBySf(stash: ResumeSnapshot) {
        val shouldClose = synchronized(stateLock) {
            if (displayedResumeSnapshot === stash) {
                displayedResumeSnapshot = null
            }
            pendingResumeSnapshot !== stash
        }
        if (shouldClose) {
            postCloseSnapshot(stash)
        }
    }

    private fun postCloseSnapshot(stash: ResumeSnapshot) {
        if (released.get()) {
            closeSnapshotSafe(stash)
        } else {
            workerHandler.post { closeSnapshotSafe(stash) }
        }
    }

    private fun closeSnapshotSafe(stash: ResumeSnapshot) {
        if (!stash.closed.compareAndSet(false, true)) return
        synchronized(glFrameLock) {
            val clearedPending = synchronized(stateLock) {
                if (pendingGlFrame?.entry === stash.entry) {
                    pendingGlFrame = null
                    true
                } else {
                    false
                }
            }
            if (clearedPending) {
                stash.entry.releaseFromGl()
            }
            runCatching { stash.reader.setOnImageAvailableListener(null, null) }
            stash.entry.releaseFromSurfaceFlinger(null)
            stash.entry.releaseFromHold()
            runCatching { stash.reader.close() }
        }
    }

    private fun releaseSurfaceControl(sc: SurfaceControl?) {
        if (sc == null) return
        runCatching {
            SurfaceControl.Transaction().use { tx ->
                if (sc.isValid) {
                    tx.setBuffer(sc, null)
                    tx.setVisibility(sc, false)
                    tx.reparent(sc, null)
                }
                tx.apply()
            }
        }
        runCatching { sc.release() }
    }

    private fun closeImageReaderSafe(reader: ImageReader?, orphanedEntries: List<FrameEntry>) {
        synchronized(glFrameLock) {
            runCatching { reader?.setOnImageAvailableListener(null, null) }
            for (entry in orphanedEntries) {
                entry.releaseFromSurfaceFlinger(null)
            }
            runCatching { reader?.close() }
        }
    }

    private fun reclaimOldestStaleSfEntries(keepNewest: Int): Int {
        val toReclaim = synchronized(stateLock) {
            val count = VideoSurfaceGeometry.staleEntriesToReclaim(activeSfEntries.size, keepNewest)
            if (count <= 0) {
                emptyList()
            } else {
                val list = ArrayList<FrameEntry>(count)
                val it = activeSfEntries.iterator()
                while (it.hasNext() && list.size < count) {
                    list.add(it.next())
                    it.remove()
                }
                list
            }
        }
        for (entry in toReclaim) {
            entry.releaseFromSurfaceFlinger(null)
        }
        return toReclaim.size
    }

    private fun scheduleDrainRetry(reader: ImageReader) {
        val shouldPost = synchronized(stateLock) {
            if (released.get() || reader !== imageReader || drainRetryScheduled) {
                false
            } else {
                drainRetryScheduled = true
                pendingDrainReader = reader
                true
            }
        }
        if (shouldPost) {
            workerHandler.postDelayed(drainRetryRunnable, DRAIN_RETRY_MS)
        }
    }

    private fun notifyInputSurfaceChanged(surface: Surface?, hasResumeSnapshot: Boolean) {
        if (Looper.myLooper() == Looper.getMainLooper()) {
            onInputSurfaceChanged(surface, hasResumeSnapshot)
        } else {
            mainHandler.post {
                if (!released.get()) {
                    onInputSurfaceChanged(surface, hasResumeSnapshot)
                }
            }
        }
    }

    private fun onImageAvailable(reader: ImageReader) {
        val isCurrentReader = synchronized(stateLock) { !released.get() && reader === imageReader }
        if (!isCurrentReader) {
            runCatching { reader.acquireLatestImage()?.close() }
            return
        }

        val image = runCatching { reader.acquireLatestImage() }.getOrElse { err ->
            val count = imageErrorCount.incrementAndGet()
            if (count <= 5 || count % 60 == 0) {
                Log.w(TAG, "acquireLatestImage failed (#$count): ${err.message}")
            }
            val reclaimed = reclaimOldestStaleSfEntries(keepNewest = 2)
            if (reclaimed > 0) {
                Log.w(TAG, "Reclaimed $reclaimed stale SurfaceFlinger frame slot(s); retrying acquireLatestImage")
                runCatching { reader.acquireLatestImage() }.getOrNull()
            } else {
                scheduleDrainRetry(reader)
                null
            }
        } ?: return

        val sc: SurfaceControl
        val dstW: Int
        val dstH: Int
        synchronized(stateLock) {
            val current = childControl
            if (released.get() || reader !== imageReader || current == null || !current.isValid) {
                runCatching { image.close() }
                return
            }
            sc = current
            dstW = parentWidth.takeIf { it > 0 } ?: surfaceView.width
            dstH = parentHeight.takeIf { it > 0 } ?: surfaceView.height
        }

        val hb = runCatching { image.hardwareBuffer }.getOrNull()
        if (hb == null) {
            runCatching { image.close() }
            return
        }
        val bufW = hb.width.coerceAtLeast(1)
        val bufH = hb.height.coerceAtLeast(1)
        val rawCrop = runCatching { image.cropRect }.getOrNull()
        val cropLeft = rawCrop?.left?.coerceIn(0, bufW) ?: 0
        val cropTop = rawCrop?.top?.coerceIn(0, bufH) ?: 0
        val cropRight = rawCrop?.right?.coerceIn(0, bufW) ?: bufW
        val cropBottom = rawCrop?.bottom?.coerceIn(0, bufH) ?: bufH
        val crop = if (cropRight > cropLeft && cropBottom > cropTop) {
            Rect(cropLeft, cropTop, cropRight, cropBottom)
        } else {
            Rect(0, 0, bufW, bufH)
        }

        val dataSpace = runCatching { image.dataSpace }.getOrDefault(DataSpace.DATASPACE_UNKNOWN)
        val acquireFence = runCatching { image.fence }.getOrNull()

        val nowNs = System.nanoTime()
        val firstPending = firstBackdropPending.get()
        val wantGlSample = VideoSurfaceGeometry.shouldSampleBackdrop(
            firstPending = firstPending,
            samplingAllowed = runCatching { isBackdropSamplingAllowed() }.getOrDefault(false),
            nowNs = nowNs,
            lastSampleNs = lastBackdropQueueNs,
            intervalNs = BACKDROP_SAMPLE_INTERVAL_NS,
        )

        val frameData = FrameData(
            hardwareBuffer = hb,
            cropLeft = crop.left,
            cropTop = crop.top,
            cropRight = crop.right,
            cropBottom = crop.bottom,
            bufferWidth = bufW,
            bufferHeight = bufH,
        )
        // Refs: 1 SurfaceFlinger + 1 hold (for 4K resume snapshot) + optional 1 GL sample.
        val entry = FrameEntry(
            image = image,
            data = frameData,
            hasInitialGlRef = wantGlSample,
        )

        synchronized(stateLock) {
            if (released.get() || reader !== imageReader || childControl !== sc || !sc.isValid) {
                runCatching { acquireFence?.close() }
                runCatching { hb.close() }
                runCatching { image.close() }
                return
            }
            activeSfEntries.add(entry)
        }

        val applied = runCatching {
            val needGeometry: Boolean
            val needDataSpace: Boolean
            synchronized(stateLock) {
                needGeometry = crop.width() != lastAppliedCropW ||
                    crop.height() != lastAppliedCropH ||
                    dstW != lastAppliedDstW ||
                    dstH != lastAppliedDstH
                needDataSpace = dataSpace != DataSpace.DATASPACE_UNKNOWN &&
                    dataSpace != lastAppliedDataSpace
                if (needGeometry) {
                    lastAppliedCropW = crop.width()
                    lastAppliedCropH = crop.height()
                    lastAppliedDstW = dstW
                    lastAppliedDstH = dstH
                }
                if (needDataSpace) {
                    lastAppliedDataSpace = dataSpace
                }
            }
            SurfaceControl.Transaction().use { tx ->
                if (needGeometry) {
                    tx.setLayer(sc, 1)
                    tx.setOpaque(sc, true)
                    tx.setVisibility(sc, true)
                    if (dstW > 0 && dstH > 0) {
                        val dest = VideoSurfaceGeometry.computeAspectFitRect(
                            crop.width(),
                            crop.height(),
                            dstW,
                            dstH,
                        )
                        tx.setGeometry(
                            sc,
                            crop,
                            Rect(dest[0], dest[1], dest[2], dest[3]),
                            SurfaceControl.BUFFER_TRANSFORM_IDENTITY,
                        )
                    } else {
                        tx.setCrop(sc, crop)
                    }
                }
                if (needDataSpace) {
                    tx.setDataSpace(sc, dataSpace)
                }
                tx.setBuffer(sc, hb, acquireFence) { releaseFence ->
                    synchronized(stateLock) {
                        activeSfEntries.remove(entry)
                    }
                    entry.releaseFromSurfaceFlinger(releaseFence)
                }
                tx.apply()
            }
            true
        }.onFailure {
            Log.w(TAG, "SurfaceControl setBuffer failed: ${it.message}")
            synchronized(stateLock) {
                activeSfEntries.remove(entry)
            }
            entry.releaseFromSurfaceFlinger(null)
        }.getOrDefault(false)

        if (!applied) {
            runCatching { acquireFence?.close() }
            if (wantGlSample) entry.releaseFromGl()
            entry.releaseFromHold()
            return
        }

        val prevHeld: FrameEntry?
        val heldCurrent: Boolean
        synchronized(stateLock) {
            if (!released.get() && reader === imageReader) {
                prevHeld = lastPresentedEntry
                lastPresentedEntry = entry
                lastPresentedCrop = crop
                lastPresentedDataSpace = dataSpace
                heldCurrent = true
            } else {
                prevHeld = null
                heldCurrent = false
            }
        }
        if (heldCurrent) {
            prevHeld?.releaseFromHold()
        } else {
            entry.releaseFromHold()
        }

        clipFrameCount.incrementAndGet()
        workerHandler.removeCallbacks(clipWatchdogRunnable)

        if (wantGlSample) {
            // Wait off the display path so mali_g310 sees completed VPU output before GL sampling.
            if (acquireFence != null) {
                runCatching {
                    if (acquireFence.isValid) {
                        acquireFence.await(Duration.ofMillis(33))
                    }
                }
                runCatching { acquireFence.close() }
            }
            val old: PendingGlSample?
            val accepted: Boolean
            synchronized(stateLock) {
                if (released.get() || reader !== imageReader) {
                    old = null
                    accepted = false
                } else {
                    old = pendingGlFrame
                    pendingGlFrame = PendingGlSample(
                        entry = entry,
                        forceImmediate = firstPending,
                        fromResumeSnapshot = false,
                    )
                    accepted = true
                }
            }
            old?.entry?.releaseFromGl()
            if (accepted) {
                firstBackdropPending.set(false)
                lastBackdropQueueNs = System.nanoTime()
                onBackdropFrameReady()
            } else {
                entry.releaseFromGl()
            }
        } else {
            runCatching { acquireFence?.close() }
        }

        if (clipFirstFramePresented.compareAndSet(false, true)) {
            mainHandler.post {
                if (!released.get()) {
                    onFirstFramePresented()
                }
            }
        }
    }

    private companion object {
        const val TAG = "ZLauncher"
        const val LAYER_NAME = "ZLauncher4KVideo"
        const val MAX_IMAGES = 8
        const val BACKDROP_SAMPLE_INTERVAL_NS = 650_000_000L
        const val DRAIN_RETRY_MS = 50L
        const val CLIP_WATCHDOG_MS = 2_500L
    }
}
