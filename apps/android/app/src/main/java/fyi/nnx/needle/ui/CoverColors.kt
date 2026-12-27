package fyi.nnx.needle.ui

import android.os.Build
import android.util.LruCache
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.Animatable
import androidx.compose.ui.graphics.lerp
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.runtime.collectAsState
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import coil3.request.transformations
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.palette.graphics.Palette
import coil3.compose.AsyncImage
import coil3.imageLoader
import coil3.request.ImageRequest
import coil3.request.SuccessResult
import coil3.request.allowHardware
import coil3.toBitmap
import com.materialkolor.hct.Hct
import com.materialkolor.scheme.DynamicScheme
import com.materialkolor.scheme.SchemeContent
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.coroutines.sync.withLock

/** Each cover's own colour, found once. */
private val seeds = LruCache<String, Int>(200)
// The caller that first asked may leave the composition. Waiting callers must
// still be able to obtain the colour, even when that first request is cancelled.
private val seedLocks = Array(32) { kotlinx.coroutines.sync.Mutex() }

fun clearCoverSeeds() {
    seeds.evictAll()
}

/** The colour a cover is known by: its most lively one, or the one it has most of. */
suspend fun coverSeed(context: android.content.Context, path: String): Int? {
    seeds.get(path)?.let { return it }
    val lock = seedLocks[path.hashCode().and(Int.MAX_VALUE) % seedLocks.size]
    return lock.withLock {
        seeds.get(path)?.let { return@withLock it }
        withContext(Dispatchers.IO) {
            val request = ImageRequest.Builder(context).data(fileUri(path)).size(96).allowHardware(false).build()
            val bitmap = (context.imageLoader.execute(request) as? SuccessResult)?.image?.toBitmap()?.let(::trimBars)
                ?: return@withContext null
            val palette = Palette.from(bitmap).generate()
            val seed = (palette.vibrantSwatch ?: palette.dominantSwatch ?: palette.mutedSwatch)?.rgb ?: return@withContext null
            seeds.put(path, seed)
            seed
        }
    }
}

/**
 * Material's whole set of colour roles made from one cover, as Android makes them from the
 * wallpaper: the cover's hue on the page, the buttons, the containers, and the text on them.
 */
fun coverScheme(seed: Int, dark: Boolean, black: Boolean): ColorScheme {
    val s: DynamicScheme = SchemeContent(Hct.fromInt(seed), dark, 0.0)
    fun c(argb: Int) = Color(argb)
    val base = if (dark) darkColorScheme() else lightColorScheme()
    val scheme = base.copy(
        primary = c(s.primary), onPrimary = c(s.onPrimary),
        primaryContainer = c(s.primaryContainer), onPrimaryContainer = c(s.onPrimaryContainer),
        inversePrimary = c(s.inversePrimary),
        secondary = c(s.secondary), onSecondary = c(s.onSecondary),
        secondaryContainer = c(s.secondaryContainer), onSecondaryContainer = c(s.onSecondaryContainer),
        tertiary = c(s.tertiary), onTertiary = c(s.onTertiary),
        tertiaryContainer = c(s.tertiaryContainer), onTertiaryContainer = c(s.onTertiaryContainer),
        background = c(s.background), onBackground = c(s.onBackground),
        surface = c(s.surface), onSurface = c(s.onSurface),
        surfaceVariant = c(s.surfaceVariant), onSurfaceVariant = c(s.onSurfaceVariant),
        surfaceTint = c(s.surfaceTint),
        inverseSurface = c(s.inverseSurface), inverseOnSurface = c(s.inverseOnSurface),
        outline = c(s.outline), outlineVariant = c(s.outlineVariant),
        surfaceBright = c(s.surfaceBright), surfaceDim = c(s.surfaceDim),
        surfaceContainerLowest = c(s.surfaceContainerLowest), surfaceContainerLow = c(s.surfaceContainerLow),
        surfaceContainer = c(s.surfaceContainer), surfaceContainerHigh = c(s.surfaceContainerHigh),
        surfaceContainerHighest = c(s.surfaceContainerHighest),
        primaryFixed = c(s.primaryFixed), primaryFixedDim = c(s.primaryFixedDim),
        onPrimaryFixed = c(s.onPrimaryFixed), onPrimaryFixedVariant = c(s.onPrimaryFixedVariant),
        secondaryFixed = c(s.secondaryFixed), secondaryFixedDim = c(s.secondaryFixedDim),
        onSecondaryFixed = c(s.onSecondaryFixed), onSecondaryFixedVariant = c(s.onSecondaryFixedVariant),
        tertiaryFixed = c(s.tertiaryFixed), tertiaryFixedDim = c(s.tertiaryFixedDim),
        onTertiaryFixed = c(s.onTertiaryFixed), onTertiaryFixedVariant = c(s.onTertiaryFixedVariant),
    )
    // The page itself carries the hue, a little more than Material's near-neutral surfaces, as
    // Apple Music's album pages do.
    val hct = Hct.fromInt(seed)
    val chroma = minOf(hct.chroma, 18.0)
    val page = Color(Hct.from(hct.hue, chroma, if (dark) 11.0 else 95.0).toInt())
    val tinted = scheme.copy(
        background = page,
        surface = page,
        surfaceContainerLow = Color(Hct.from(hct.hue, chroma, if (dark) 14.0 else 92.0).toInt()),
        surfaceContainer = Color(Hct.from(hct.hue, chroma, if (dark) 17.0 else 90.0).toInt()),
        surfaceContainerHigh = Color(Hct.from(hct.hue, chroma, if (dark) 21.0 else 87.0).toInt()),
        surfaceContainerHighest = Color(Hct.from(hct.hue, chroma, if (dark) 25.0 else 84.0).toInt()),
    )
    // Midnight keeps its black page; only the colours on it change.
    return if (black) tinted.copy(background = Color.Black, surface = Color.Black, surfaceContainerLowest = Color.Black) else tinted
}

/** The colour scheme of a cover, or `null` while it is found (or when there is no cover). */
@Composable
fun rememberCoverScheme(path: String?, forceDark: Boolean = false): ColorScheme? {
    val context = LocalContext.current
    val theme = MaterialTheme.colorScheme
    val dark = forceDark || theme.background.luminance() < 0.5f
    val black = theme.background == Color.Black
    // The last cover's scheme stays while the next one's is found, so a new song blends from
    // one cover's colours to the next instead of through the page's own.
    var scheme by remember(dark, black) {
        mutableStateOf(path?.let { seeds.get(it) }?.let { coverScheme(it, dark, black) })
    }
    LaunchedEffect(path, dark, black) {
        if (path == null) {
            scheme = null
            return@LaunchedEffect
        }
        val seed = seeds.get(path) ?: coverSeed(context, path)
        scheme = seed?.let { withContext(Dispatchers.Default) { coverScheme(it, dark, black) } }
    }
    return scheme
}

/** Everything inside takes the cover's colours: the page, the buttons, the menus. */
@Composable
fun CoverTheme(path: String?, dark: Boolean = false, content: @Composable () -> Unit) {
    // Without a cover, a dark place (the player) keeps a dark scheme even in the Day theme.
    val target = rememberCoverScheme(path, dark)
        ?: if (dark && MaterialTheme.colorScheme.background.luminance() > 0.5f) NeedleColors else MaterialTheme.colorScheme
    MaterialTheme(colorScheme = animatedScheme(target), typography = MaterialTheme.typography, shapes = MaterialTheme.shapes) {
        FocusShades(content)
    }
}

/** A colour scheme that blends into the next one, rather than snapping. */
@Composable
fun animatedScheme(target: ColorScheme): ColorScheme {
    var from by remember { mutableStateOf(target) }
    var to by remember { mutableStateOf(target) }
    val t = remember { Animatable(1f) }
    // A page that has just opened takes its cover's colours at once: it is still sliding in,
    // and a blend then would redraw all of it at every frame of the slide as well.
    val born = remember { android.os.SystemClock.uptimeMillis() }
    LaunchedEffect(target) {
        if (target == to) return@LaunchedEffect
        if (android.os.SystemClock.uptimeMillis() - born < 400) {
            from = target
            to = target
            t.snapTo(1f)
            return@LaunchedEffect
        }
        from = blend(from, to, t.value)
        to = target
        t.snapTo(0f)
        t.animateTo(1f, tween(450))
    }
    // In ten steps: every colour on screen is drawn again at each, so not at every frame.
    val stepped by remember { androidx.compose.runtime.derivedStateOf { kotlin.math.round(t.value * 10f) / 10f } }
    return if (stepped >= 1f) to else blend(from, to, stepped)
}

private fun blend(a: ColorScheme, b: ColorScheme, t: Float): ColorScheme = if (t >= 1f) b else b.copy(
        primary = lerp(a.primary, b.primary, t),
        onPrimary = lerp(a.onPrimary, b.onPrimary, t),
        primaryContainer = lerp(a.primaryContainer, b.primaryContainer, t),
        onPrimaryContainer = lerp(a.onPrimaryContainer, b.onPrimaryContainer, t),
        inversePrimary = lerp(a.inversePrimary, b.inversePrimary, t),
        secondary = lerp(a.secondary, b.secondary, t),
        onSecondary = lerp(a.onSecondary, b.onSecondary, t),
        secondaryContainer = lerp(a.secondaryContainer, b.secondaryContainer, t),
        onSecondaryContainer = lerp(a.onSecondaryContainer, b.onSecondaryContainer, t),
        tertiary = lerp(a.tertiary, b.tertiary, t),
        onTertiary = lerp(a.onTertiary, b.onTertiary, t),
        tertiaryContainer = lerp(a.tertiaryContainer, b.tertiaryContainer, t),
        onTertiaryContainer = lerp(a.onTertiaryContainer, b.onTertiaryContainer, t),
        background = lerp(a.background, b.background, t),
        onBackground = lerp(a.onBackground, b.onBackground, t),
        surface = lerp(a.surface, b.surface, t),
        onSurface = lerp(a.onSurface, b.onSurface, t),
        surfaceVariant = lerp(a.surfaceVariant, b.surfaceVariant, t),
        onSurfaceVariant = lerp(a.onSurfaceVariant, b.onSurfaceVariant, t),
        surfaceTint = lerp(a.surfaceTint, b.surfaceTint, t),
        inverseSurface = lerp(a.inverseSurface, b.inverseSurface, t),
        inverseOnSurface = lerp(a.inverseOnSurface, b.inverseOnSurface, t),
        outline = lerp(a.outline, b.outline, t),
        outlineVariant = lerp(a.outlineVariant, b.outlineVariant, t),
        surfaceBright = lerp(a.surfaceBright, b.surfaceBright, t),
        surfaceDim = lerp(a.surfaceDim, b.surfaceDim, t),
        surfaceContainerLowest = lerp(a.surfaceContainerLowest, b.surfaceContainerLowest, t),
        surfaceContainerLow = lerp(a.surfaceContainerLow, b.surfaceContainerLow, t),
        surfaceContainer = lerp(a.surfaceContainer, b.surfaceContainer, t),
        surfaceContainerHigh = lerp(a.surfaceContainerHigh, b.surfaceContainerHigh, t),
        surfaceContainerHighest = lerp(a.surfaceContainerHighest, b.surfaceContainerHighest, t),
)

/**
 * The cover, huge and blurred, drifting slowly behind a page, as Apple Music's moving
 * backgrounds do. Android 11 and older cannot blur, so they get the cover's colour instead.
 * `fade` lets it melt into the page at its foot.
 */
@Composable
fun CoverBackdrop(path: String?, modifier: Modifier = Modifier, dim: Float = 0.35f, fade: Boolean = true, player: Boolean = false) {
    val page = MaterialTheme.colorScheme.background
    val app by fyi.nnx.needle.NeedleApp.instance.app.collectAsState()
    // A page's backdrop rests while the player covers it: nobody sees it turn.
    val still = reduceMotion() || !app.movingBackdrop || (!player && playerShowing.value)
    androidx.compose.foundation.layout.BoxWithConstraints(modifier.clipToBounds().background(page), contentAlignment = androidx.compose.ui.Alignment.Center) {
        if (path != null && Build.VERSION.SDK_INT >= 31) {
            // A square wider than the box's diagonal, so no corner shows as it turns.
            val side = kotlin.math.hypot(maxWidth.value, maxHeight.value).dp * 1.15f
            // Drifting only when it moves at all: a still backdrop takes no frames.
            val turn by if (!still) {
                rememberInfiniteTransition(label = "drift").animateFloat(0f, 360f, infiniteRepeatable(tween(90_000, easing = LinearEasing)), label = "turn")
            } else remember { androidx.compose.runtime.mutableFloatStateOf(0f) }
            AnimatedContent(path, transitionSpec = { fadeIn(tween(600)) togetherWith fadeOut(tween(600)) }, label = "backdrop") { art ->
                // Blurred once, into a small picture, as it loads (BackdropBlur); each frame
                // then only turns that picture. A blur at draw time would be worked out again
                // at every frame of the turn, over a square bigger than the screen.
                val context = androidx.compose.ui.platform.LocalContext.current
                // Fixed for each cover: a header that grows or shrinks as the page scrolls would
                // otherwise make a new blur (and a blink) at each change of size.
                val radius = androidx.compose.runtime.remember(art, app.backdropBlur, side) {
                    kotlin.math.round(app.backdropBlur.coerceIn(20f, 120f) / side.value * 100f) / 100f
                }
                // Where it had turned to: it rests there (the player over it), and turns on from it.
                val last = androidx.compose.runtime.remember { FloatArray(1) }
                val from = androidx.compose.runtime.remember(still) { last[0] }
                // A picture changed in place (an artist's own, chosen again) is a new one.
                val changed = art?.takeIf { !it.startsWith("http") }?.let(::cachedFileStamp)
                val request = androidx.compose.runtime.remember(art, radius, context, changed) {
                    coil3.request.ImageRequest.Builder(context)
                        .data(fileUri(art))
                        .size(BackdropBlur.SIZE)
                        .transformations(TrimBarsInstance, BackdropBlur(radius))
                        .apply { if (changed != null) memoryCacheKey("$art@$changed@$radius") }
                        .build()
                }
                AsyncImage(
                    model = request,
                    contentDescription = null,
                    contentScale = ContentScale.Crop,
                    modifier = Modifier
                        .requiredSize(side)
                        .graphicsLayer {
                            val r = if (still) last[0] else (from + turn) % 360f
                            last[0] = r
                            rotationZ = r
                            translationX = if (still) 0f else kotlin.math.sin(Math.toRadians(r * 2.0)).toFloat() * size.width * 0.06f
                        },
                )
            }
            Box(Modifier.fillMaxSize().background(page.copy(alpha = dim)))
        } else {
            Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.6f)))
        }
        if (fade) {
            val fadeBrush = remember(page) {
                Brush.verticalGradient(
                    0f to page.copy(alpha = 0f),
                    0.32f to page.copy(alpha = 0.16f),
                    0.67f to page.copy(alpha = 0.74f),
                    0.91f to page.copy(alpha = 0.97f),
                    1f to page,
                )
            }
            Box(Modifier.fillMaxSize().background(fadeBrush))
        }
    }
}

/**
 * A cover made small and blurred, once, for the backdrop: `radius` is the blur as a share of
 * the picture's width. Three passes of a box blur, which together look like a soft (Gaussian)
 * blur; on a picture this small it takes a moment, once per cover.
 */
class BackdropBlur(private val radius: Float) : coil3.transform.Transformation() {
    override val cacheKey = "backdrop-blur-1-$radius"

    override suspend fun transform(input: android.graphics.Bitmap, size: coil3.size.Size): android.graphics.Bitmap {
        // The middle square, so a wide cover is cut, not squeezed.
        val side = minOf(input.width, input.height)
        val square = android.graphics.Bitmap.createBitmap(input, (input.width - side) / 2, (input.height - side) / 2, side, side)
        val small = android.graphics.Bitmap.createScaledBitmap(square, SIZE, SIZE, true)
            .copy(android.graphics.Bitmap.Config.ARGB_8888, true)
        val r = (radius * SIZE).toInt().coerceIn(1, SIZE / 4)
        val pixels = IntArray(SIZE * SIZE)
        small.getPixels(pixels, 0, SIZE, 0, 0, SIZE, SIZE)
        val spare = IntArray(SIZE * SIZE)
        repeat(3) {
            boxBlur(pixels, spare, r, horizontal = true)
            boxBlur(spare, pixels, r, horizontal = false)
        }
        small.setPixels(pixels, 0, SIZE, 0, 0, SIZE, SIZE)
        return small
    }

    /** One pass along rows or columns: each pixel the average of those within `r` of it. */
    private fun boxBlur(from: IntArray, to: IntArray, r: Int, horizontal: Boolean) {
        val n = SIZE
        val span = 2 * r + 1
        for (line in 0 until n) {
            var a = 0; var red = 0; var green = 0; var blue = 0
            fun at(i: Int): Int {
                val k = i.coerceIn(0, n - 1)
                return if (horizontal) from[line * n + k] else from[k * n + line]
            }
            for (i in -r..r) {
                val p = at(i)
                a += p ushr 24; red += (p shr 16) and 0xFF; green += (p shr 8) and 0xFF; blue += p and 0xFF
            }
            for (i in 0 until n) {
                to[if (horizontal) line * n + i else i * n + line] =
                    ((a / span) shl 24) or ((red / span) shl 16) or ((green / span) shl 8) or (blue / span)
                val add = at(i + r + 1)
                val drop = at(i - r)
                a += (add ushr 24) - (drop ushr 24)
                red += ((add shr 16) and 0xFF) - ((drop shr 16) and 0xFF)
                green += ((add shr 8) and 0xFF) - ((drop shr 8) and 0xFF)
                blue += (add and 0xFF) - (drop and 0xFF)
            }
        }
    }

    companion object {
        /** The small picture's width and height, in pixels. */
        const val SIZE = 128
    }
}

/** A list's colour fades across the first rows, independently of the moving header. */
internal fun Modifier.collectionGlow(tint: Color, strength: Float = 0.16f, insetTop: Boolean = false): Modifier = drawWithCache {
    // Inset lists begin below the status bar. Ease in from the page colour
    // there so the tint meets the title without a stripe above the back button.
    val brush = Brush.verticalGradient(
        0f to tint.copy(alpha = if (insetTop) 0f else strength),
        0.12f to tint.copy(alpha = strength),
        0.30f to tint.copy(alpha = strength * 0.76f),
        0.70f to tint.copy(alpha = strength * 0.19f),
        1f to tint.copy(alpha = 0f),
        endY = minOf(510.dp.toPx(), size.height).coerceAtLeast(1f),
    )
    onDrawBehind { drawRect(brush) }
}
