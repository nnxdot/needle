package fyi.nnx.needle.ui

import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.Easing
import androidx.compose.animation.core.EaseInOut
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.ImageShader
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.ShaderBrush
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.TileMode
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInParent
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.core.content.res.ResourcesCompat
import fyi.nnx.needle.R
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.util.Locale
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.floor
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.math.sqrt

// ---------- timing

/** 0..1 between `delay` and `delay + dur`, eased. */
private fun step(t: Float, delay: Float, dur: Float, easing: Easing = StoryOut): Float =
    easing.transform(((t - delay) / dur).coerceIn(0f, 1f))

/** The drawing's spread of delays: early items further apart, later ones closer. */
private fun spread(i: Int, n: Int, span: Float): Float = (span * (1 - (1 - i.toFloat() / max(1, n - 1)).pow(2))).roundToInt().toFloat()

private val Spring13 = CubicBezierEasing(.34f, 1.3f, .64f, 1f)
private val Spring135 = CubicBezierEasing(.34f, 1.35f, .64f, 1f)
private val Fly = CubicBezierEasing(.16f, 1.2f, .3f, 1f)
private val Odometer = CubicBezierEasing(.16f, 1f, .3f, 1f)
private val Drop = CubicBezierEasing(.2f, 1.5f, .3f, 1f)

/** Fades in and rises 18 (0.6 s); with Reduce motion it only fades (0.2 s). */
private fun Modifier.rise(s: StoryScene, delay: Float, dist: Float = 18f): Modifier = graphicsLayer {
    val t = s.time()
    if (s.reduce) {
        alpha = (t / 200f).coerceIn(0f, 1f)
    } else {
        val p = step(t, delay, 600f)
        alpha = p
        translationY = (1 - p) * dist * s.unit * density
    }
}

/** Rises out of a mask (0.8 s): the year, the caption, the name. With Reduce motion it fades. */
@Composable
private fun Masked(text: String, s: StoryScene, delay: Float, style: TextStyle, modifier: Modifier = Modifier) {
    val density = LocalDensity.current
    val pad = with(density) { (style.fontSize.toDp() * .12f).roundToPx() }
    Box(
        modifier
            .layout { m, c ->
                val p = m.measure(c)
                layout(p.width, p.height - 2 * pad) { p.place(0, -pad) }
            }
            .clipToBounds(),
    ) {
        Text(
            text,
            style = style,
            softWrap = false,
            modifier = Modifier
                .padding(vertical = with(density) { pad.toDp() })
                .graphicsLayer {
                    val t = s.time()
                    if (s.reduce) alpha = (t / 200f).coerceIn(0f, 1f)
                    else translationY = (1 - step(t, delay, 800f)) * size.height * 1.1f
                },
        )
    }
}

/** Words that rise one after another out of their masks, wrapping like a sentence. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun MaskedWords(text: String, s: StoryScene, delay: Float, span: Float, style: TextStyle, maxLines: Int = Int.MAX_VALUE, modifier: Modifier = Modifier) {
    val words = text.split(' ').filter { it.isNotEmpty() }
    val space = with(LocalDensity.current) { (style.fontSize.toDp() * .26f) }
    FlowRow(
        modifier.semantics(mergeDescendants = true) { contentDescription = text },
        horizontalArrangement = Arrangement.spacedBy(space, Alignment.CenterHorizontally),
        maxLines = maxLines,
    ) {
        words.forEachIndexed { i, w -> Masked(w, s, delay + spread(i, words.size, span), style) }
    }
}

@Composable
private fun display(size: Float, weight: FontWeight = FontWeight.ExtraBold, spacing: Float = -.02f, height: Float = 1.04f, color: Color = StoryPaper) = TextStyle(
    fontFamily = StoryDisplay,
    fontWeight = weight,
    fontSize = ssp(size),
    letterSpacing = spacing.em,
    lineHeight = height.em,
    lineHeightStyle = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.None),
    color = color,
)

@Composable
private fun body(size: Float, weight: FontWeight = FontWeight.Medium, alpha: Float = 1f) = TextStyle(
    fontFamily = StoryText,
    fontWeight = weight,
    fontSize = ssp(size),
    lineHeight = 1.4.em,
    color = StoryPaper.copy(alpha = alpha),
)

/** A page's padding, as the drawing's `.in`. */
@Composable
private fun Modifier.inner() = padding(start = sdp(22f), end = sdp(22f), top = sdp(74f), bottom = sdp(24f))

// ---------- the story's ground: aurora, grain, vignette

private val NoiseTile: ImageBitmap by lazy {
    val n = 128
    val random = java.util.Random(11)
    val pixels = IntArray(n * n) {
        val v = random.nextInt(256)
        (0xFF shl 24) or (v shl 16) or (v shl 8) or v
    }
    android.graphics.Bitmap.createBitmap(pixels, n, n, android.graphics.Bitmap.Config.ARGB_8888).asImageBitmap()
}

/** Where a blob of the aurora is at `t` seconds: the drawing's `drift`, alternate, ease-in-out. */
private fun drift(t: Float, duration: Float, delay: Float): Triple<Float, Float, Float> {
    val phase = (t - delay) / duration
    val cycle = floor(phase)
    var f = phase - cycle
    if (cycle.toInt() % 2 != 0) f = 1 - f
    val k = listOf(Triple(0f, 0f, 1f), Triple(.10f, -.07f, 1.12f), Triple(-.09f, .09f, .94f))
    val (a, b, e) = if (f < .5f) Triple(k[0], k[1], EaseInOut.transform(f / .5f)) else Triple(k[1], k[2], EaseInOut.transform((f - .5f) / .5f))
    return Triple(a.first + (b.first - a.first) * e, a.second + (b.second - a.second) * e, a.third + (b.third - a.third) * e)
}

/** The aurora: three soft blobs in the page's colours, drifting (40 to 52 s loops), still with Reduce motion. */
internal fun DrawScope.aurora(c1: Color, c2: Color, c3: Color, seconds: Float, alpha: Float) {
    val cw = size.width * 1.8f
    val ch = size.height * 1.8f
    val ox = -size.width * .4f
    val oy = -size.height * .4f
    fun blob(c: Color, w: Float, h: Float, left: Float, top: Float, duration: Float, delay: Float) {
        val (tx, ty, s) = drift(seconds, duration, delay)
        val bw = cw * w * s
        val bh = ch * h * s
        val center = Offset(ox + cw * left + cw * w / 2 + tx * cw * w, oy + ch * top + ch * h / 2 + ty * ch * h)
        withTransform({ scale(1f, bh / bw, center) }) {
            drawCircle(Brush.radialGradient(listOf(c.copy(alpha = .9f * alpha), c.copy(alpha = 0f)), center, bw / 2), bw / 2, center)
        }
    }
    blob(c1, .7f, .7f, 0f, .05f, 40f, 0f)
    blob(c2, .65f, .65f, .4f, .35f, 52f, -14f)
    blob(c3, .55f, .55f, .25f, -.1f, 46f, -25f)
}

internal fun DrawScope.grain() {
    drawRect(ShaderBrush(ImageShader(NoiseTile, TileMode.Repeated, TileMode.Repeated)), alpha = .06f)
}

@Composable
internal fun StoryBackdrop(colors: () -> Triple<Color, Color, Color>, clock: StoryClock, reduce: Boolean, modifier: Modifier) {
    Canvas(modifier) {
        drawRect(StoryInk)
        val (a, b, c) = colors()
        aurora(a, b, c, if (reduce) 0f else clock.all / 1000f, .7f)
        grain()
        // The vignette: darker at the foot and a little at the top, so white words read.
        val foot = Offset(size.width / 2, size.height * 1.15f)
        val rx = size.width * 1.3f
        withTransform({ scale(1f, size.height * .7f / rx, foot) }) {
            drawCircle(Brush.radialGradient(0f to Color(0xE60A0807), .6f to Color.Transparent, center = foot, radius = rx), rx, foot)
        }
        val head = Offset(size.width / 2, -size.height * .05f)
        val hx = size.width
        withTransform({ scale(1f, size.height * .5f / hx, head) }) {
            drawCircle(Brush.radialGradient(0f to Color(0x990A0807), .7f to Color.Transparent, center = head, radius = hx), hx, head)
        }
    }
}

// ---------- covers

/** A cover of the year, or a made-up one from its seed (demo data has no files). */
@Composable
private fun StoryCover(path: String?, seed: String, modifier: Modifier, shape: androidx.compose.ui.graphics.Shape) {
    Cover(path, modifier, shape, seed = seed)
}

private val DemoSeeds = listOf("harbor", "crossing", "quarry", "bloom", "glass")

/** The year's covers, or five made-up ones, as (path, seed). */
private fun covers(story: StoryData): List<Pair<String?, String>> =
    if (story.covers.isNotEmpty()) story.covers.mapIndexed { i, p -> p to "cover-$i" } else DemoSeeds.map { null to it }

// ---------- page 1: the year over the covers

@Composable
internal fun IntroPage(s: StoryScene) {
    val u = s.unit
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val density = LocalDensity.current
        val yearTop = maxHeight * .37f - sdp(50f)
        val all = covers(s.story)
        // Three rows of covers drifting at 30 px/s, turned -8 deg, faded at the sides.
        Box(
            Modifier
                .offset(x = -sdp(60f), y = yearTop - sdp(56f))
                .requiredWidth(maxWidth + sdp(120f))
                .graphicsLayer {
                    rotationZ = -8f
                    alpha = .35f
                    compositingStrategy = CompositingStrategy.Offscreen
                }
                .drawWithContent {
                    drawContent()
                    drawRect(
                        Brush.horizontalGradient(0f to Color.Transparent, .2f to Color.Black, .8f to Color.Black, 1f to Color.Transparent),
                        blendMode = BlendMode.DstIn,
                    )
                }
                .clearAndSetSemantics { },
        ) {
            Column(verticalArrangement = Arrangement.spacedBy(sdp(8f))) {
                listOf(0, 2, 4).forEachIndexed { row, k ->
                    val half = with(density) { (10 * (54f + 8f) * u).dp.toPx() }
                    Row(
                        Modifier
                            .wrapContentWidth(Alignment.Start, unbounded = true)
                            .graphicsLayer {
                                val moved = if (s.reduce) 0f else (s.loop() / 1000f * 30f * u * density.density) % half
                                translationX = if (row == 1) -half + moved else -moved
                            },
                        horizontalArrangement = Arrangement.spacedBy(sdp(8f)),
                    ) {
                        repeat(20) { i ->
                            val (path, seed) = all[(i + k) % all.size]
                            StoryCover(path, seed, Modifier.size(sdp(54f)), RoundedCornerShape(sdp(9f)))
                        }
                    }
                }
            }
        }
        val year = s.story.year.toString()
        Row(
            Modifier.fillMaxWidth().offset(y = yearTop).semantics(mergeDescendants = true) { contentDescription = year },
            horizontalArrangement = Arrangement.Center,
        ) {
            val delays = listOf(80f, 160f, 220f, 260f)
            year.forEachIndexed { i, c -> Masked(c.toString(), s, delays.getOrElse(i) { 260f }, display(100f, spacing = -.06f, height = 1f)) }
        }
        MaskedWords("Your year in music", s, 520f, 270f, display(21f, FontWeight.Bold), modifier = Modifier.fillMaxWidth().offset(y = yearTop + sdp(120f)))
    }
}

// ---------- page 2: the hours, the days

@Composable
internal fun HoursPage(s: StoryScene) {
    val story = s.story
    val hours = story.hours
    Column(Modifier.fillMaxSize().inner()) {
        Text("You listened for", style = display(30f), modifier = Modifier.rise(s, 0f))
        Odometer(number(hours.toLong()), s, Modifier.padding(top = sdp(22f)))
        Text(if (hours == 1) "hour of music" else "hours of music", style = display(22f, FontWeight.Bold, height = 1f), modifier = Modifier.padding(top = sdp(10f)).rise(s, 500f))
        val days = hours / 24
        Text(
            when {
                days < 1 -> "Less than one day of music."
                days == 1 -> "That is 1 day of music."
                else -> "That is ${number(days.toLong())} days of music."
            },
            style = body(14f, alpha = .78f),
            modifier = Modifier.padding(top = sdp(12f)).rise(s, 640f),
        )
        Row(Modifier.padding(top = sdp(18f)), horizontalArrangement = Arrangement.spacedBy(sdp(8f))) {
            Chip(count(story.plays, "play"), Modifier.rise(s, 680f))
            if (story.newSongs > 0) Chip(count(story.newSongs, "new song"), Modifier.rise(s, 700f))
        }
        DayGrid(s, Modifier.padding(top = sdp(22f)))
        // The story's own span (1 January to 30 November), not the whole year.
        Text("Music on ${number(story.daysWithMusic.toLong())} of ${number(story.days.size.toLong())} days", style = body(11f, alpha = .6f), modifier = Modifier.padding(top = sdp(6f)).rise(s, 700f))
    }
}

@Composable
private fun Chip(text: String, modifier: Modifier) {
    Text(
        text,
        style = body(12f, FontWeight.SemiBold),
        maxLines = 1,
        modifier = modifier
            .clip(RoundedCornerShape(50))
            .background(StoryPaper.copy(alpha = .13f))
            .drawBehind { drawRoundRect(StoryPaper.copy(alpha = .16f), cornerRadius = CornerRadius(size.height / 2), style = Stroke(1.dp.toPx())) }
            .padding(horizontal = sdp(12f), vertical = sdp(8f)),
    )
}

/** The hours roll like an odometer: each digit a column of numbers, the right one turning most. */
@Composable
private fun Odometer(text: String, s: StoryScene, modifier: Modifier) {
    BoxWithConstraints(modifier.fillMaxWidth()) {
        val size = min(120f, maxWidth.value / s.unit / (text.length * .62f))
        val style = display(size, spacing = -.05f, height = 1f).copy(
            fontFeatureSettings = "tnum",
            lineHeightStyle = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.Both),
        )
        val em = with(LocalDensity.current) { style.fontSize.toDp() }
        Row(Modifier.height(em).clipToBounds().semantics(mergeDescendants = true) { contentDescription = text }) {
            var digit = 0
            text.forEach { ch ->
                if (!ch.isDigit()) {
                    Text(ch.toString(), style = style, modifier = Modifier.height(em))
                    return@forEach
                }
                val i = digit++
                val target = ch.digitToInt() + 10 * i
                Column(
                    Modifier
                        .wrapContentHeightUnbounded()
                        .graphicsLayer {
                            val p = if (s.reduce) 1f else step(s.time(), i * 60f, 1800f, Odometer)
                            translationY = -target * em.toPx() * p
                        },
                ) {
                    repeat(10 * (i + 1)) { n -> Text((n % 10).toString(), style = style, modifier = Modifier.height(em)) }
                }
            }
        }
    }
}

private fun Modifier.wrapContentHeightUnbounded() = layout { m, c ->
    val p = m.measure(c.copy(maxHeight = Constraints.Infinity))
    layout(p.width, c.maxHeight.coerceAtMost(p.height)) { p.place(0, 0) }
}

/** Every day of the year, 53 weeks of 7, amber by how much music played, filling week by week. */
@Composable
private fun DayGrid(s: StoryScene, modifier: Modifier) {
    val days = s.story.days
    BoxWithConstraints(modifier.fillMaxWidth()) {
        val gap = 1f * s.unit
        val cell = ((maxWidth.value - 52 * gap) / 53).coerceAtMost(6f * s.unit)
        Canvas(Modifier.width(maxWidth).height((cell * 7 + gap * 6).dp).clearAndSetSemantics { }) {
            val c = cell.dp.toPx()
            val g = gap.dp.toPx()
            val r = CornerRadius(1.dp.toPx())
            val t = s.time()
            for (d in 0 until 53 * 7) {
                val col = d / 7
                val at = Offset(col * (c + g), (d % 7) * (c + g))
                drawRoundRect(StoryPaper.copy(alpha = .1f), at, Size(c, c), r)
                val v = days.getOrElse(d) { 0f }
                if (v <= 0f) continue
                val shown = if (s.reduce) 1f else step(t, 700f + col * 8f, 300f, androidx.compose.animation.core.Ease)
                if (shown > 0f) drawRoundRect(StoryAmber.copy(alpha = v.coerceIn(0f, 1f) * shown), at, Size(c, c), r)
            }
        }
    }
}

// ---------- page 3: the months

private val MonthNames = java.text.DateFormatSymbols(Locale.ENGLISH).months

@Composable
internal fun MonthsPage(s: StoryScene) {
    val story = s.story
    val top = story.topMonth.coerceIn(0, (story.months.size - 1).coerceAtLeast(0))
    val peak = story.months.maxOrNull()?.takeIf { it > 0 } ?: 1.0
    Box(Modifier.fillMaxSize()) {
        Text(
            buildAnnotatedString {
                append("You listened most\nin ")
                withStyle(SpanStyle(color = StoryAmber)) { append(MonthNames[top]) }
                append(".")
            },
            style = display(30f),
            modifier = Modifier.inner().rise(s, 0f),
        )
        BoxWithConstraints(Modifier.align(Alignment.BottomStart).padding(start = sdp(22f), end = sdp(22f), bottom = sdp(64f)).fillMaxWidth().height(sdp(230f))) {
            val gap = sdp(6f)
            // One bar a month the story counts (January to November).
            val count = story.months.size.coerceIn(1, 12)
            val col = (maxWidth - gap * (count - 1)) / count
            Row(Modifier.fillMaxSize().clearAndSetSemantics { contentDescription = "Most music in ${MonthNames[top]}" }, horizontalArrangement = Arrangement.spacedBy(gap)) {
                story.months.take(count).forEachIndexed { i, sec ->
                    val h = max(sec / peak, .02).toFloat()
                    val delay = if (i == top) 620f else spread(i, count, 500f) + 100f
                    Column(Modifier.weight(1f).fillMaxHeight(), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Bottom) {
                        Box(
                            Modifier
                                .fillMaxWidth()
                                .weight(1f, fill = true)
                                .drawBehind {
                                    val p = if (s.reduce) (s.time() / 200f).coerceIn(0f, 1f) else step(s.time(), delay, 700f)
                                    val barH = size.height * h
                                    val shownTop = size.height - barH * (if (s.reduce) 1f else p)
                                    val a = if (s.reduce) p else 1f
                                    val color = if (i == top) StoryAmber else StoryPaper.copy(alpha = .3f)
                                    val path = Path().apply {
                                        addRoundRect(
                                            androidx.compose.ui.geometry.RoundRect(
                                                0f, size.height - barH, size.width, size.height,
                                                topLeftCornerRadius = CornerRadius(6.dp.toPx()), topRightCornerRadius = CornerRadius(6.dp.toPx()),
                                                bottomLeftCornerRadius = CornerRadius(2.dp.toPx()), bottomRightCornerRadius = CornerRadius(2.dp.toPx()),
                                            ),
                                        )
                                    }
                                    clipRect(top = shownTop) { drawPath(path, color.copy(alpha = color.alpha * a)) }
                                },
                        )
                        Spacer(Modifier.height(sdp(6f)))
                        Text("JFMAMJJASOND"[i].toString(), style = body(10f, FontWeight.SemiBold, .6f), lineHeight = 1.em)
                    }
                }
            }
            // The tag over the busiest month, after its bar.
            val hours = (story.months.getOrElse(top) { 0.0 } / 3600).roundToInt().coerceAtLeast(1)
            Box(
                Modifier
                    .offset(x = (col + gap) * top + col / 2, y = -sdp(12f))
                    .layout { m, c ->
                        val p = m.measure(c.copy(minWidth = 0, maxWidth = Constraints.Infinity))
                        layout(0, 0) { p.place(-p.width / 2, -p.height) }
                    }
                    .graphicsLayer {
                        val t = s.time()
                        if (s.reduce) alpha = ((t - 200f) / 200f).coerceIn(0f, 1f)
                        else {
                            val p = ((t - 1200f) / 500f).coerceIn(0f, 1f)
                            alpha = p
                            translationY = -12f * s.unit * density * (1 - Drop.transform(p))
                        }
                    },
            ) { Tag(hoursWord(hours)) }
        }
    }
}

@Composable
private fun Tag(text: String) {
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Text(
            text,
            style = body(12f, FontWeight.Bold).copy(color = StoryInk),
            maxLines = 1,
            modifier = Modifier.clip(RoundedCornerShape(sdp(10f))).background(StoryPaper).padding(horizontal = sdp(10f), vertical = sdp(6f)),
        )
        Canvas(Modifier.size(10.dp, 5.dp)) {
            drawPath(Path().apply { moveTo(0f, 0f); lineTo(size.width, 0f); lineTo(size.width / 2, size.height); close() }, StoryPaper)
        }
    }
}

// ---------- page 4: the top artist

@Composable
internal fun ArtistPage(s: StoryScene) {
    val artist = s.story.topArtist
    val context = LocalContext.current
    Box(Modifier.fillMaxSize()) {
        Text("Your top artist", style = display(22f), modifier = Modifier.inner().rise(s, 0f))
        if (artist == null) return@Box
        // Low enough that the turning words clear the title, with room to spare.
        Column(Modifier.fillMaxWidth().padding(top = sdp(132f)), horizontalAlignment = Alignment.CenterHorizontally) {
            Box(Modifier.size(sdp(220f)), contentAlignment = Alignment.Center) {
                val ring = "TOP ARTIST ${s.story.year} • ".repeat(3)
                val typeface = remember { runCatching { ResourcesCompat.getFont(context, R.font.inter_700) }.getOrNull() }
                Canvas(
                    Modifier
                        .fillMaxSize()
                        .clearAndSetSemantics { }
                        .graphicsLayer {
                            val t = s.time()
                            alpha = if (s.reduce) (t / 200f).coerceIn(0f, 1f) else step(t, 500f, 600f, androidx.compose.animation.core.Ease)
                            if (!s.reduce) rotationZ = (t / 14000f * 360f) % 360f
                        },
                ) {
                    val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
                        color = StoryPaper.toArgb()
                        textSize = 12.5f * s.unit * density
                        letterSpacing = .24f
                        typeface?.let { this.typeface = it }
                    }
                    val r = 96f / 220f * size.width
                    val path = android.graphics.Path().apply { addCircle(size.width / 2, size.height / 2, r, android.graphics.Path.Direction.CW) }
                    // Fit the words round the circle exactly.
                    val want = (2 * PI * r).toFloat()
                    val have = paint.measureText(ring)
                    if (have > 0) paint.textSize *= want / have
                    drawIntoCanvas { it.nativeCanvas.drawTextOnPath(ring, path, 0f, 0f, paint) }
                }
                StoryCover(
                    artist.image, artist.name,
                    Modifier
                        .size(sdp(152f))
                        .graphicsLayer {
                            val t = s.time()
                            if (s.reduce) alpha = (t / 200f).coerceIn(0f, 1f)
                            else {
                                val p = step(t, 100f, 900f, Spring13)
                                val f = ((t - 100f) / 900f).coerceIn(0f, 1f)
                                alpha = f
                                scaleX = .6f + .4f * p
                                scaleY = .6f + .4f * p
                            }
                        }
                        .shadow(20.dp, CircleShape, ambientColor = Color.Black, spotColor = Color.Black),
                    CircleShape,
                )
            }
            Spacer(Modifier.height(sdp(14f)))
            val name = artist.name
            val size = when {
                name.length > 28 -> 22f
                name.length > 14 -> 28f
                else -> 38f
            }
            MaskedWords(name, s, 450f, 250f, display(size, height = 1.08f), maxLines = 3, modifier = Modifier.fillMaxWidth().padding(horizontal = sdp(20f)))
            Text(
                "${hoursWord(maxOf(1, (artist.seconds / 3600).toInt()))}, ${count(artist.plays, "play")}",
                style = body(13f, FontWeight.SemiBold, .8f),
                textAlign = TextAlign.Center,
                modifier = Modifier.padding(top = sdp(12f)).rise(s, 700f),
            )
        }
    }
}

// ---------- page 5: the top songs

@Composable
internal fun SongsPage(s: StoryScene) {
    val songs = s.story.topSongs.take(5)
    val all = covers(s.story)
    Column(Modifier.fillMaxSize().inner()) {
        Text("Your top songs", style = display(30f), modifier = Modifier.rise(s, 0f))
        Column(Modifier.padding(top = sdp(18f))) {
            songs.forEachIndexed { i, song ->
                val first = i == 0
                val delay = listOf(160f, 300f, 380f, 430f, 460f)[i]
                val far = if (first) 180f else 120f
                val turn = if (first) 6f else 4f
                Row(
                    Modifier
                        .then(if (first) Modifier.padding(bottom = sdp(14f)) else Modifier.padding(bottom = sdp(12f)))
                        .graphicsLayer {
                            val t = s.time()
                            if (s.reduce) alpha = (t / 200f).coerceIn(0f, 1f)
                            else {
                                val f = ((t - delay) / 700f).coerceIn(0f, 1f)
                                val p = Fly.transform(f)
                                alpha = StoryOut.transform(f)
                                translationX = (1 - p) * far * s.unit * density
                                rotationZ = (1 - p) * turn
                            }
                        }
                        .then(
                            if (first) Modifier.offset(x = -sdp(10f)).requiredWidthPlus(sdp(20f)).clip(RoundedCornerShape(sdp(16f))).background(StoryPaper.copy(alpha = .1f)).padding(sdp(10f))
                            else Modifier.fillMaxWidth(),
                        )
                        .semantics(mergeDescendants = true) { contentDescription = "${i + 1}. ${song.title}, ${song.artist}" },
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(sdp(12f)),
                ) {
                    Text("${i + 1}", style = display(if (first) 32f else 24f, height = 1f, color = if (first) StoryPaper else StoryPaper.copy(alpha = .55f)), modifier = Modifier.width(sdp(24f)))
                    val (path, seed) = song.artwork to (all.getOrNull(i)?.second ?: song.title)
                    if (first) {
                        Box(Modifier.size(sdp(62f))) {
                            // The record slides 24 out of its cover and turns, 1.8 s a turn.
                            Box(
                                Modifier
                                    .offset(sdp(3f), sdp(3f))
                                    .size(sdp(56f))
                                    .graphicsLayer {
                                        val t = s.time()
                                        if (!s.reduce) {
                                            translationX = step(t, 900f, 600f) * 24f * s.unit * density
                                            if (t > 900f) rotationZ = ((t - 900f) / 1800f * 360f) % 360f
                                        } else translationX = 24f * s.unit * density
                                    }
                                    .drawBehind { record() },
                            )
                            StoryCover(path ?: all.getOrNull(0)?.first, seed, Modifier.size(sdp(62f)).shadow(8.dp, RoundedCornerShape(sdp(9f))), RoundedCornerShape(sdp(9f)))
                        }
                    } else {
                        StoryCover(path ?: all.getOrNull(i % all.size)?.first, seed, Modifier.size(sdp(44f)).shadow(8.dp, RoundedCornerShape(sdp(9f))), RoundedCornerShape(sdp(9f)))
                    }
                    Column(Modifier.weight(1f).then(if (first) Modifier.padding(start = sdp(22f)) else Modifier)) {
                        Text(song.title, style = body(if (first) 16f else 14f, FontWeight.SemiBold), maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(song.artist, style = body(12f, FontWeight.Medium, .65f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    if (first) Equalizer(s) else Text(number(song.plays.toLong()), style = body(12f, FontWeight.SemiBold, .7f))
                }
            }
        }
    }
}

/** Width plus `extra`, so the first row's card reaches past the page's padding. */
private fun Modifier.requiredWidthPlus(extra: Dp) = layout { m, c ->
    val more = extra.roundToPx()
    val p = m.measure(c.copy(minWidth = c.maxWidth + more, maxWidth = c.maxWidth + more))
    layout(c.maxWidth, p.height) { p.place(0, 0) }
}

/** A black record with grooves and an amber label. */
private fun DrawScope.record() {
    val r = size.minDimension / 2
    val c = center
    drawCircle(Color(0xFF0E0E0E), r, c)
    drawCircle(Color(0xFF1D1D1D), r * .49f, c)
    drawCircle(Color(0xFF111111), r * .47f, c)
    drawCircle(Color(0xFF1B1B1B), r * .33f, c)
    drawCircle(Color(0xFF111111), r * .31f, c)
    drawCircle(StoryAmber, r * .11f, c)
}

/** Three small amber bars, moving while the song is number 1 (still with Reduce motion). */
@Composable
private fun Equalizer(s: StoryScene) {
    Canvas(Modifier.size(sdp(13f), sdp(16f)).clearAndSetSemantics { }) {
        val w = 3f * s.unit * density
        val gap = (size.width - 3 * w) / 2
        repeat(3) { i ->
            val k = if (s.reduce) 1f else {
                val phase = ((s.time() / 900f) + i * (1f / 3f)) % 1f
                val tri = if (phase < .5f) phase * 2 else (1 - phase) * 2
                .25f + .75f * EaseInOut.transform(tri)
            }
            val h = size.height * k
            drawRoundRect(StoryAmber, Offset(i * (w + gap), size.height - h), Size(w, h), CornerRadius(1.dp.toPx()))
        }
    }
}

// ---------- page 6: the sound, bubbles to throw

private class GenreBubble(val name: String, val share: Float, val r: Float, var x: Float, var y: Float, var vx: Float, var vy: Float, val color: Color) {
    var s = 1f
}

private val BubbleTints = listOf(0xFFE2B46C, 0xFFF3F1EE, 0xFF9FC6E8, 0xFFE49AB3, 0xFFB9D8B0, 0xFFF0C89A).map { Color(it) }

@Composable
internal fun SoundPage(s: StoryScene, material: Boolean = false) {
    val story = s.story
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val w = constraints.maxWidth.toFloat()
        val h = constraints.maxHeight.toFloat()
        val d = LocalDensity.current.density * s.unit
        val measurer = rememberTextMeasurer()
        val scope = rememberCoroutineScope()
        val bubbles = remember(w, h) {
            val most = story.genres.maxOfOrNull { it.share }?.takeIf { it > 0 } ?: 1f
            story.genres.mapIndexed { i, g ->
                GenreBubble(
                    g.name, g.share, 22 * d + (w * .26f - 22 * d) * sqrt(g.share / most),
                    w / 2 + (if (i % 2 == 1) 40 else -40) * d,
                    if (s.reduce) h * .58f else h + 60 * d + i * 50 * d,
                    0f, if (s.reduce) 0f else -6 * d, BubbleTints[i % BubbleTints.size],
                )
            }
        }
        var held by remember { mutableStateOf<GenreBubble?>(null) }
        // A thrown bubble flies at once, while the story still waits its 1.2 s.
        var thrown by remember { mutableStateOf(false) }
        var frame by remember { mutableIntStateOf(0) }
        // Under the sound line, however many lines it takes.
        var titleFoot by remember { mutableFloatStateOf(150 * d) }
        fun top() = max(150 * d, titleFoot + 12 * d)
        val bottom = h - 70 * d
        fun sim(k: Float) {
            for (b in bubbles) {
                b.s += ((if (b === held) 1.08f else 1f) - b.s) * min(1f, .25f * k)
                if (b === held) continue
                b.vx += (w / 2 - b.x) * .0016f * k
                b.vy += (h * .58f - b.y) * .0016f * k
                val f = .965f.pow(k)
                b.vx *= f
                b.vy *= f
                b.x += b.vx * k
                b.y += b.vy * k
                if (b.x < b.r) { b.x = b.r; b.vx *= -.6f }
                if (b.x > w - b.r) { b.x = w - b.r; b.vx *= -.6f }
                if (b.y < top() + b.r) { b.y = top() + b.r; b.vy *= -.6f }
                if (b.y > bottom - b.r && b.vy > 0 && b.y < h + 20 * d) { b.y = bottom - b.r; b.vy *= -.6f }
            }
            for (i in bubbles.indices) for (j in i + 1 until bubbles.size) {
                val a = bubbles[i]
                val b = bubbles[j]
                val dx = b.x - a.x
                val dy = b.y - a.y
                val dist = hypot(dx, dy).takeIf { it > 0f } ?: 1f
                val o = a.r + b.r + 3 * d - dist
                if (o > 0) {
                    val nx = dx / dist
                    val ny = dy / dist
                    val ka = if (a === held) 0f else if (b === held) 1f else .5f
                    val kb = 1 - ka
                    a.x -= nx * o * ka; a.y -= ny * o * ka
                    b.x += nx * o * kb; b.y += ny * o * kb
                }
            }
        }
        // Reduce motion: they start settled (and can still be dragged).
        remember(bubbles) { if (s.reduce) repeat(300) { sim(1f) }; 0 }
        LaunchedEffect(bubbles) {
            var last = withFrameNanos { it }
            while (true) {
                val now = withFrameNanos { it }
                val k = min(3f, (now - last) / 16_666_667f)
                last = now
                // Time-based, so the same speed at 60 and 120 Hz; still while paused, but a
                // bubble in hand still moves the others.
                if ((!s.reduce && !s.clock.paused) || held != null || thrown) sim(k)
                frame++
            }
        }
        Canvas(
            Modifier
                .fillMaxSize()
                .clearAndSetSemantics { }
                .then(
                    if (s.tv) Modifier else Modifier.pointerInput(bubbles) {
                        var release: Job? = null
                        awaitEachGesture {
                            val down = awaitFirstDown(requireUnconsumed = true)
                            val p = down.position
                            // Only a touch on a bubble (its radius and 8 more) grabs it.
                            val b = bubbles.lastOrNull { hypot(it.x - p.x, it.y - p.y) < it.r + 8 * d } ?: return@awaitEachGesture
                            down.consume()
                            release?.cancel()
                            thrown = false
                            s.clock.quiet = true
                            held = b
                            val offX = b.x - p.x
                            val offY = b.y - p.y
                            val samples = ArrayList<Triple<Long, Float, Float>>()
                            samples += Triple(down.uptimeMillis, p.x, p.y)
                            var lastT = down.uptimeMillis
                            while (true) {
                                val c = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                                c.consume()
                                if (!c.pressed) { lastT = c.uptimeMillis; break }
                                b.x = c.position.x + offX
                                b.y = c.position.y + offY
                                samples += Triple(c.uptimeMillis, c.position.x, c.position.y)
                                if (samples.size > 8) samples.removeAt(0)
                            }
                            // The throw: the speed over the last 80 ms, nothing if the finger
                            // rested over 50 ms, at most 2.4 px/ms.
                            val recent = samples.filter { lastT - it.first < 80 }
                            var vx = 0f
                            var vy = 0f
                            if (recent.size > 1 && lastT - samples.last().first < 50) {
                                val a = recent.first()
                                val z = recent.last()
                                val dt = max(1L, z.first - a.first).toFloat()
                                vx = (z.second - a.second) / dt
                                vy = (z.third - a.third) / dt
                            }
                            val speed = hypot(vx, vy)
                            val cap = 2.4f * d
                            val k = if (speed > cap) cap / speed else 1f
                            b.vx = vx * k * 16.67f
                            b.vy = vy * k * 16.67f
                            held = null
                            thrown = true
                            release = scope.launch { delay(1200); thrown = false; s.clock.quiet = false }
                        }
                    },
                ),
        ) {
            frame
            for (b in bubbles) {
                val r = b.r * b.s
                val center = Offset(b.x, b.y)
                if (material) drawCircle(b.color, r, center)
                else drawCircle(Brush.radialGradient(listOf(b.color, b.color.copy(alpha = .2f)), Offset(b.x - r * .35f, b.y - r * .4f), r * 1.25f), r, center)
                drawCircle(Color.White.copy(alpha = .35f), r, center, style = Stroke(1.dp.toPx()))
                val big = r > 34 * d
                val label = measurer.measure(
                    b.name,
                    TextStyle(fontFamily = StoryText, fontWeight = FontWeight.Bold, fontSize = (r / 3.2f).coerceIn(10 * d, 16 * d).toSp(), color = Color(0xFF14100E)),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    constraints = Constraints(maxWidth = (r * 1.8f).roundToInt().coerceAtLeast(1)),
                )
                drawText(label, topLeft = Offset(b.x - label.size.width / 2, b.y + (if (big) -2 * d else 4 * d) - label.firstBaseline))
                if (big) {
                    val pct = measurer.measure("${(b.share * 100).roundToInt()}%", TextStyle(fontFamily = StoryText, fontWeight = FontWeight.SemiBold, fontSize = (11 * d).toSp(), color = Color(0xFF14100E)))
                    drawText(pct, topLeft = Offset(b.x - pct.size.width / 2, b.y + 14 * d - pct.firstBaseline))
                }
            }
        }
        val accent = story.soundAccent
        Text(
            buildAnnotatedString {
                val at = if (accent.isEmpty()) -1 else story.soundLine.indexOf(accent, ignoreCase = true)
                if (at < 0) append(story.soundLine) else {
                    append(story.soundLine.substring(0, at))
                    withStyle(SpanStyle(color = StoryAmber)) { append(story.soundLine.substring(at, at + accent.length)) }
                    append(story.soundLine.substring(at + accent.length))
                }
            },
            style = display(30f),
            modifier = Modifier.inner().onGloballyPositioned { titleFoot = it.boundsInParent().bottom - 24 * d }.rise(s, 0f),
        )
        Text(
            story.soundFoot,
            style = body(13f, alpha = .8f),
            modifier = Modifier.align(Alignment.BottomStart).padding(start = sdp(22f), end = sdp(22f), bottom = sdp(40f)).rise(s, 600f),
        )
    }
}

// ---------- page 7: the picture to share

private class Confetti(var x: Float, var y: Float, var vx: Float, var vy: Float, var r: Float, val vr: Float, val w: Float, val h: Float, val color: Color)

private val ConfettiColors = listOf(StoryAmber, StoryPaper, Color(0xFF2A8C88), Color(0xFFC4512F))

@Composable
internal fun SharePage(s: StoryScene, share: () -> Unit, save: () -> Unit) {
    val tilt = rememberTilt(!s.reduce && !s.tv)
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val d = LocalDensity.current.density * s.unit
        val w = constraints.maxWidth.toFloat()
        val stageTop = sdp(76f)
        val actsBottom = sdp(26f)
        // A narrow column (a phone on its side) keeps more of its width for the card and buttons.
        val side = if (maxWidth < 300.dp) sdp(14f) else sdp(34f)
        val stageW = maxWidth - side * 2
        val stageH = maxHeight - stageTop - actsBottom - 48.dp - sdp(20f)
        val cardW = minOf(stageW, stageH * 9f / 16f)
        val cardH = cardW * 16f / 9f
        // Confetti, from behind the card's top edge, on the frame it lands (1 s in).
        val pieces = remember {
            val random = java.util.Random(26)
            List(80) { i ->
                val a = (-PI / 2 + (random.nextFloat() - .5f) * 1.6f).toFloat()
                val sp = 6 + random.nextFloat() * 7
                Confetti(40 * d + random.nextFloat() * (w - 80 * d), 0f, cos(a) * sp * d, sin(a) * sp * d, random.nextFloat() * 6, (random.nextFloat() - .5f) * .4f, (4 + random.nextFloat() * 4) * d, (6 + random.nextFloat() * 6) * d, ConfettiColors[i % 4])
            }
        }
        var burst by remember { mutableFloatStateOf(0f) }
        val originY = with(LocalDensity.current) { (stageTop + sdp(20f)).toPx() }
        LaunchedEffect(Unit) {
            if (s.reduce) return@LaunchedEffect
            var last = withFrameNanos { it }
            var started = false
            while (burst < 2600f) {
                val now = withFrameNanos { it }
                val k = min(3f, (now - last) / 16_666_667f)
                last = now
                if (s.time() < 1000f) continue
                if (!started) { started = true; pieces.forEach { it.y = originY } }
                if (s.clock.paused) continue
                burst += k * 16.667f
                for (p in pieces) {
                    p.vy += .22f * d * k
                    p.vx *= .985f.pow(k)
                    p.x += p.vx * k
                    p.y += p.vy * k
                    p.r += p.vr * k
                }
            }
        }
        Canvas(Modifier.fillMaxSize().clearAndSetSemantics { }) {
            val k = burst / 2600f
            if (burst <= 0f || k >= 1f) return@Canvas
            for (p in pieces) {
                translate(p.x, p.y) {
                    rotate(p.r * 180f / PI.toFloat(), Offset.Zero) {
                        val hh = p.h * abs(cos(p.r * 2))
                        drawRect(p.color.copy(alpha = (1 - k).coerceIn(0f, 1f)), Offset(-p.w / 2, -p.h / 2), Size(p.w, hh))
                    }
                }
            }
        }
        Box(Modifier.fillMaxWidth().padding(top = stageTop), contentAlignment = Alignment.TopCenter) {
            Box(
                Modifier
                    .size(cardW, cardH)
                    .graphicsLayer {
                        val t = s.time()
                        cameraDistance = 900f * d
                        if (s.reduce) {
                            alpha = (t / 200f).coerceIn(0f, 1f)
                            return@graphicsLayer
                        }
                        val f = ((t - 100f) / 900f).coerceIn(0f, 1f)
                        val p = Spring135.transform(f)
                        alpha = ((t - 100f) / 250f).coerceIn(0f, 1f)
                        val sc = .88f + .12f * p
                        scaleX = sc
                        scaleY = sc
                        val (tx, ty) = tilt()
                        rotationY = -24f * (1 - p) + tx * 8f
                        rotationX = 10f * (1 - p) - ty * 6f
                    }
                    .shadow(30.dp, RoundedCornerShape(20.dp), ambientColor = Color.Black, spotColor = Color.Black)
                    .clip(RoundedCornerShape(20.dp))
                    .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
                    .drawWithContent {
                        drawContent()
                        if (s.reduce) return@drawWithContent
                        val (tx, ty) = tilt()
                        // Glare that moves with the tilt.
                        val g = Offset(size.width / 2 + tx * size.width * .5f, size.height / 2 + ty * size.height * .5f)
                        drawCircle(Brush.radialGradient(listOf(Color.White.copy(alpha = .3f), Color.Transparent), g, size.maxDimension), size.maxDimension, g, blendMode = BlendMode.Softlight)
                        // One light sweep as it lands.
                        val q = step(s.time(), 1000f, 900f)
                        if (q in 0.001f..0.999f) {
                            val cx = size.width * (1.3f - 1.6f * q)
                            val v = Offset(.906f, .423f) * size.width * .35f
                            val c = Offset(cx, size.height / 2)
                            drawRect(Brush.linearGradient(0f to Color.Transparent, .5f to Color.White.copy(alpha = .3f), 1f to Color.Transparent, start = c - v, end = c + v))
                        }
                    },
            ) { StoryPicture(s.story, cardW) }
        }
        Row(
            Modifier.align(Alignment.BottomCenter).padding(start = side, end = side, bottom = actsBottom).fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(sdp(10f)),
        ) {
            StoryButton("Share", true, Modifier.weight(1f), share)
            StoryButton("Save picture", false, Modifier.weight(1f), save)
        }
    }
}

@Composable
private fun StoryButton(label: String, filled: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val interaction = remember { MutableInteractionSource() }
    Box(
        modifier
            .height(48.dp)
            .pressScale(interaction, .97f, 24.dp)
            .clip(RoundedCornerShape(50))
            .background(if (filled) StoryPaper else StoryPaper.copy(alpha = .14f))
            .then(if (filled) Modifier else Modifier.drawBehind { drawRoundRect(StoryPaper.copy(alpha = .2f), cornerRadius = CornerRadius(size.height / 2), style = Stroke(1.dp.toPx())) })
            .clickable(interaction, null, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Text(label, style = body(13f, FontWeight.Bold).copy(color = if (filled) StoryInk else StoryPaper), maxLines = 1, softWrap = false, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(horizontal = 8.dp))
    }
}

/**
 * The phone's tilt, -1..1 on each side, smoothed: the share card leans a little with it. Off with
 * Reduce motion and on a TV.
 */
@Composable
private fun rememberTilt(on: Boolean): () -> Pair<Float, Float> {
    val context = LocalContext.current
    var x by remember { mutableFloatStateOf(0f) }
    var y by remember { mutableFloatStateOf(0f) }
    DisposableEffect(on) {
        val sensors = context.getSystemService(android.content.Context.SENSOR_SERVICE) as? SensorManager
        val gravity = sensors?.getDefaultSensor(Sensor.TYPE_GRAVITY) ?: sensors?.getDefaultSensor(Sensor.TYPE_ACCELEROMETER)
        if (!on || sensors == null || gravity == null) return@DisposableEffect onDispose { }
        var rest: Pair<Float, Float>? = null
        val listener = object : SensorEventListener {
            override fun onSensorChanged(e: SensorEvent) {
                val gx = (-e.values[0] / 9.81f).coerceIn(-1f, 1f)
                val gy = (e.values[1] / 9.81f).coerceIn(-1f, 1f)
                val r = rest ?: (gx to gy).also { rest = it }
                x += (((gx - r.first) * 2f).coerceIn(-1f, 1f) - x) * .15f
                y += (((gy - r.second) * 2f).coerceIn(-1f, 1f) - y) * .15f
            }
            override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) {}
        }
        sensors.registerListener(listener, gravity, SensorManager.SENSOR_DELAY_GAME)
        onDispose { sensors.unregisterListener(listener) }
    }
    return { x to y }
}

/**
 * The picture people share, as a still card (the drawing's `.pic`, 230 wide): the cover wall
 * fading down, the year, the hours in amber, top artist, top song, sound, the small genre shape,
 * and Needle at the foot. The PNG itself comes from the core.
 */
@Composable
private fun StoryPicture(story: StoryData, width: Dp) {
    val k = width.value / 230f
    val density = LocalDensity.current
    fun px(n: Float) = (n * k).dp
    fun sp(n: Float) = with(density) { (n * k).dp.toSp() }
    val pal = story.palettes.lastOrNull() ?: listOf(Color(0xFFC4512F), Color(0xFF1F6F6A), StoryAmber)
    val all = covers(story)
    Box(
        Modifier
            .fillMaxSize()
            .drawBehind {
                drawRect(StoryInk)
                aurora(pal[0], pal[1], pal[2], 0f, .6f)
                grain()
            }
            .semantics(mergeDescendants = true) { contentDescription = "Your ${story.year} in music, ${hoursWord(story.hours)}" },
    ) {
        // The cover wall: one big, four small, fading down.
        Column(
            Modifier
                .fillMaxWidth()
                .fillMaxHeight(.46f)
                .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
                .drawWithContent {
                    drawContent()
                    drawRect(Brush.verticalGradient(.55f to Color.Black, 1f to Color.Transparent), blendMode = BlendMode.DstIn)
                },
            verticalArrangement = Arrangement.spacedBy(px(3f)),
        ) {
            fun c(i: Int) = all[i % all.size]
            Row(Modifier.fillMaxWidth().weight(2f), horizontalArrangement = Arrangement.spacedBy(px(3f))) {
                StoryCover(c(0).first, c(0).second, Modifier.weight(2f).fillMaxHeight(), RoundedCornerShape(0.dp))
                Column(Modifier.weight(1f).fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(px(3f))) {
                    StoryCover(c(1).first, c(1).second, Modifier.fillMaxWidth().weight(1f), RoundedCornerShape(0.dp))
                    StoryCover(c(2).first, c(2).second, Modifier.fillMaxWidth().weight(1f), RoundedCornerShape(0.dp))
                }
            }
            Row(Modifier.fillMaxWidth().weight(1f), horizontalArrangement = Arrangement.spacedBy(px(3f))) {
                StoryCover(c(3).first, c(3).second, Modifier.weight(2f).fillMaxHeight(), RoundedCornerShape(0.dp))
                StoryCover(c(4).first, c(4).second, Modifier.weight(1f).fillMaxHeight(), RoundedCornerShape(0.dp))
            }
        }
        androidx.compose.runtime.CompositionLocalProvider(
            androidx.compose.material3.LocalTextStyle provides androidx.compose.material3.LocalTextStyle.current.copy(
                lineHeightStyle = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.Both),
            ),
        ) {
        BoxWithConstraints(Modifier.fillMaxSize()) {
            // Its foot just above the mark, so it never runs into it (about 38 % down on a 9:16 card).
            Column(Modifier.align(Alignment.BottomStart).padding(start = px(16f), end = px(16f), bottom = px(44f))) {
                Text("${story.year}", fontFamily = StoryDisplay, fontWeight = FontWeight.ExtraBold, fontSize = sp(58f), lineHeight = sp(52f), maxLines = 1, letterSpacing = (-.05).em, color = StoryPaper)
                Row(Modifier.padding(top = px(10f)), verticalAlignment = Alignment.Bottom) {
                    Text(number(story.hours.toLong()), fontFamily = StoryDisplay, fontWeight = FontWeight.ExtraBold, fontSize = sp(22f), lineHeight = sp(22f), color = StoryAmber)
                    Text(
                        if (story.hours == 1) "hour of music" else "hours of music",
                        fontFamily = StoryText, fontWeight = FontWeight.SemiBold, fontSize = sp(12f), color = StoryPaper.copy(alpha = .75f),
                        modifier = Modifier.padding(start = px(4f)),
                    )
                }
                Column(Modifier.padding(top = px(14f), end = px(56f)), verticalArrangement = Arrangement.spacedBy(px(9f))) {
                    story.topArtist?.let { Fact("Top artist", it.name, ::sp) }
                    story.topSongs.firstOrNull()?.let { Fact("Top song", it.title, ::sp) }
                    story.genres.firstOrNull()?.let { Fact("Sound", it.name, ::sp) }
                }
            }
        }
        }
        if (story.genres.size >= 3) {
            Canvas(Modifier.align(Alignment.BottomEnd).padding(end = px(14f), bottom = px(52f)).size(px(52f))) { radar(story.genres) }
        }
        Row(Modifier.align(Alignment.BottomStart).padding(start = px(16f), bottom = px(14f)), verticalAlignment = Alignment.CenterVertically) {
            Canvas(Modifier.size(px(18f))) { needleLogo() }
            Spacer(Modifier.width(px(6f)))
            Text("Needle", fontFamily = StoryText, fontWeight = FontWeight.Bold, fontSize = sp(11f), color = StoryPaper)
        }
    }
}

@Composable
private fun Fact(title: String, value: String, sp: (Float) -> androidx.compose.ui.unit.TextUnit) {
    Column {
        Text(title, fontFamily = StoryText, fontWeight = FontWeight.SemiBold, fontSize = sp(9f), lineHeight = sp(11f), color = StoryPaper.copy(alpha = .6f), maxLines = 1)
        Text(value, fontFamily = StoryDisplay, fontWeight = FontWeight.Bold, fontSize = sp(14f), lineHeight = sp(16f), color = StoryPaper, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** The small genre shape: a ring of the genres, the shares filled in amber. */
private fun DrawScope.radar(genres: List<StoryGenre>) {
    val n = genres.size
    val most = genres.maxOf { it.share }.takeIf { it > 0 } ?: 1f
    val u = size.width / 52f
    fun at(i: Int, r: Float): Offset {
        val a = -PI / 2 + i * 2 * PI / n
        return Offset((26 + r * cos(a)).toFloat() * u, (26 + r * sin(a)).toFloat() * u)
    }
    val ring = Path().apply { (0 until n).forEach { i -> val p = at(i, 24f); if (i == 0) moveTo(p.x, p.y) else lineTo(p.x, p.y) }; close() }
    val shape = Path().apply { genres.forEachIndexed { i, g -> val p = at(i, 6 + 20 * sqrt(g.share / most)); if (i == 0) moveTo(p.x, p.y) else lineTo(p.x, p.y) }; close() }
    drawPath(ring, StoryPaper.copy(alpha = .25f), style = Stroke(1f * u))
    drawPath(shape, StoryAmber.copy(alpha = .4f))
    drawPath(shape, StoryAmber, style = Stroke(1.2f * u))
}

/** Needle's logo (the record and the tonearm), drawn from its 512 box. */
private fun DrawScope.needleLogo() {
    val u = size.width / 512f
    val c = Offset(236 * u, 288 * u)
    drawCircle(
        Brush.radialGradient(0f to Color(0xFFF6D9A4), .55f to StoryAmber, 1f to Color(0xFFAD7A3C), center = Offset(c.x - 150 * u * .28f, c.y - 150 * u * .4f), radius = 150 * u * 1.7f),
        150 * u, c,
    )
    drawCircle(Color(0xFF1B1816), 54 * u, c)
    drawCircle(StoryAmber, 12 * u, c)
    drawLine(Color(0xFFF2E8D6), Offset(420 * u, 98 * u), Offset(318 * u, 224 * u), 22 * u, StrokeCap.Round)
    drawCircle(Color(0xFFF2E8D6), 30 * u, Offset(420 * u, 98 * u))
    drawCircle(Color(0xFF1B1816), 12 * u, Offset(420 * u, 98 * u))
}

/** The History card's 2x2 mosaic and its colours, shared with the card. */
@Composable
internal fun StoryMosaic(story: StoryData?, modifier: Modifier, corner: Dp = 12.dp) {
    val all = if (story != null) covers(story) else DemoSeeds.map { null to it }
    Column(modifier.clip(RoundedCornerShape(corner)), verticalArrangement = Arrangement.spacedBy(2.dp)) {
        repeat(2) { row ->
            Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                repeat(2) { col ->
                    val (path, seed) = all[(row * 2 + col) % all.size]
                    StoryCover(path, seed, Modifier.weight(1f).fillMaxHeight(), RoundedCornerShape(0.dp))
                }
            }
        }
    }
}
