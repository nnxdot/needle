package fyi.nnx.needle.ui

import android.view.TextureView
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.outlined.SmartDisplay
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.CatalogueVideo
import fyi.nnx.needle.core.Playback
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.video.VideoClock
import fyi.nnx.needle.video.VideoShow
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow

/**
 * Music videos in the app (DESIGN parts 11 to 14): the Video look in the big player and full
 * screen, the Song | Video switch, the small "Video" sign, and a source's videos as wide tiles.
 * The picture comes from [VideoShow]; the sound is Needle's own engine's.
 */
object VideoUi {
    /** The video the listener chose another look for (its id): the Video look comes back for the next video. */
    val optedOut = mutableStateOf<String?>(null)
    /** Full screen shows the playing video's picture. */
    val full = MutableStateFlow(false)
    /** Full screen was opened by the phone turning on its side (it closes when it stands up again). */
    var fullBySide = false
    /** The video whose full screen the listener closed while the phone lay on its side. */
    var sideClosed: String? = null

    /**
     * A press on Song | Video (DESIGN part 17): true to the video, false to the song, null when
     * none is on its way. The picture's room answers it at once, before the core's switch.
     */
    val pressedToVideo = mutableStateOf<Boolean?>(null)
    /** The playing song's video's still (its wide picture), known before the press and loaded ahead. */
    val videoStill = mutableStateOf<String?>(null)
    /** The still shows: from a press into the video until its first live frame (part 17; A3). */
    val stillOn = mutableStateOf(false)

    private val prefs get() = NeedleApp.instance.getSharedPreferences("player", android.content.Context.MODE_PRIVATE)

    /** Settings › Appearance › Player › Video glow (P4): off at the start, kept on the phone. */
    val glow = MutableStateFlow(runCatching { prefs.getBoolean("video_glow", false) }.getOrDefault(false))

    fun setGlow(on: Boolean) {
        glow.value = on
        prefs.edit().putBoolean("video_glow", on).apply()
    }

    /** Debug builds: a longer fade, for a picture in the middle of it (the file `fade-ms`). */
    private val debugFade: Int? by lazy {
        if (!fyi.nnx.needle.BuildConfig.DEBUG) null
        else runCatching { java.io.File(NeedleApp.instance.filesDir, "fade-ms").readText().trim().toInt() }.getOrNull()
    }

    /** The picture's fade at a switch: 0.25 s; none with Reduce motion (the picture changes at once). */
    fun fadeMs(reduce: Boolean): Int = debugFade ?: if (reduce) 0 else 250
}

/** The playing item is a video whose picture this app shows. */
fun Playback?.showsVideo(): Boolean {
    val c = this?.current ?: return false
    return VideoClock.offered() && c.isVideo && c.abilities?.video == true && this.picture != null
}

/** A switch from the playing song into its video is on its way (its first frame gets ready). */
fun Playback?.intoVideo(): Boolean {
    val p = this ?: return false
    return VideoClock.offered() && p.switchState != "none" && p.switchPicture != null && p.current?.isVideo != true
}

/**
 * How the video's picture stands (PORT-1123 A2, the owner's final rules): a `Card` (rounded,
 * the cover card's soft shadow, centred in its room), `Edge` (the whole width, from the top,
 * with a short soft melt at its foot: only when the whole frame is as wide as the free area), or
 * `Full` (full screen: as large as the screen lets it, on black).
 */
enum class StageShape { Card, Edge, Full }

/** The playing (or coming) video's shape, width over height: its frames', else its link's, else 16:9. */
@Composable
fun videoAspect(): Float {
    // Only the shape: the player is not drawn again at each other change of the picture's
    // state (a seek's place, a frame drawn: P5).
    val shown = VideoShow.shown.collectAsState()
    val aspect by remember { derivedStateOf { shown.value.let { (it.width.toFloat() / it.height.coerceAtLeast(1)).takeIf { a -> a > 0f } ?: (16f / 9f) } } }
    return aspect
}

/** The share of an edge-to-edge frame's height that melts into the backdrop at its foot. */
const val VideoMelt = 0.2f

/**
 * The video's picture (DESIGN parts 12 and 17; PORT-1123 A2 to A4). The whole frame always
 * shows, in its own shape, as large as the room lets it be: never cut, never stretched. The
 * Video look never draws the song's cover behind, under or beside it: before the first live
 * frame, after a press, the video's still (part 17), else the last frame kept, else the dark
 * backdrop. A paused video keeps its exact frame: the frame kept at the pause stands over the
 * new engine's until it plays again (A3). When the picture cannot show: its line under it, and
 * the sound plays on.
 */
@Composable
fun VideoStage(shape: StageShape, modifier: Modifier = Modifier, align: Alignment = Alignment.Center) {
    val shown by VideoShow.shown.collectAsState()
    val playbackState = NeedleApp.instance.playback.collectAsState()
    val isVideo by remember { derivedStateOf { playbackState.value?.current?.isVideo == true } }
    val paused by remember { derivedStateOf { playbackState.value?.playing != true } }
    val reduce = reduceMotion()
    // Shown only at the core's place: never the first frame of an old place (DESIGN part 12).
    val frame = isVideo && shown.frame && shown.placed && shown.drawn
    LaunchedEffect(frame) { if (frame) VideoUi.stillOn.value = false }
    val t by animateFloatAsState(if (frame) 1f else 0f, tween(VideoUi.fadeMs(reduce)), label = "picture")
    // The last frame kept (the player closed, the engine rested or went, the background), of
    // this picture only.
    val kept = VideoShow.kept?.takeIf { (shown.url == null || it.url == shown.url) && shown.failure == null && isVideo }
    // Paused where it was kept: that exact frame, over whatever the engine draws (A3).
    val keptHere = kept?.takeIf { paused && kotlin.math.abs(it.at - VideoClock.heard()) < 0.06 }
    val live = shown.url != null
    // From the press until the first live frame: the video's still (part 17).
    val still = VideoUi.videoStill.value?.takeIf { VideoUi.stillOn.value && !frame }
    val waiting = (isVideo || VideoUi.pressedToVideo.value == true) && !frame
    BoxWithConstraints(modifier.fillMaxSize(), contentAlignment = align) {
        val aspect = (shown.width.toFloat() / shown.height.coerceAtLeast(1)).takeIf { it > 0f } ?: (16f / 9f)
        val roomH = if (shown.failure != null && shape != StageShape.Full) (maxHeight - 40.dp).coerceAtLeast(0.dp) else maxHeight
        val w: Dp
        val h: Dp
        if (maxWidth / roomH.coerceAtLeast(1.dp) > aspect) { h = roomH; w = roomH * aspect } else { w = maxWidth; h = maxWidth / aspect }
        val corner = if (shape == StageShape.Card) RoundedCornerShape(12.dp) else RectangleShape
        // The melt of an edge-to-edge frame, on the pictures Compose draws (the texture has its own).
        val melt = if (shape == StageShape.Edge) Modifier.footMelt() else Modifier
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Box(
                Modifier
                    .size(w, h)
                    // The cover card's soft shadow (a card only; an even shadow, never a box).
                    .then(if (shape == StageShape.Card) Modifier.shadow(22.dp, corner, ambientColor = Color.Black.copy(alpha = 0.45f), spotColor = Color.Black.copy(alpha = 0.45f)) else Modifier)
                    .clip(corner)
                    .semantics { contentDescription = "The video's picture" },
            ) {
                // The frame is not here yet (a press, back from the background, a slow link):
                // the still, else the last frame kept, in the picture's place, whole.
                if (waiting && keptHere == null) {
                    when {
                        still != null -> coil3.compose.AsyncImage(model = coverRequest(fileUri(still)), contentDescription = null, contentScale = ContentScale.Fit, modifier = Modifier.fillMaxSize().then(melt))
                        kept != null -> Image(kept.bitmap.asImageBitmap(), null, Modifier.fillMaxSize().then(melt), contentScale = ContentScale.FillBounds)
                    }
                }
                AndroidView(
                    factory = { context ->
                        val texture = TextureView(context).also { VideoShow.attach(it) }
                        android.widget.FrameLayout(context).apply {
                            addView(texture)
                            // The melt, in the view's own layer (a texture ignores Compose's
                            // mask): shown only for an edge-to-edge frame (see update).
                            addView(FootMask(context))
                        }
                    },
                    onRelease = { (it.getChildAt(0) as? TextureView)?.let(VideoShow::detach) },
                    // The view's own alpha (a texture fades itself); no engine: nothing shows
                    // (never its empty white).
                    update = { holder ->
                        val texture = holder.getChildAt(0) as TextureView
                        texture.alpha = if (live) t else 0f
                        texture.visibility = if (live) android.view.View.VISIBLE else android.view.View.INVISIBLE
                        val edge = shape == StageShape.Edge
                        val layer = if (edge) android.view.View.LAYER_TYPE_HARDWARE else android.view.View.LAYER_TYPE_NONE
                        if (holder.layerType != layer) holder.setLayerType(layer, null)
                        holder.getChildAt(1).visibility = if (edge) android.view.View.VISIBLE else android.view.View.GONE
                    },
                    modifier = Modifier.fillMaxSize(),
                )
                keptHere?.let { Image(it.bitmap.asImageBitmap(), null, Modifier.fillMaxSize().then(melt), contentScale = ContentScale.FillBounds) }
            }
            shown.failure?.let { line ->
                Text(
                    line,
                    style = MaterialTheme.typography.bodyMedium,
                    color = Color.White.copy(alpha = 0.85f),
                    maxLines = 2,
                    modifier = Modifier.padding(top = 10.dp, start = 8.dp, end = 8.dp),
                )
            }
        }
    }
}

/** An edge-to-edge frame's foot melts into what is under it (Compose drawing, in its own layer). */
private fun Modifier.footMelt(): Modifier = this
    .graphicsLayer { compositingStrategy = androidx.compose.ui.graphics.CompositingStrategy.Offscreen }
    .drawWithContent {
        drawContent()
        drawRect(
            Brush.verticalGradient(*meltStops().map { (at, a) -> (1f - VideoMelt + VideoMelt * at) to Color.Black.copy(alpha = a) }.toTypedArray()),
            blendMode = androidx.compose.ui.graphics.BlendMode.DstIn,
        )
    }

/** The melt's stops (place in the melt, 0 to 1; how much shows): a smooth step, with no line where it begins. */
private fun meltStops(): List<Pair<Float, Float>> = listOf(0f, 0.25f, 0.5f, 0.75f, 1f).map { s -> s to (1f - s * s * (3f - 2f * s)) }

/** The same melt over the video's texture, in its view's own hardware layer (DST_IN). */
private class FootMask(context: android.content.Context) : android.view.View(context) {
    private val paint = android.graphics.Paint().apply { xfermode = android.graphics.PorterDuffXfermode(android.graphics.PorterDuff.Mode.DST_IN) }

    override fun onDraw(canvas: android.graphics.Canvas) {
        val h = height.toFloat()
        val from = h * (1f - VideoMelt)
        val stops = meltStops()
        val alphas = stops.map { (_, a) -> (a * 255).toInt().coerceIn(0, 255) shl 24 }.toIntArray()
        paint.shader = android.graphics.LinearGradient(0f, from, 0f, h, alphas, stops.map { it.first }.toFloatArray(), android.graphics.Shader.TileMode.CLAMP)
        canvas.drawRect(0f, from, width.toFloat(), h, paint)
    }
}

/**
 * Song | Video (DESIGN part 12), only for an item that has both: the app's own row of choices
 * (More's Look row), smaller. The lit side moves at the press; while the other version gets
 * ready a small dot breathes on it (it stands still with Reduce motion); a second press turns
 * it round; a failed switch goes back, and the core's one line shows over the bar's empty band.
 * The place after it is the core's.
 */
@Composable
fun VersionSwitch(cover: Color, modifier: Modifier = Modifier) {
    val playbackState = NeedleApp.instance.playback.collectAsState()
    val other by remember { derivedStateOf { playbackState.value?.otherVersion } }
    val state by remember { derivedStateOf { playbackState.value?.switchState ?: "none" } }
    val isVideo by remember { derivedStateOf { playbackState.value?.current?.isVideo == true } }
    if (!VideoClock.offered() || (other == null && state == "none")) return
    val context = androidx.compose.ui.platform.LocalContext.current
    // The side pressed, until the core's switch is done (or turned round, or failed).
    var pressed by remember { mutableStateOf<Boolean?>(null) }
    var seen by remember { mutableStateOf(false) }
    var pressedAt by remember { androidx.compose.runtime.mutableLongStateOf(0L) }
    LaunchedEffect(state, isVideo, pressed) {
        val p = pressed ?: return@LaunchedEffect
        if (state != "none") seen = true
        else if (seen || isVideo == p) { pressed = null; seen = false }
        else {
            // The core changed it at once (paused) or never began: the side follows it after 2 s.
            delay((2000 - (android.os.SystemClock.elapsedRealtime() - pressedAt)).coerceAtLeast(0))
            pressed = null
        }
    }
    val lit = pressed ?: isVideo
    // The picture's room follows the press at once (cleared when the press ends); the still
    // shows from a press into the video until the first live frame.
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
        fyi.nnx.needle.video.PictureEngine.note("switch pressed: to ${if (toVideo) "video" else "song"} (state $state)")
        if (pressed != null || state != "none") {
            pressed = !lit
            seen = state != "none"
            pressedAt = android.os.SystemClock.elapsedRealtime()
            core.switchVersion()
        } else if (toVideo != lit) {
            pressed = toVideo
            seen = false
            pressedAt = android.os.SystemClock.elapsedRealtime()
            core.switchVersion()
        }
    }
    // The app's own row of choices (More's Look row: the same sliding pill), on one small
    // capsule of Needle's glass; each part its small icon and word (A1 of PORT-1123).
    Segments(
        listOf("Song", "Video"),
        if (lit) 1 else 0,
        30.dp,
        modifier.width(188.dp),
        icons = listOf(Icons.Rounded.MusicNote, Icons.Outlined.SmartDisplay),
        holder = Modifier.glass(CircleShape, cover = cover, shadow = 10.dp, solid = Color.White.copy(alpha = 0.13f), fill = Color.White.copy(alpha = 0.09f)),
        after = { i -> if ((i == 1) == lit && busy) Breathing(MaterialTheme.colorScheme.onPrimary) },
        // Test builds: a long press on "Video" copies the video's facts (P5b).
        onLong = if (fyi.nnx.needle.BuildConfig.TEST_LOG) ({ i -> if (i == 1) copyVideoFacts(context) }) else null,
    ) { i -> press(i == 1) }
}

/**
 * "Video glow" (DESIGN part 15, P4): the playing video far out of focus and a little zoomed,
 * filling the player behind its parts, under a dark veil. Made from small frames (96 px wide,
 * copied off the main thread, about one a second), each blending softly over the last; it stands
 * still with Reduce motion (one frame for each video). Android 12 and newer (a real blur).
 */
@Composable
fun VideoGlow(modifier: Modifier = Modifier) {
    if (android.os.Build.VERSION.SDK_INT < 31) return
    val reduce = reduceMotion()
    val playbackState = NeedleApp.instance.playback.collectAsState()
    val item by remember { derivedStateOf { playbackState.value?.current?.id } }
    var frame by remember { mutableStateOf<androidx.compose.ui.graphics.ImageBitmap?>(null) }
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
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier
                    .fillMaxSize()
                    .graphicsLayer { scaleX = 1.2f; scaleY = 1.2f }
                    .blur(64.dp, androidx.compose.ui.draw.BlurredEdgeTreatment.Rectangle),
            )
            // The veil: the parts read on any video.
            Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.38f)))
        }
    }
}

/**
 * Test builds only (`preview`, `debug`: `BuildConfig.TEST_LOG`; never a release): the video's
 * facts as a short text on the clipboard, for the owner to send (P5b).
 */
fun copyVideoFacts(context: android.content.Context) {
    if (!fyi.nnx.needle.BuildConfig.TEST_LOG) return
    val text = fyi.nnx.needle.video.PictureEngine.Facts.text()
    val clip = context.getSystemService(android.content.ClipboardManager::class.java) ?: return
    clip.setPrimaryClip(android.content.ClipData.newPlainText("Video facts", text))
    showMessage("Video facts copied")
}

/** The switch's quiet mark while the other version gets ready: a small dot that breathes. */
@Composable
private fun Breathing(color: Color) {
    val reduce = reduceMotion()
    val a = if (reduce) 0.7f else androidx.compose.animation.core.rememberInfiniteTransition(label = "getting ready").animateFloat(
        0.35f, 1f,
        androidx.compose.animation.core.infiniteRepeatable(tween(900), androidx.compose.animation.core.RepeatMode.Reverse),
        label = "breath",
    ).value
    Box(Modifier.size(6.dp).graphicsLayer { alpha = a }.clip(CircleShape).background(color))
}

/** The small "Video" sign beside a video's name (rows, the queue, the mini player). */
@Composable
fun VideoSign(tint: Color = MaterialTheme.colorScheme.onSurfaceVariant) {
    Text(
        "Video",
        style = MaterialTheme.typography.labelSmall.copy(fontSize = 10.sp, lineHeight = 12.sp),
        fontWeight = FontWeight.Medium,
        color = tint,
        maxLines = 1,
        modifier = Modifier.border(1.dp, tint.copy(alpha = 0.45f), RoundedCornerShape(4.dp)).padding(horizontal = 4.dp, vertical = 1.dp),
    )
}

/** Whether a row's song is a music video (the sign shows only where videos are offered). */
fun Song.signsVideo() = isVideo && VideoClock.offered()

/**
 * Full screen: the playing video's picture on black, as large as the screen lets it, the system
 * bars hidden. A tap shows the close button and the song's name for 3 s.
 */
@Composable
fun FullVideo(onClose: () -> Unit) {
    val playbackState = NeedleApp.instance.playback.collectAsState()
    val current by remember { derivedStateOf { playbackState.value?.current } }
    val song = current ?: return
    KeepScreenOn("video", true)
    androidx.activity.compose.BackHandler(onBack = onClose)
    val view = androidx.compose.ui.platform.LocalView.current
    DisposableEffect(Unit) {
        val window = (view.context as? android.app.Activity)?.window
        val bars = window?.let { androidx.core.view.WindowCompat.getInsetsController(it, view) }
        bars?.systemBarsBehavior = androidx.core.view.WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        bars?.hide(androidx.core.view.WindowInsetsCompat.Type.systemBars())
        onDispose { bars?.show(androidx.core.view.WindowInsetsCompat.Type.systemBars()) }
    }
    var chrome by remember { mutableStateOf(true) }
    LaunchedEffect(chrome) {
        if (chrome) {
            delay(3000)
            chrome = false
        }
    }
    Box(
        Modifier.fillMaxSize().background(Color.Black)
            .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null) { chrome = !chrome },
    ) {
        val glow by VideoUi.glow.collectAsState()
        if (playbackState.value.showsVideo()) {
            if (glow) VideoGlow()
            VideoStage(StageShape.Full)
        }
        else Cover(song.shownCover, Modifier.align(Alignment.Center).size(240.dp), RoundedCornerShape(12.dp), seed = song.album + song.artist)
        if (chrome) {
            Column(Modifier.align(Alignment.BottomStart).navigationBarsPadding().padding(24.dp)) {
                Text(song.shownTitle.ifEmpty { song.title }, color = Color.White, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(song.artist, color = Color.White.copy(alpha = 0.7f), style = MaterialTheme.typography.bodyLarge, maxLines = 1)
            }
            IconButton(onClick = onClose, modifier = Modifier.align(Alignment.TopEnd).statusBarsPadding().padding(12.dp).firstFocus()) {
                Icon(Icons.Rounded.Close, contentDescription = "Close full screen", tint = Color.White)
            }
        }
    }
}

/** The source's word for a video, in the app's words. */
fun videoKind(kind: String): String = when (kind.trim().lowercase()) {
    "omv", "music_video", "official", "official video" -> "Official video"
    "live" -> "Live"
    "performance" -> "Performance"
    "", "uvc", "ugc", "video" -> "Video"
    else -> kind.trim().replaceFirstChar { it.uppercase() }
}

/** Plays a source's videos from `start` (their sound in Needle's engine, their picture here). */
fun playSourceVideos(videos: List<CatalogueVideo>, start: Int) {
    if (videos.isEmpty()) return
    core.playCatalogueVideos(videos, start.coerceIn(0, videos.size - 1).toUInt())
}

/**
 * A source's music video as a wide tile, of the app's own tile parts: its picture (16:9) with
 * its length at the corner, its name, and its kind and artist with the source's mark under it.
 * A press plays it and the videos after it.
 */
@Composable
fun VideoTile(videos: List<CatalogueVideo>, i: Int, modifier: Modifier = Modifier) {
    val video = videos[i]
    val interaction = remember { MutableInteractionSource() }
    Column(modifier.pressScale(interaction).clickable(interactionSource = interaction, indication = null, role = Role.Button) { playSourceVideos(videos, i) }) {
        Box(Modifier.fillMaxWidth().aspectRatio(16f / 9f)) {
            Cover(video.cover.ifEmpty { null }, Modifier.fillMaxSize(), seed = video.title + video.artist)
            if (video.duration > 0) {
                Text(
                    time(video.duration),
                    style = MaterialTheme.typography.labelSmall,
                    color = Color.White,
                    modifier = Modifier.align(Alignment.BottomEnd).padding(6.dp).background(Color.Black.copy(alpha = 0.6f), RoundedCornerShape(4.dp)).padding(horizontal = 5.dp, vertical = 1.dp),
                )
            }
        }
        Text(video.title, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp))
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            SongMark(video.source)
            Text(
                listOf(videoKind(video.kind), video.artist).filter { it.isNotBlank() }.joinToString(" · "),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/** The wide tiles' width on a shelf. */
@Composable
fun videoTileWidth(): Dp = if (isWide()) 280.dp else 236.dp

/** A shelf of a source's videos (an artist's, an album's, a playlist's), on the app's shelf. */
@Composable
fun VideoShelf(title: String, videos: List<CatalogueVideo>, modifier: Modifier = Modifier) {
    if (videos.isEmpty() || !VideoClock.offered()) return
    Column(modifier) {
        SectionHeader(title, top = 12.dp)
        val w = videoTileWidth()
        LazyRow(contentPadding = PaddingValues(horizontal = Edge), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            itemsIndexed(videos, key = { _, v -> v.key }) { i, _ -> VideoTile(videos, i, Modifier.width(w)) }
        }
    }
}
