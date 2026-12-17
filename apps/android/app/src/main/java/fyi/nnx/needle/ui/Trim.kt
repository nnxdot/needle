package fyi.nnx.needle.ui

import android.graphics.Bitmap
import android.graphics.Color
import android.util.LruCache
import coil3.size.Size
import androidx.compose.runtime.Composable
import coil3.request.transformations
import coil3.transform.Transformation

/**
 * Covers taken from videos often come as a square with see-through or black bands around a
 * wide frame. This finds the picture inside, so it can fill the square like any cover.
 */
fun trimBars(input: Bitmap): Bitmap {
    val w = input.width
    val h = input.height
    if (w < 16 || h < 16) return input
    val step = maxOf(1, minOf(w, h) / 64)

    // A band is empty when every sampled pixel is see-through, or near black and flat.
    // Reading whole rows/columns via getPixels avoids per-pixel JNI overhead.
    val rowBuf = IntArray(w)
    val colBuf = IntArray(h)
    fun emptyLine(buf: IntArray, len: Int): Boolean {
        var lo = 255
        var hi = 0
        var i = 0
        while (i < len) {
            val p = buf[i]
            if (Color.alpha(p) >= 24) {
                val luma = (Color.red(p) * 3 + Color.green(p) * 6 + Color.blue(p)) / 10
                if (luma > 28) return false
                if (luma < lo) lo = luma
                if (luma > hi) hi = luma
            }
            i += step
        }
        return hi - lo < 16
    }
    fun rowEmpty(y: Int): Boolean {
        input.getPixels(rowBuf, 0, w, 0, y, w, 1)
        return emptyLine(rowBuf, w)
    }
    fun colEmpty(x: Int): Boolean {
        input.getPixels(colBuf, 0, 1, x, 0, 1, h)
        return emptyLine(colBuf, h)
    }

    var top = 0
    while (top < h / 2 && rowEmpty(top)) top += step
    var bottom = h - 1
    while (bottom > h / 2 && rowEmpty(bottom)) bottom -= step
    var left = 0
    while (left < w / 2 && colEmpty(left)) left += step
    var right = w - 1
    while (right > w / 2 && colEmpty(right)) right -= step

    val width = right - left + 1
    val height = bottom - top + 1
    // Nothing to trim, or so much that it was the picture itself (a dark cover).
    if ((top == 0 && left == 0 && bottom == h - 1 && right == w - 1) || width < w / 4 || height < h / 4) return input
    return Bitmap.createBitmap(input, left, top, width, height)
}

/** [trimBars] for Coil, so every cover it loads fills its frame. */
class TrimBars : Transformation() {
    override val cacheKey = "trim-bars-1"
    override suspend fun transform(input: Bitmap, size: Size): Bitmap = trimBars(input)
}

/** Shared stateless [TrimBars] instance to avoid per-request allocations during scrolling. */
val TrimBarsInstance = TrimBars()

/**
 * Cached `File.lastModified()` timestamps for local cover/artist/playlist pictures so scrolling
 * and recomposition do not issue synchronous `stat()` syscalls on the main thread.
 * Cleared whenever the library or an artist/playlist picture changes (`invalidateFileStamps`).
 */
private val fileStamps = LruCache<String, Pair<Long, Long>>(2048)

fun cachedFileStamp(path: String): Long {
    // External edits need not emit a library change. Retry missing files immediately.
    val now = android.os.SystemClock.elapsedRealtime()
    fileStamps.get(path)?.let { (checked, stamp) -> if (now - checked < 1500L) return stamp }
    val stamp = java.io.File(path).lastModified()
    if (stamp > 0L) fileStamps.put(path, now to stamp)
    return stamp
}

fun invalidateFileStamps() {
    fileStamps.evictAll()
    clearCoverSeeds()
}

/** A cover to load, with any bands around the picture trimmed (see [trimBars]). */
@Composable
fun coverRequest(model: Any?): coil3.request.ImageRequest = fileRequest(model, trim = true)

/**
 * A picture to load. A file changed in place (an artist's own picture or logo chosen again, at
 * the same path) is a new picture: its time of change is in the cache key and in what the
 * request is remembered by, or the last picture would show from memory.
 */
@Composable
fun fileRequest(model: Any?, trim: Boolean = false): coil3.request.ImageRequest {
    val context = androidx.compose.ui.platform.LocalContext.current
    val path = (model as? android.net.Uri)?.takeIf { it.scheme == "file" }?.path
    val changed = path?.let(::cachedFileStamp)
    // The same request while the picture is the same, so a redraw does not ask Coil again.
    return androidx.compose.runtime.remember(model, context, changed, trim) {
        coil3.request.ImageRequest.Builder(context)
            .data(model)
            .apply {
                if (trim) transformations(TrimBarsInstance)
                if (changed != null) {
                    memoryCacheKey("$model@$changed")
                    diskCacheKey("$model@$changed")
                }
            }
            .build()
    }
}
