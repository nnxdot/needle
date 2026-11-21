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
import kotlinx.coroutines.launch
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

    /** Debug builds: a longer fade, for a picture in the middle of it (the file `fade-ms`). */
    private val debugFade: Int? by lazy {
        if (!fyi.nnx.needle.BuildConfig.DEBUG) null
        else runCatching { java.io.File(NeedleApp.instance.filesDir, "fade-ms").readText().trim().toInt() }.getOrNull()
    }

    /** The picture's fade at a switch: 0.25 s, a plainer 0.15 s with Reduce motion. */
    fun fadeMs(reduce: Boolean): Int = debugFade ?: if (reduce) 150 else 250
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
 * The picture where the cover sits (DESIGN part 12). One way for every layout, so nothing moves
 * when a square cover and a wide picture change places: the picture keeps the cover's room and
 * stands in its middle, as wide as the room lets it (`edge`: the immersive cover's room, from
 * edge to edge; else the cover's square, with its round corners). Under it, the cover (the
 * song's: DESIGN part 13) gives way to the first frame with one fade of 0.25 s (0.15 s with
 * Reduce motion), and back; never a black flash. Before the first frame: the last frame kept, or
 * the cover. When the picture cannot show: its line under it, and the sound plays on.
 */
@Composable
fun VideoStage(song: Song, edge: Boolean, modifier: Modifier = Modifier, coverUnder: Boolean = !edge) {
    val shown by VideoShow.shown.collectAsState()
    val playbackState = NeedleApp.instance.playback.collectAsState()
    val isVideo by remember { derivedStateOf { playbackState.value?.current?.isVideo == true } }
    val reduce = reduceMotion()
    // Shown only at the core's place: never the first frame of an old place (DESIGN part 12).
    val frame = isVideo && shown.frame && shown.placed && shown.drawn
    val t by animateFloatAsState(if (frame) 1f else 0f, tween(VideoUi.fadeMs(reduce)), label = "picture")
    // The last frame kept: while this picture comes back (the background), and while it fades
    // out (the way back to the song: no engine then).
    val kept = VideoShow.kept?.takeIf { shown.url == null || it.first == shown.url }?.second
    val live = shown.url != null
    BoxWithConstraints(modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        val aspect = (shown.width.toFloat() / shown.height.coerceAtLeast(1)).takeIf { it > 0f } ?: (16f / 9f)
        val roomW = if (edge) maxWidth else minOf(maxWidth, maxHeight)
        val roomH = if (edge) maxHeight else minOf(maxWidth, maxHeight)
        val w: Dp
        val h: Dp
        if (roomW / roomH > aspect) { h = roomH; w = roomH * aspect } else { w = roomW; h = roomW / aspect }
        val shape = if (edge) RectangleShape else RoundedCornerShape(12.dp)
        if (coverUnder) {
            Cover(song.shownCover, Modifier.size(roomW, roomH).graphicsLayer { alpha = 1f - t }, RoundedCornerShape(12.dp), seed = song.album + song.artist)
        }
        Box(Modifier.size(w, h).clip(shape).semantics { contentDescription = "The video's picture" }) {
            // The video plays but its frame is not here yet (back from the background, a slow
            // link) or cannot show: the last frame kept, else the cover, in the picture's place.
            if (isVideo && !frame) {
                if (kept != null && shown.failure == null) Image(kept.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
                else if (edge) Cover(song.shownCover, Modifier.fillMaxSize(), RectangleShape, seed = song.album + song.artist)
            }
            AndroidView(
                factory = { context -> TextureView(context).also { VideoShow.attach(it) } },
                onRelease = { VideoShow.detach(it) },
                // The view's own alpha (a TextureView fades itself); no engine: nothing shows
                // (never its empty white).
                update = { it.alpha = if (live) t else 0f },
                modifier = Modifier.fillMaxSize(),
            )
        }
        shown.failure?.let { line ->
            Text(
                line,
                style = MaterialTheme.typography.bodyMedium,
                color = Color.White.copy(alpha = 0.85f),
                modifier = Modifier.align(Alignment.BottomCenter).padding(8.dp).background(Color.Black.copy(alpha = 0.35f), RoundedCornerShape(8.dp)).padding(horizontal = 10.dp, vertical = 6.dp),
            )
        }
    }
}

/**
 * Song | Video (DESIGN part 12): Needle's own two-part pill, only for an item that has both.
 * The lit side moves at the press; while the other version gets ready a small mark breathes on
 * it (still with Reduce motion); a second press turns it round; a failed switch goes back (the
 * core's one line shows as a message). The place after it is the core's.
 */
@Composable
fun VersionSwitch(modifier: Modifier = Modifier) {
    val playbackState = NeedleApp.instance.playback.collectAsState()
    val other by remember { derivedStateOf { playbackState.value?.otherVersion } }
    val state by remember { derivedStateOf { playbackState.value?.switchState ?: "none" } }
    val isVideo by remember { derivedStateOf { playbackState.value?.current?.isVideo == true } }
    if (!VideoClock.offered() || (other == null && state == "none")) return
    // The side pressed, until the core's switch is done (or turned round, or failed).
    var pressed by remember { mutableStateOf<Boolean?>(null) }
    var seen by remember { mutableStateOf(false) }
    var pressedAt by remember { mutableStateOf(0L) }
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
    val busy = pressed != null && state != "blending"
    val press: (Boolean) -> Unit = { toVideo ->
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
    Row(
        modifier.clip(CircleShape).background(Color.Black.copy(alpha = 0.22f)).padding(3.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        listOf(false to "Song", true to "Video").forEach { (side, name) ->
            val on = side == lit
            Row(
                Modifier
                    .clip(CircleShape)
                    .background(if (on) Color.White.copy(alpha = 0.92f) else Color.Transparent)
                    .clickable(role = Role.Tab) { press(side) }
                    .semantics { selected = on }
                    .heightIn(min = 34.dp)
                    .padding(horizontal = 16.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(
                    name,
                    style = MaterialTheme.typography.labelLarge,
                    fontWeight = if (on) FontWeight.SemiBold else FontWeight.Medium,
                    color = if (on) Color(0xFF16181C) else Color.White.copy(alpha = 0.75f),
                )
                if (on && busy) Breathing()
            }
        }
    }
}

/** The switch's quiet mark while the other version gets ready: a small dot that breathes. */
@Composable
private fun Breathing() {
    val reduce = reduceMotion()
    val a = if (reduce) remember { mutableStateOf(0.7f) }.value else androidx.compose.animation.core.rememberInfiniteTransition(label = "getting ready").animateFloat(
        0.35f, 1f,
        androidx.compose.animation.core.infiniteRepeatable(tween(900), androidx.compose.animation.core.RepeatMode.Reverse),
        label = "breath",
    ).value
    Box(Modifier.size(6.dp).graphicsLayer { alpha = a }.clip(CircleShape).background(MaterialTheme.colorScheme.primary))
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
        if (playbackState.value.showsVideo()) VideoStage(song, edge = true, coverUnder = false)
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
    if (fyi.nnx.needle.BuildConfig.DEBUG) NeedleApp.instance.scope.launch {
        repeat(4) {
            kotlinx.coroutines.delay(700)
            val p = core.playback()
            fyi.nnx.needle.video.PictureEngine.note("play videos: ${videos.size} from $start; now ${p.current?.id} video=${p.current?.isVideo} playing=${p.playing} loading=${p.loading} error=${p.error}")
        }
    }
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
