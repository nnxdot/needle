package fyi.nnx.needle.video

import android.net.Uri
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.TransferListener
import java.io.IOException
import java.util.concurrent.ExecutionException
import java.util.concurrent.Executors
import java.util.concurrent.Future

/**
 * A music video's picture read in BOUNDED parts (the owner's real phone, 2026-11-25): ExoPlayer's
 * progressive source asks ONE open-ended range (`bytes=N-`) from the start and at each seek, and
 * the video service slows an open-ended request to about the playing rate or less, so the
 * picture starved (12.7 s to its first frame, 3.4 s behind the sound). Bounded ranges come at
 * full speed, as the core reads the sound and as the Windows picture engine reads its picture.
 *
 * Each read is cut into parts of [part] bytes (`bytes=a-b`, the link's headers on each, each its
 * own connection from [upstream]), with [ahead] parts more on their way while one is read. A
 * failed part ends the read with that part's own error (a refusal still gives a fresh link, as
 * before); nothing more is asked after it. The parts are read on a small pool of their own,
 * never on the thread that draws.
 */
@UnstableApi
class PartedDataSource(
    private val upstream: DataSource.Factory,
    private val part: Long = PART,
    private val ahead: Int = AHEAD,
) : DataSource {
    class Factory(private val upstream: DataSource.Factory) : DataSource.Factory {
        override fun createDataSource(): DataSource = PartedDataSource(upstream)
    }

    private var spec: DataSpec? = null
    /** The next byte to give, and the end of this read (exclusive; LENGTH_UNSET: not known). */
    private var at = 0L
    private var end = C.LENGTH_UNSET.toLong()
    /** The whole file's length, from the first part's Content-Range. */
    @Volatile
    private var total = C.LENGTH_UNSET.toLong()
    /** The parts on their way, in order: each its start and its bytes. */
    private val queue = ArrayDeque<Pair<Long, Future<ByteArray>>>()
    /** The next part's start not asked yet. */
    private var nextStart = 0L
    private var current: ByteArray? = null
    private var currentStart = 0L
    @Volatile
    private var headers: Map<String, List<String>> = emptyMap()
    private var failed = false

    override fun addTransferListener(transferListener: TransferListener) {
        // Each part's own HTTP source counts its request (the factory's listener).
    }

    override fun open(dataSpec: DataSpec): Long {
        spec = dataSpec
        failed = false
        at = dataSpec.position
        end = if (dataSpec.length != C.LENGTH_UNSET.toLong()) dataSpec.position + dataSpec.length else C.LENGTH_UNSET.toLong()
        nextStart = at
        queue.clear()
        current = null
        // The first part at once: it says the file's whole length.
        fill()
        val first = take() ?: return 0
        current = first
        currentStart = at
        if (end == C.LENGTH_UNSET.toLong() && total != C.LENGTH_UNSET.toLong()) end = total
        fill()
        return if (end == C.LENGTH_UNSET.toLong()) C.LENGTH_UNSET.toLong() else end - at
    }

    /** Asks parts until [ahead] + 1 are on their way (or the end is reached). */
    private fun fill() {
        val dataSpec = spec ?: return
        while (!failed && queue.size < ahead + 1) {
            val limit = if (end != C.LENGTH_UNSET.toLong()) end else if (total != C.LENGTH_UNSET.toLong()) total else Long.MAX_VALUE
            if (nextStart >= limit) return
            // Before the length is known, only one part is out.
            if (total == C.LENGTH_UNSET.toLong() && end == C.LENGTH_UNSET.toLong() && queue.isNotEmpty()) return
            val start = nextStart
            val length = minOf(part, limit - start)
            nextStart = start + length
            queue.addLast(start to pool.submit<ByteArray> { readPart(dataSpec, start, length) })
        }
    }

    private fun readPart(dataSpec: DataSpec, start: Long, length: Long): ByteArray {
        val source = upstream.createDataSource()
        try {
            val asked = dataSpec.buildUpon().setPosition(start).setLength(length).build()
            val opened = source.open(asked)
            if (total == C.LENGTH_UNSET.toLong()) {
                val heads = source.responseHeaders
                synchronized(this) { if (headers.isEmpty()) headers = heads }
                totalFrom(heads)?.let { synchronized(this) { if (total == C.LENGTH_UNSET.toLong()) total = it } }
            }
            val size = if (opened != C.LENGTH_UNSET.toLong()) minOf(opened, length) else length
            val out = java.io.ByteArrayOutputStream(size.toInt().coerceAtLeast(0))
            val buffer = ByteArray(64 * 1024)
            while (out.size() < length) {
                val n = source.read(buffer, 0, minOf(buffer.size.toLong(), length - out.size()).toInt())
                if (n == C.RESULT_END_OF_INPUT) break
                out.write(buffer, 0, n)
            }
            return out.toByteArray()
        } finally {
            runCatching { source.close() }
        }
    }

    /** The next part's bytes, or null at the end; its own error when it failed. */
    private fun take(): ByteArray? {
        val (_, future) = queue.removeFirstOrNull() ?: return null
        return try {
            future.get()
        } catch (e: ExecutionException) {
            failed = true
            queue.forEach { it.second.cancel(false) }
            queue.clear()
            throw (e.cause as? IOException) ?: IOException(e.cause)
        } catch (e: InterruptedException) {
            Thread.currentThread().interrupt()
            throw java.io.InterruptedIOException()
        }
    }

    override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
        if (length == 0) return 0
        if (end != C.LENGTH_UNSET.toLong() && at >= end) return C.RESULT_END_OF_INPUT
        var bytes = current
        while (bytes == null || at >= currentStart + bytes.size) {
            // A short part (the file's end, its length not known): nothing more.
            if (bytes != null && bytes.size.toLong() < part && total == C.LENGTH_UNSET.toLong()) return C.RESULT_END_OF_INPUT
            val nextAt = queue.firstOrNull()?.first ?: return C.RESULT_END_OF_INPUT
            val next = take() ?: return C.RESULT_END_OF_INPUT
            currentStart = nextAt
            bytes = next
            current = next
            fill()
            if (next.isEmpty()) return C.RESULT_END_OF_INPUT
        }
        val from = (at - currentStart).toInt()
        val n = minOf(length, bytes.size - from)
        System.arraycopy(bytes, from, buffer, offset, n)
        at += n
        return n
    }

    override fun getUri(): Uri? = spec?.uri

    override fun getResponseHeaders(): Map<String, List<String>> = headers

    override fun close() {
        // Parts still on their way finish on their own (a bounded part, never a run of them).
        queue.forEach { it.second.cancel(false) }
        queue.clear()
        current = null
        spec = null
    }

    companion object {
        /** A part: 1 MB, as the Windows picture engine reads. */
        const val PART = 1L shl 20
        /** Parts on their way beside the one read now (Windows: two readers ahead). */
        const val AHEAD = 2

        /** The few threads the parts are read on. */
        private val pool = Executors.newFixedThreadPool(AHEAD + 1) { r -> Thread(r, "needle-picture-part").apply { isDaemon = true } }

        /** "bytes 0-1048575/52345678" → 52345678. */
        private fun totalFrom(heads: Map<String, List<String>>): Long? {
            val range = heads.entries.firstOrNull { it.key.equals("Content-Range", ignoreCase = true) }?.value?.firstOrNull() ?: return null
            return range.substringAfterLast('/', "").trim().toLongOrNull()
        }
    }
}
