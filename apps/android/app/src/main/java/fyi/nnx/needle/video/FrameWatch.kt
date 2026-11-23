package fyi.nnx.needle.video

import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.view.FrameMetrics
import android.view.Window

/**
 * Test builds only (the glass trial, GLASS-TRIAL.md): the frames the window really drew in the
 * last 10 s, from the system's own frame metrics (nothing is drawn for it, and a still screen
 * gives no frames): how many, how many were slow (past their deadline, or 16.7 ms before Android
 * 12), and the worst. For "Video facts", so the owner's phone gives real numbers.
 */
object FrameWatch {
    private val times = ArrayDeque<Long>()
    private val costs = ArrayDeque<Long>()
    private val slow = ArrayDeque<Boolean>()
    private var started = false

    fun start(window: Window) {
        if (started) return
        started = true
        val thread = HandlerThread("needle-frames").apply { start() }
        window.addOnFrameMetricsAvailableListener({ _, metrics, _ ->
            val total = metrics.getMetric(FrameMetrics.TOTAL_DURATION)
            val deadline = if (Build.VERSION.SDK_INT >= 31) metrics.getMetric(FrameMetrics.DEADLINE) else 16_666_667L
            val now = android.os.SystemClock.elapsedRealtime()
            synchronized(this) {
                times.addLast(now); costs.addLast(total); slow.addLast(total > deadline)
                trim(now)
            }
        }, Handler(thread.looper))
    }

    private fun trim(now: Long) {
        while (times.firstOrNull()?.let { now - it > 10_000 } == true) { times.removeFirst(); costs.removeFirst(); slow.removeFirst() }
    }

    fun text(glassTrial: Boolean): String = synchronized(this) {
        trim(android.os.SystemClock.elapsedRealtime())
        val n = times.size
        val late = slow.count { it }
        val worst = (costs.maxOrNull() ?: 0L) / 1_000_000.0
        val share = if (n > 0) late * 100.0 / n else 0.0
        "Frames, last 10 s: $n, slow $late (${"%.1f".format(share)} %), worst ${"%.1f".format(worst)} ms; glass trial ${if (glassTrial) "on" else "off"}"
    }
}
