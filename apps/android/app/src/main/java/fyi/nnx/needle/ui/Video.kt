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
import kotlinx.coroutines.launch
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.ui.semantics.stateDescription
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
import androidx.compose.material.icons.rounded.PlayArrow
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
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.draw.drawBehind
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
    /** P6: the whole video in the immersive room (a tap), else filled; while the app runs only. */
    val wholeVideo = mutableStateOf(false)
    /** The still shows: from a press into the video until its first live frame (part 17; A3). */
    val stillOn = mutableStateOf(false)

    private val prefs get() = NeedleApp.instance.getSharedPreferences("player", android.content.Context.MODE_PRIVATE)

    /** Settings › Appearance › Player › Video glow (P4): on at the start, kept on the phone. */
    // On at the start (the owner, 2026-11-25); a listener who turned it off keeps that.
    val glow = MutableStateFlow(runCatching { prefs.getBoolean("video_glow", true) }.getOrDefault(true))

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
 * How the video's picture stands (PORT-1123 A2, P6): a `Card` (rounded, the cover card's soft
 * shadow, centred in its room), `Edge` (the whole width, from the top, with a short soft melt at
 * its foot), `Fill` (P6 and P7: a phone upright with Immersive cover on: the picture covers the whole
 * player, from the top of the screen to its foot, its sides cut, under dark fades for the parts; a
 * tap shows the whole video in the immersive cover's room, a second fills again), or `Full` (full screen: as large as the screen lets it, on black).
 */
enum class StageShape { Card, Edge, Fill, Full }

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

/** The immersive cover's own melt: solid down to half its room, then going out (Immersive.kt). */
const val CoverMelt = 0.5f

/**
 * Where the picture's content stands in its view, as shares of the view: its size (`sx`, `sy`)
 * and its top left corner (`tx`, `ty`); and where its melt goes (`from`, `to`, shares of the
 * view's height), for `whole` 0 (filled, cut at its sides) to 1 (the whole video): one surface,
 * only its transform changes (P6, P7).
 */
private class Placing(val sx: Float, val sy: Float, val tx: Float, val ty: Float, val from: Float, val to: Float)

private fun placing(shape: StageShape, viewAspect: Float, aspect: Float, whole: Float): Placing {
    if (shape != StageShape.Fill) return Placing(1f, 1f, 0f, 0f, 1f - VideoMelt, 1f)
    // P7, filled: the picture covers the whole view (the whole player), centred, cut where it
    // does not fit; no melt (the dark fades let the parts read).
    val fillX: Float
    val fillY: Float
    if (aspect > viewAspect) { fillX = aspect / viewAspect; fillY = 1f } else { fillX = 1f; fillY = viewAspect / aspect }
    val fillTx = (1f - fillX) / 2f
    val fillTy = (1f - fillY) / 2f
    // Whole: the whole video in the immersive cover's room (as wide as the player, as tall as
    // wide, at its top), centred there, with a short melt at its foot (P6's whole state).
    val fitX: Float
    val fitY: Float
    if (aspect >= 1f) { fitX = 1f; fitY = viewAspect / aspect } else { fitX = aspect; fitY = viewAspect }
    val fitTx = (1f - fitX) / 2f
    val fitTy = (viewAspect - fitY) / 2f
    val foot = fitTy + fitY
    fun mix(a: Float, b: Float) = a + (b - a) * whole
    return Placing(
        sx = mix(fillX, fitX), sy = mix(fillY, fitY), tx = mix(fillTx, fitTx), ty = mix(fillTy, fitTy),
        from = mix(1f, foot - VideoMelt * fitY), to = mix(1f, foot),
    )
}

/**
 * The video's picture (DESIGN parts 12 and 17; PORT-1123 A2 to A4, P6). The whole frame shows, in
 * its own shape, as large as the room lets it be, except in `Fill` (P6), which fills the immersive
 * cover's room until a tap shows the whole video there (and a second tap fills again; it holds while
 * the app runs). The Video look never draws the song's cover behind, under or beside it: before the
 * first live frame, after a press, the video's still (part 17), else the last frame kept, else the
 * dark backdrop. A paused video keeps its exact frame: the frame kept at the pause stands over the
 * new engine's until it plays again (A3). When the picture cannot show: its line under it, and the
 * sound plays on.
 */
@Composable
fun VideoStage(shape: StageShape, modifier: Modifier = Modifier, align: Alignment = Alignment.Center, active: Boolean = true) {
    val shown by VideoShow.shown.collectAsState()
    val playbackState = NeedleApp.instance.playback.collectAsState()
    val isVideo by remember { derivedStateOf { playbackState.value?.current?.isVideo == true } }
    val paused by remember { derivedStateOf { playbackState.value?.playing != true } }
    val reduce = reduceMotion()
    // Shown only at the core's place: never the first frame of an old place (DESIGN part 12).
    val frame = isVideo && shown.frame && shown.placed && shown.drawn
    LaunchedEffect(frame) {
        if (frame) VideoUi.stillOn.value = false
        fyi.nnx.needle.video.PictureEngine.note("stage $shape: frame ${if (frame) "shows" else "not shown"}")
    }
    val t by animateFloatAsState(if (frame) 1f else 0f, tween(VideoUi.fadeMs(reduce)), label = "picture")
    // P6: filled or whole, in 250 ms ease-out by scale only; with Reduce motion at once, with a
    // short fade.
    val wholeOn = shape == StageShape.Fill && VideoUi.wholeVideo.value
    val whole by animateFloatAsState(
        if (wholeOn) 1f else 0f,
        if (reduce) androidx.compose.animation.core.snap() else tween(250, easing = androidx.compose.animation.core.LinearOutSlowInEasing),
        label = "whole video",
    )
    val fade = remember { androidx.compose.animation.core.Animatable(1f) }
    LaunchedEffect(wholeOn) { if (reduce && shape == StageShape.Fill) { fade.snapTo(0.4f); fade.animateTo(1f, tween(150)) } }
    // The last frame kept (the player closed, the engine rested or went, the background), of
    // this picture only.
    // The same video with another link (a quality change, part 19; a fresh link) keeps it too.
    val itemNow = playbackState.value?.current?.id
    val kept = VideoShow.kept?.takeIf { (shown.url == null || it.url == shown.url || (it.item != null && it.item == itemNow)) && shown.failure == null && isVideo }
    // Paused where it was kept: that exact frame, over whatever the engine draws (A3).
    val keptHere = kept?.takeIf { paused && kotlin.math.abs(it.at - VideoClock.heard()) < 0.06 }
    val live = shown.url != null
    // From the press until the first live frame: the video's still (part 17).
    val still = VideoUi.videoStill.value?.takeIf { VideoUi.stillOn.value && !frame }
    val waiting = (isVideo || VideoUi.pressedToVideo.value == true) && !frame
    BoxWithConstraints(modifier.fillMaxSize(), contentAlignment = align) {
        val aspect = (shown.width.toFloat() / shown.height.coerceAtLeast(1)).takeIf { it > 0f } ?: (16f / 9f)
        val roomH = if (shown.failure != null && shape != StageShape.Full && shape != StageShape.Fill) (maxHeight - 40.dp).coerceAtLeast(0.dp) else maxHeight
        val w: Dp
        val h: Dp
        if (shape == StageShape.Fill) { w = maxWidth; h = maxHeight }
        else if (maxWidth / roomH.coerceAtLeast(1.dp) > aspect) { h = roomH; w = roomH * aspect } else { w = maxWidth; h = maxWidth / aspect }
        val corner = if (shape == StageShape.Card) RoundedCornerShape(12.dp) else RectangleShape
        val place = placing(shape, w / h.coerceAtLeast(1.dp), aspect, whole)
        // The drawn picture's shorter side in pixels, for the core's Auto quality (part 19).
        val density = androidx.compose.ui.platform.LocalDensity.current
        val lines = with(density) { minOf(w.toPx() * place.sx, h.toPx() * place.sy) }.toInt()
        LaunchedEffect(lines, shape) { VideoShow.pictureView(lines, shape == StageShape.Full) }
        // The melt, on the pictures Compose draws (the texture has its own), and their scale.
        val melts = shape == StageShape.Edge || shape == StageShape.Fill
        val pictures = Modifier
            .fillMaxSize()
            .then(if (melts) Modifier.footMelt(place.from, place.to) else Modifier)
            .graphicsLayer {
                transformOrigin = androidx.compose.ui.graphics.TransformOrigin(0f, 0f)
                scaleX = place.sx; scaleY = place.sy
                translationX = place.tx * size.width; translationY = place.ty * size.height
            }
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Box(
                Modifier
                    .size(w, h)
                    // The cover card's soft shadow (a card only; an even shadow, never a box).
                    .then(if (shape == StageShape.Card) Modifier.shadow(22.dp, corner, ambientColor = Color.Black.copy(alpha = 0.45f), spotColor = Color.Black.copy(alpha = 0.45f)) else Modifier)
                    .clip(corner)
                    .graphicsLayer { alpha = fade.value }
                    // P6: a tap shows the whole video, a second fills again.
                    .then(
                        if (shape == StageShape.Fill && active) Modifier.clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            onClickLabel = if (wholeOn) "Fill the room" else "Show the whole video",
                        ) { VideoUi.wholeVideo.value = !VideoUi.wholeVideo.value } else Modifier,
                    )
                    .semantics { contentDescription = "The video's picture" },
            ) {
                // The frame is not here yet (a press, back from the background, a slow link):
                // the still, else the last frame kept, in the picture's place.
                if (waiting && keptHere == null) {
                    when {
                        still != null -> coil3.compose.AsyncImage(model = coverRequest(fileUri(still)), contentDescription = null, contentScale = ContentScale.FillBounds, modifier = pictures)
                        kept != null -> Image(kept.bitmap.asImageBitmap(), null, pictures, contentScale = ContentScale.FillBounds)
                    }
                }
                AndroidView(
                    factory = { context ->
                        val texture = TextureView(context).also { VideoShow.attach(it) }
                        // The picture's transform again at each size of the view: a new view
                        // (back from the lyrics, another look, the phone turned) has no size at
                        // its first update, and set then it stayed none: the picture was
                        // stretched to the whole player, or moved (the testers, P7).
                        texture.addOnLayoutChangeListener { v, _, _, _, _, _, _, _, _ -> (v.tag as? (TextureView) -> Unit)?.invoke(v as TextureView) }
                        android.widget.FrameLayout(context).apply {
                            addView(texture)
                            // The melt, in the view's own layer (a texture ignores Compose's
                            // mask): shown only for an edge-to-edge or filled frame (see update).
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
                        // The picture's scale in its view (P6: fill or whole; else as it comes).
                        val placeNow = place
                        val shapeNow = shape
                        val apply: (TextureView) -> Unit = { view ->
                            val vw = view.width.toFloat()
                            val vh = view.height.toFloat()
                            if (vw > 0f && vh > 0f) {
                                view.setTransform(android.graphics.Matrix().apply { setScale(placeNow.sx, placeNow.sy); postTranslate(placeNow.tx * vw, placeNow.ty * vh) })
                                // Test builds: each placement, for the owner's phone (Video facts).
                                if (fyi.nnx.needle.BuildConfig.TEST_LOG) {
                                    val at = IntArray(2).also { view.getLocationOnScreen(it) }
                                    fyi.nnx.needle.video.PictureEngine.Facts.event(
                                        "place $shapeNow: view ${at[0]},${at[1]} ${vw.toInt()}x${vh.toInt()} alpha ${"%.2f".format(view.alpha)} ${if (view.visibility == android.view.View.VISIBLE) "visible" else "hidden"} " +
                                            "on screen ${if (view.isShown) "yes" else "no"}, scale ${"%.2f".format(placeNow.sx)}x${"%.2f".format(placeNow.sy)} shift ${(placeNow.tx * vw).toInt()},${(placeNow.ty * vh).toInt()}, " +
                                            "video ${shown.width}x${shown.height}, ${if (shape == StageShape.Fill && VideoUi.wholeVideo.value) "normal" else if (shape == StageShape.Fill) "filled" else shape.name.lowercase()}",
                                    )
                                }
                            }
                        }
                        texture.tag = apply
                        apply(texture)
                        val layer = if (melts) android.view.View.LAYER_TYPE_HARDWARE else android.view.View.LAYER_TYPE_NONE
                        if (holder.layerType != layer) holder.setLayerType(layer, null)
                        (holder.getChildAt(1) as FootMask).apply {
                            visibility = if (melts) android.view.View.VISIBLE else android.view.View.GONE
                            set(place.from, place.to)
                        }
                    },
                    modifier = Modifier.fillMaxSize(),
                )
                keptHere?.let { Image(it.bitmap.asImageBitmap(), null, pictures, contentScale = ContentScale.FillBounds) }
                if (fyi.nnx.needle.BuildConfig.TEST_LOG) LaunchedEffect(keptHere != null) {
                    fyi.nnx.needle.video.PictureEngine.Facts.event(if (keptHere != null) "kept frame over the picture (${keptHere.bitmap.width}x${keptHere.bitmap.height})" else "no kept frame over the picture")
                }
                // P7: the parts read over the picture: a dark fade at the foot (strong there, gone
                // at about the middle) and a light one at the top, under the top row. None over
                // the middle. They go with the whole video, in the same time.
                if (shape == StageShape.Fill && whole < 1f) Box(
                    Modifier
                        .fillMaxSize()
                        .graphicsLayer { alpha = 1f - whole }
                        .drawBehind {
                            drawRect(Brush.verticalGradient(0f to Color.Black.copy(alpha = 0.42f), 0.16f to Color.Transparent))
                            // From Song | Video down (about 56 % of a phone) the fade is already
                            // strong: on a white or pink video the name and the times must read.
                            drawRect(Brush.verticalGradient(0.4f to Color.Transparent, 0.54f to Color.Black.copy(alpha = 0.42f), 0.68f to Color.Black.copy(alpha = 0.62f), 1f to Color.Black.copy(alpha = 0.86f)))
                        },
                )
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

/**
 * A frame's foot melts into what is under it (Compose drawing, in its own layer): solid down to
 * `from`, gone at `to` (shares of the height), nothing below it.
 */
private fun Modifier.footMelt(from: Float = 1f - VideoMelt, to: Float = 1f): Modifier = this
    .graphicsLayer { compositingStrategy = androidx.compose.ui.graphics.CompositingStrategy.Offscreen }
    .drawWithContent {
        drawContent()
        val stops = meltStops().map { (at, a) -> (from + (to - from) * at).coerceIn(0f, 1f) to Color.Black.copy(alpha = a) } +
            (1f to Color.Transparent)
        drawRect(Brush.verticalGradient(*stops.toTypedArray()), blendMode = androidx.compose.ui.graphics.BlendMode.DstIn)
    }

/** The melt's stops (place in the melt, 0 to 1; how much shows): a smooth step, with no line where it begins. */
private fun meltStops(): List<Pair<Float, Float>> = listOf(0f, 0.25f, 0.5f, 0.75f, 1f).map { s -> s to (1f - s * s * (3f - 2f * s)) }

/** The same melt over the video's texture, in its view's own hardware layer (DST_IN). */
private class FootMask(context: android.content.Context) : android.view.View(context) {
    private val paint = android.graphics.Paint().apply { xfermode = android.graphics.PorterDuffXfermode(android.graphics.PorterDuff.Mode.DST_IN) }
    private val clear = android.graphics.Paint().apply { xfermode = android.graphics.PorterDuffXfermode(android.graphics.PorterDuff.Mode.CLEAR) }
    private var from = 1f - VideoMelt
    private var to = 1f

    fun set(from: Float, to: Float) {
        if (from == this.from && to == this.to) return
        this.from = from
        this.to = to
        invalidate()
    }

    override fun onDraw(canvas: android.graphics.Canvas) {
        val h = height.toFloat()
        val top = h * from
        val bottom = (h * to).coerceAtLeast(top + 1f)
        val stops = meltStops()
        val alphas = stops.map { (_, a) -> (a * 255).toInt().coerceIn(0, 255) shl 24 }.toIntArray()
        paint.shader = android.graphics.LinearGradient(0f, top, 0f, bottom, alphas, stops.map { it.first }.toFloatArray(), android.graphics.Shader.TileMode.CLAMP)
        canvas.drawRect(0f, top, width.toFloat(), bottom, paint)
        if (bottom < h) canvas.drawRect(0f, bottom, width.toFloat(), h, clear)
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
fun VersionSwitch(cover: Color, modifier: Modifier = Modifier, comesLate: Boolean = false) {
    val playbackState = NeedleApp.instance.playback.collectAsState()
    val other by remember { derivedStateOf { playbackState.value?.otherVersion } }
    val state by remember { derivedStateOf { playbackState.value?.switchState ?: "none" } }
    val isVideo by remember { derivedStateOf { playbackState.value?.current?.isVideo == true } }
    // Read from each state, never kept: the core keeps the pair for good under both ids (its fix
    // for "no way back from Video"); a chip with no other version would do nothing.
    val hidden = !VideoClock.offered() || (other == null && state == "none")
    // A chip that goes while its press waits leaves the press behind it: the picture's room
    // followed the press for good (the Look row's Cover lit while the picture showed, and a
    // press on a look did nothing). Gone, it lets the press go.
    DisposableEffect(Unit) { onDispose { if (VideoUi.pressedToVideo.value != null) { VideoUi.pressedToVideo.value = null; VideoUi.stillOn.value = false } } }
    LaunchedEffect(hidden) { if (hidden && VideoUi.pressedToVideo.value != null) { VideoUi.pressedToVideo.value = null; VideoUi.stillOn.value = false } }
    if (hidden) return
    // Test builds: when the switch first shows for the playing item (the time from the core's
    // other_version to the screen).
    val itemId = playbackState.value?.current?.id
    LaunchedEffect(itemId) { fyi.nnx.needle.video.PictureEngine.note("switch shown for $itemId at ${android.os.SystemClock.elapsedRealtime()}") }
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
    // A press the core refused (DESIGN part 21: the other version has no such place at its end):
    // the playing version goes on, so the chip and the picture's room go back at once (the core's
    // sentence shows over the seek bar), not after the 2 s wait.
    val refused by remember { derivedStateOf { playbackState.value?.let { it.errorKind == "source" && it.error?.contains("ends before this place") == true } == true } }
    LaunchedEffect(refused) { if (refused && pressed != null) { pressed = null; seen = false } }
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
        // To the video: its picture is the look again (the Look row's Video), not a look chosen
        // over it before.
        if (toVideo) VideoUi.optedOut.value = null
        if (toVideo) fyi.nnx.needle.video.PictureEngine.Facts.switchPressed()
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
    // P8: one small "Video" chip (the owner chose way 1): Needle's small glass capsule while the
    // song plays, filled with the lit colour of the old switch while the video shows. One press
    // changes between the two (the same call and rules as before). 28 dp drawn, 48 dp to press.
    val reduce = reduceMotion()
    val ease = androidx.compose.animation.core.LinearOutSlowInEasing
    val accent = MaterialTheme.colorScheme.primary
    val onAccent = MaterialTheme.colorScheme.onPrimary
    val fill by androidx.compose.animation.animateColorAsState(if (lit) accent else accent.copy(alpha = 0f), tween(150, easing = ease), label = "chip fill")
    val ink by androidx.compose.animation.animateColorAsState(if (lit) onAccent else Color.White.copy(alpha = 0.85f), tween(150, easing = ease), label = "chip ink")
    val interaction = remember { MutableInteractionSource() }
    val down by interaction.collectIsPressedAsState()
    val pressScale by animateFloatAsState(if (down && !reduce) 0.97f else 1f, tween(100, easing = ease), label = "chip press")
    // The pair known later than the item: the chip comes in (150 ms, fade and scale from 0.95).
    val come = remember { androidx.compose.animation.core.Animatable(if (comesLate) 0f else 1f) }
    LaunchedEffect(Unit) { if (come.value < 1f) come.animateTo(1f, tween(if (reduce) 120 else 150, easing = ease)) }
    Box(
        modifier
            .heightIn(min = 48.dp)
            .combinedClickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Switch,
                // Test builds: a long press copies the video's facts (P5b).
                onLongClick = if (fyi.nnx.needle.BuildConfig.TEST_LOG) ({ copyVideoFacts(context) }) else null,
            ) { press(!lit) }
            .semantics {
                contentDescription = "Video"
                stateDescription = if (lit) "On" else "Off"
            },
        contentAlignment = Alignment.CenterStart,
    ) {
        Row(
            Modifier
                .graphicsLayer {
                    val s = (if (reduce) 1f else 0.95f + 0.05f * come.value) * pressScale
                    scaleX = s; scaleY = s
                    alpha = come.value
                    transformOrigin = androidx.compose.ui.graphics.TransformOrigin(0f, 0.5f)
                }
                .height(28.dp)
                .glass(CircleShape, cover = cover, shadow = 8.dp, solid = Color.White.copy(alpha = 0.13f), fill = Color.White.copy(alpha = 0.09f))
                .background(fill, CircleShape)
                .padding(start = 10.dp, end = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Icon(Icons.Outlined.SmartDisplay, contentDescription = null, tint = ink, modifier = Modifier.size(16.dp))
            Text("Video", style = MaterialTheme.typography.labelLarge, fontWeight = FontWeight.SemiBold, color = ink, maxLines = 1)
            // The other version gets ready: the old switch's quiet mark, at the chip's size.
            if (busy) Breathing(ink)
        }
    }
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
        // Clipped to the player (the fold held as a book: the zoomed glow ran over the hinge and
        // the library beside it).
        if (shown != null) Box(Modifier.fillMaxSize().clipToBounds()) {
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
    // The last item stays while the playback has none for a moment (a switch): else the full
    // screen left for a tick, the system bars came back and hid again.
    var last by remember { mutableStateOf<fyi.nnx.needle.core.Song?>(null) }
    val song = current ?: last ?: return
    androidx.compose.runtime.SideEffect { if (current != null) last = current }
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
    var menu by remember { mutableStateOf(false) }
    // A press plays it; a long press: Add to a playlist (the core keeps the video for playlists).
    Column(
        modifier.pressScale(interaction).combinedClickable(
            interactionSource = interaction, indication = null, role = Role.Button,
            onLongClick = { menu = true },
        ) { playSourceVideos(videos, i) },
    ) {
        GlassMenu(menu, { menu = false }) {
            androidx.compose.material3.DropdownMenuItem(
                text = { Text("Add to a playlist") },
                leadingIcon = { androidx.compose.material3.Icon(androidx.compose.material.icons.Icons.AutoMirrored.Rounded.PlaylistAdd, contentDescription = null) },
                onClick = {
                    menu = false
                    fyi.nnx.needle.NeedleApp.instance.scope.launch {
                        offMain { core.catalogueKeepVideos(listOf(video)) }
                            .onSuccess { ids -> if (ids.isNotEmpty()) Ui.sheet.value = Sheet.AddToPlaylist(ids) }
                            .onFailure { showMessage(it.message ?: "Could not add it") }
                    }
                },
            )
        }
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

// ---------- A source's music video as a row of a list (a playlist's own order)

/** The video rows shown, by the row's id: a tap plays them as videos, their menu adds them to a playlist. */
object SourceVideoRows {
    private val byRow = java.util.concurrent.ConcurrentHashMap<String, CatalogueVideo>()
    const val PREFIX = SourceRowPrefix + "video:"

    fun keep(row: String, video: CatalogueVideo) {
        byRow[row] = video
    }

    fun of(row: String): CatalogueVideo? = byRow[row]
}

/** A source's music video as a row like a song's: its picture, title, artist and length; the row shows the small video mark. */
fun CatalogueVideo.asRow(): Song {
    val row = SourceVideoRows.PREFIX + key
    SourceVideoRows.keep(row, this)
    return Song(
        id = row,
        title = title,
        artist = artist,
        album = "",
        duration = duration,
        trackNumber = 0,
        format = "",
        artwork = cover.ifEmpty { null },
        rating = 0,
        source = source,
        isVideo = true,
        webUrl = webUrl,
        sourceItemId = id,
        sourceArtistId = artistId,
    )
}

/** A video row's menu: play it, or add it to a playlist (the core keeps the video for playlists). */
@Composable
fun androidx.compose.foundation.layout.ColumnScope.SourceVideoMenuRows(video: CatalogueVideo, onAct: (Boolean, () -> Unit) -> Unit) {
    MenuGroup {
        MenuRow(androidx.compose.material.icons.Icons.Rounded.PlayArrow, "Play") { onAct(false) { playSourceVideos(listOf(video), 0) } }
        MenuRow(androidx.compose.material.icons.Icons.AutoMirrored.Rounded.PlaylistAdd, "Add to a playlist") {
            onAct(true) {
                fyi.nnx.needle.NeedleApp.instance.scope.launch {
                    offMain { core.catalogueKeepVideos(listOf(video)) }
                        .onSuccess { ids -> if (ids.isNotEmpty()) Ui.sheet.value = Sheet.AddToPlaylist(ids) }
                        .onFailure { showMessage(it.message ?: "Could not add it") }
                }
            }
        }
    }
}
