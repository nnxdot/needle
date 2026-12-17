package fyi.nnx.needle.m3e.player

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.runtime.saveable.rememberSaveable
import android.graphics.SurfaceTexture
import android.media.MediaPlayer
import android.view.Surface
import android.view.TextureView
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material.icons.rounded.Fullscreen
import androidx.compose.material3.IconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import coil3.compose.AsyncImage
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.m3e.LocalReduceMotion
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.kit.ConnectedGroup
import fyi.nnx.needle.ui.Ui
import fyi.nnx.needle.ui.VideoUi
import fyi.nnx.needle.ui.coverRequest
import fyi.nnx.needle.ui.fileUri
import fyi.nnx.needle.video.VideoClock
import fyi.nnx.needle.video.VideoShow
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

/**
 * The playing video's picture (DESIGN parts 12 and 17), in its own shape, as large as its room
 * lets it be: a rounded card in the player ([full] off), or on black full screen. Before the
 * first live frame: the video's still after a press, else the last frame kept; a paused video
 * keeps its exact frame. Never the song's cover. When the picture cannot show: its line under
 * it, and the sound plays on. The picture itself comes from [VideoShow] on a TextureView.
 */
@Composable
fun VideoPicture(modifier: Modifier = Modifier, full: Boolean = false, fill: Boolean = false) {
    val shown by VideoShow.shown.collectAsState()
    val playback = NeedleApp.instance.playback.collectAsState()
    val isVideo by remember { derivedStateOf { playback.value?.current?.isVideo == true } }
    val paused by remember { derivedStateOf { playback.value?.playing != true } }
    val reduce = LocalReduceMotion.current
    val frame = isVideo && shown.frame && shown.placed && shown.drawn
    LaunchedEffect(frame) { if (frame) VideoUi.stillOn.value = false }
    val t by animateFloatAsState(if (frame) 1f else 0f, tween(VideoUi.fadeMs(reduce)), label = "picture")
    val itemNow = playback.value?.current?.id
    val kept = VideoShow.kept?.takeIf { (shown.url == null || it.url == shown.url || (it.item != null && it.item == itemNow)) && shown.failure == null && isVideo }
    val keptHere = kept?.takeIf { paused && kotlin.math.abs(it.at - VideoClock.heard()) < 0.06 }
    val live = shown.url != null
    val still = VideoUi.videoStill.value?.takeIf { VideoUi.stillOn.value && !frame }
    val waiting = (isVideo || VideoUi.pressedToVideo.value == true) && !frame
    BoxWithConstraints(modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        val aspect = (shown.width.toFloat() / shown.height.coerceAtLeast(1)).takeIf { it > 0f } ?: (16f / 9f)
        val room = if (shown.failure != null && !full) (maxHeight - 48.dp).coerceAtLeast(0.dp) else maxHeight
        val w: Dp
        val h: Dp
        if (maxWidth / room.coerceAtLeast(1.dp) > aspect) { h = room; w = room * aspect } else { w = maxWidth; h = maxWidth / aspect }
        val zoom = if (fill && w > 0.dp && h > 0.dp) maxOf(maxWidth / w, room / h) else 1f
        val density = LocalDensity.current
        val lines = with(density) { minOf(w.toPx(), h.toPx()) }.toInt()
        LaunchedEffect(lines, full) { VideoShow.pictureView(lines, full) }
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Box(
                Modifier
                    .size(if (fill) this@BoxWithConstraints.maxWidth else w, if (fill) room else h)
                    .then(if (full) Modifier else Modifier.clip(M3Corners.Card))
                    .background(Color.Black)
                    .semantics { contentDescription = "The video's picture" },
            ) {
                Box(Modifier.align(Alignment.Center).requiredSize(w * zoom, h * zoom)) {
                    if (waiting && keptHere == null) {
                        when {
                            still != null -> AsyncImage(coverRequest(fileUri(still)), null, Modifier.fillMaxSize(), contentScale = ContentScale.FillBounds)
                            kept != null -> Image(kept.bitmap.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.FillBounds)
                        }
                    }
                    AndroidView(
                        factory = { context -> TextureView(context).also { VideoShow.attach(it) } },
                        onRelease = { VideoShow.detach(it) },
                        update = { texture ->
                            texture.alpha = if (live) t else 0f
                            texture.visibility = if (live) android.view.View.VISIBLE else android.view.View.INVISIBLE
                        },
                        modifier = Modifier.fillMaxSize(),
                    )
                    keptHere?.let { Image(it.bitmap.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.FillBounds) }
                }
            }
            shown.failure?.let { line ->
                Text(
                    line,
                    style = MaterialTheme.typography.bodyMedium,
                    color = if (full) Color.White.copy(alpha = 0.85f) else MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 2,
                    modifier = Modifier.padding(top = 10.dp, start = 8.dp, end = 8.dp),
                )
            }
        }
    }
}

/** Keep video actions together, separate from the favorite button beside the song title. */
@Composable
fun VideoLook(song: Song) {
    val ui = LocalPlayerUi.current
    Column(Modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally) {
        Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
            var fill by rememberSaveable(song.id) { mutableStateOf(false) }
            VideoPicture(
                Modifier.clickable(onClickLabel = if (fill) "Show the whole video" else "Fill the frame") { fill = !fill },
                fill = fill,
            )
        }
        Row(
            Modifier.widthIn(max = 288.dp).fillMaxWidth().padding(top = 6.dp, bottom = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        ) {
            IconButton(onClick = { ui.tool = Tool.Video }, modifier = Modifier.size(48.dp)) {
                Icon(Icons.Outlined.Info, "About this video")
            }
            VersionChoice(Modifier.weight(1f, fill = false))
            IconButton(onClick = { VideoUi.full.value = true }, modifier = Modifier.size(48.dp)) {
                Icon(Icons.Rounded.Fullscreen, "Show the video full screen")
            }
        }
    }
}

/**
 * Song | Video (DESIGN part 12), only for an item that has both, as one small connected group.
 * The lit side moves at the press (the picture's room follows it at once); while the other
 * version gets ready the words say so; the core's own line shows over the seek bar when a
 * switch is refused, and the side goes back.
 */
@Composable
fun VersionChoice(modifier: Modifier = Modifier) {
    val playback = NeedleApp.instance.playback.collectAsState()
    val other by remember { derivedStateOf { playback.value?.otherVersion } }
    val state by remember { derivedStateOf { playback.value?.switchState ?: "none" } }
    val isVideo by remember { derivedStateOf { playback.value?.current?.isVideo == true } }
    val hidden = !VideoClock.offered() || (other == null && state == "none")
    DisposableEffect(Unit) { onDispose { if (VideoUi.pressedToVideo.value != null) { VideoUi.pressedToVideo.value = null; VideoUi.stillOn.value = false } } }
    LaunchedEffect(hidden) { if (hidden && VideoUi.pressedToVideo.value != null) { VideoUi.pressedToVideo.value = null; VideoUi.stillOn.value = false } }
    if (hidden) return
    var pressed by remember { mutableStateOf<Boolean?>(null) }
    var seen by remember { mutableStateOf(false) }
    var pressedAt by remember { androidx.compose.runtime.mutableLongStateOf(0L) }
    LaunchedEffect(state, isVideo, pressed) {
        val p = pressed ?: return@LaunchedEffect
        if (state != "none") seen = true
        else if (seen || isVideo == p) { pressed = null; seen = false }
        else {
            delay((2000 - (android.os.SystemClock.elapsedRealtime() - pressedAt)).coerceAtLeast(0))
            pressed = null
        }
    }
    val refused by remember { derivedStateOf { playback.value?.let { it.errorKind == "source" && it.error?.contains("ends before this place") == true } == true } }
    LaunchedEffect(refused) { if (refused && pressed != null) { pressed = null; seen = false } }
    val lit = pressed ?: isVideo
    LaunchedEffect(pressed) {
        VideoUi.pressedToVideo.value = pressed
        when (pressed) {
            true -> VideoUi.stillOn.value = true
            false -> VideoUi.stillOn.value = false
            null -> {}
        }
    }
    val busy = pressed != null && state != "blending"
    val press: (Boolean) -> Unit = { toVideo ->
        if (toVideo) VideoUi.optedOut.value = null
        if (toVideo) fyi.nnx.needle.video.PictureEngine.Facts.switchPressed()
        if (pressed != null || state != "none") {
            pressed = !lit
            seen = state != "none"
            pressedAt = android.os.SystemClock.elapsedRealtime()
            NeedleApp.instance.core.switchVersion()
        } else if (toVideo != lit) {
            pressed = toVideo
            seen = false
            pressedAt = android.os.SystemClock.elapsedRealtime()
            NeedleApp.instance.core.switchVersion()
        }
    }
    ConnectedGroup(
        listOf("Song", if (busy && pressed == true) "Video…" else "Video"),
        if (lit) 1 else 0,
        { press(it == 1) },
        modifier = modifier.widthIn(max = 176.dp),
        check = false,
        compact = true,
    )
}

/**
 * "Video glow" (Settings › Appearance › Player › Video glow): the playing video far out of focus
 * behind the player's parts, under a veil, from small frames about once a second, each fading
 * over the last; still with Reduce motion. Android 12 and newer (a real blur).
 */
@Composable
fun VideoGlow(modifier: Modifier = Modifier) {
    if (android.os.Build.VERSION.SDK_INT < 31) return
    val reduce = LocalReduceMotion.current
    val playback = NeedleApp.instance.playback.collectAsState()
    val item by remember { derivedStateOf { playback.value?.current?.id } }
    var frame by remember { mutableStateOf<ImageBitmap?>(null) }
    LaunchedEffect(item, reduce) {
        while (true) {
            val small = VideoShow.smallFrame()
            if (small != null) {
                frame = small.asImageBitmap()
                if (reduce) break
            }
            delay(if (small == null) 500 else 1200)
        }
    }
    androidx.compose.animation.Crossfade(frame, modifier.fillMaxSize(), animationSpec = tween(if (reduce) 0 else 1000), label = "video glow") { shown ->
        if (shown != null) Box(Modifier.fillMaxSize()) {
            Image(
                shown,
                null,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize().graphicsLayer { scaleX = 1.2f; scaleY = 1.2f; alpha = 0.7f }.blur(64.dp),
            )
            Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background.copy(alpha = 0.55f)))
        }
    }
}

// ---------- The moving cover

/**
 * A moving cover (a video beside the songs, or an animated WebP or GIF), over and over, silent,
 * filling [modifier]'s frame (cut, not squeezed). The caller clips it (the cookie).
 */
@Composable
fun MovingPicture(path: String, modifier: Modifier = Modifier) {
    val ext = path.substringAfterLast('.', "").lowercase()
    if (ext == "webp" || ext == "gif") AnimatedPicture(path, modifier) else LoopingVideo(path, modifier)
}

@Composable
private fun AnimatedPicture(path: String, modifier: Modifier) {
    val context = androidx.compose.ui.platform.LocalContext.current
    val picture by produceState<android.graphics.drawable.Drawable?>(null, path) {
        value = withContext(Dispatchers.IO) {
            runCatching {
                if (android.os.Build.VERSION.SDK_INT >= 28) {
                    android.graphics.ImageDecoder.decodeDrawable(android.graphics.ImageDecoder.createSource(java.io.File(path)))
                } else {
                    android.graphics.BitmapFactory.decodeFile(path)?.let { android.graphics.drawable.BitmapDrawable(context.resources, it) }
                }
            }.getOrNull()
        }
    }
    val drawable = picture ?: return
    var tick by remember { mutableStateOf(0) }
    DisposableEffect(drawable) {
        drawable.callback = object : android.graphics.drawable.Drawable.Callback {
            override fun invalidateDrawable(who: android.graphics.drawable.Drawable) { tick++ }
            override fun scheduleDrawable(who: android.graphics.drawable.Drawable, what: Runnable, `when`: Long) {}
            override fun unscheduleDrawable(who: android.graphics.drawable.Drawable, what: Runnable) {}
        }
        if (android.os.Build.VERSION.SDK_INT >= 28 && drawable is android.graphics.drawable.AnimatedImageDrawable) {
            drawable.repeatCount = android.graphics.drawable.AnimatedImageDrawable.REPEAT_INFINITE
            drawable.start()
        }
        onDispose {
            if (android.os.Build.VERSION.SDK_INT >= 28 && drawable is android.graphics.drawable.AnimatedImageDrawable) drawable.stop()
            drawable.callback = null
        }
    }
    Canvas(modifier) {
        tick
        val w = drawable.intrinsicWidth.coerceAtLeast(1)
        val h = drawable.intrinsicHeight.coerceAtLeast(1)
        val scale = maxOf(size.width / w, size.height / h)
        val dw = (w * scale).toInt()
        val dh = (h * scale).toInt()
        val left = ((size.width - dw) / 2).toInt()
        val top = ((size.height - dh) / 2).toInt()
        drawable.setBounds(left, top, left + dw, top + dh)
        drawContext.canvas.nativeCanvas.let { drawable.draw(it) }
    }
}

@Composable
private fun LoopingVideo(path: String, modifier: Modifier) {
    val holder = remember(path) { arrayOfNulls<MediaPlayer>(1) }
    DisposableEffect(path) {
        onDispose {
            holder[0]?.release()
            holder[0] = null
        }
    }
    AndroidView(
        modifier = modifier,
        factory = { context ->
            TextureView(context).apply {
                val view = this
                surfaceTextureListener = object : TextureView.SurfaceTextureListener {
                    override fun onSurfaceTextureAvailable(texture: SurfaceTexture, width: Int, height: Int) {
                        runCatching {
                            holder[0]?.release()
                            holder[0] = MediaPlayer().apply {
                                setDataSource(path)
                                setSurface(Surface(texture))
                                isLooping = true
                                setVolume(0f, 0f)
                                setOnVideoSizeChangedListener { _, w, h -> fill(view, w, h) }
                                setOnPreparedListener { it.start() }
                                prepareAsync()
                            }
                        }
                    }

                    override fun onSurfaceTextureSizeChanged(texture: SurfaceTexture, width: Int, height: Int) {
                        holder[0]?.let { fill(view, it.videoWidth, it.videoHeight) }
                    }

                    override fun onSurfaceTextureDestroyed(texture: SurfaceTexture): Boolean {
                        holder[0]?.release()
                        holder[0] = null
                        return true
                    }

                    override fun onSurfaceTextureUpdated(texture: SurfaceTexture) {}
                }
            }
        },
    )
}

/** The video fills its view (cut at the sides or top, never squeezed). */
private fun fill(view: TextureView, videoWidth: Int, videoHeight: Int) {
    if (videoWidth <= 0 || videoHeight <= 0 || view.width <= 0 || view.height <= 0) return
    val w = view.width.toFloat()
    val h = view.height.toFloat()
    val scale = maxOf(w / videoWidth, h / videoHeight)
    view.setTransform(android.graphics.Matrix().apply { setScale(videoWidth * scale / w, videoHeight * scale / h, w / 2, h / 2) })
}

/** Opens the full-screen visualizer (for More's row). */
internal fun openFullVisualizer() { Ui.fullVisualizer.value = true }
