package fyi.nnx.needle.m3e.adaptive

import fyi.nnx.needle.m3e.AlbumOrigin
import fyi.nnx.needle.m3e.LocalAlbumOrigin
import fyi.nnx.needle.m3e.LocalAlbumVisible
import fyi.nnx.needle.ui.LocalPagePushed
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.LinearOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.SaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.m3e.LocalReduceMotion
import fyi.nnx.needle.ui.Route
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch

/**
 * Android's back gesture while it is held (predictive back): how far it has come (0 to 1) and
 * from which edge. The shell sets it from its PredictiveBackHandler; the page host draws the
 * page following the thumb, with the page under it already there.
 */
@Stable
class BackGesture {
    var progress by mutableFloatStateOf(0f)
    var fromLeft by mutableStateOf(true)
    /** True from the first move of the thumb until the gesture is let go or cancelled. */
    var active by mutableStateOf(false)
    /** Let go to go back: the page host carries the page on out from where it was. */
    var released by mutableStateOf(false)
}

/** One page in the host: its key (for its kept state), its page, and how it shows. */
@Stable
private class Layer(val key: String, val route: Route, val group: Any, val depth: Int, shown: Float) {
    val shown = Animatable(shown)
    var leaving by mutableStateOf(false)
    var kind by mutableStateOf(Kind.None)
    /** Where the back gesture had brought this page when it was let go. */
    var gestureAt = 0f
    var fromLeft = true
}

private enum class Kind { None, Push, Pop, Fade, Gesture }

/**
 * The pages of one place (a tab, or a split's detail), the top one showing, with quiet motion
 * (rule 9): a page opened slides in a little and fades in; a page left slides out the same way;
 * a change of [group] (another tab) fades through. With Reduce motion everything crossfades.
 *
 * While [back] is active and there is a page under the top one, that page is drawn under it and
 * the top page follows the thumb (moves with it, shrinks a little, rounds its corners); let go,
 * it carries on out and the page under it is already in place, with its scroll. Each page keeps
 * what it had (its scroll) in [states] while it is under another.
 *
 * [entries] are the pages, the first at the bottom: (state key, route).
 */
@Composable
internal fun PageHost(
    entries: List<Pair<String, Route>>,
    group: Any,
    states: SaveableStateHolder,
    back: BackGesture?,
    modifier: Modifier = Modifier,
    page: @Composable (Route) -> Unit,
) {
    val reduce = LocalReduceMotion.current
    val origin = remember(group) { AlbumOrigin() }
    val (topKey, topRoute) = entries.last()
    val layers = remember { mutableStateListOf(Layer(topKey, topRoute, group, entries.size, 1f)) }
    val under = entries.getOrNull(entries.lastIndex - 1)

    // The back gesture: the page under the top one comes in under it, and goes again if the
    // gesture is cancelled.
    if (back != null) {
        val gesturing = back.active && !back.released && under != null
        LaunchedEffect(gesturing, under?.first) {
            if (gesturing && under != null) {
                if (layers.none { it.key == under.first }) layers.add(0, Layer(under.first, under.second, group, entries.size - 1, 1f))
            } else {
                // Cancelled: only the top page stays (a page change cleans up after itself).
                val top = layers.lastOrNull { !it.leaving } ?: return@LaunchedEffect
                if (top.key == topKey) layers.removeAll { it !== top && !it.leaving }
            }
        }
    }

    LaunchedEffect(topKey) {
        // Whatever an interrupted change left goes at once.
        layers.removeAll { it.leaving }
        val current = layers.last()
        if (current.key == topKey) {
            layers.retainAll { it === current }
            return@LaunchedEffect
        }
        val waiting = layers.firstOrNull { it.key == topKey }
        val kind = when {
            reduce -> Kind.Fade
            waiting != null && back?.released == true -> Kind.Gesture
            current.group != group -> Kind.Fade
            entries.size > current.depth -> Kind.Push
            else -> Kind.Pop
        }
        layers.retainAll { it === current || it === waiting }
        current.leaving = true
        current.kind = kind
        if (kind == Kind.Gesture) {
            current.gestureAt = back?.progress ?: 0f
            current.fromLeft = back?.fromLeft ?: true
        }
        val next = waiting ?: Layer(topKey, topRoute, group, entries.size, if (kind == Kind.Pop) 1f else 0f).also {
            if (kind == Kind.Pop) layers.add(0, it) else layers.add(it)
        }
        next.kind = kind
        coroutineScope {
            launch {
                current.shown.animateTo(
                    0f,
                    when (kind) {
                        Kind.Fade -> tween(if (reduce) 150 else 90)
                        Kind.Push -> tween(120)
                        Kind.Gesture -> tween(180, easing = LinearOutSlowInEasing)
                        else -> tween(260, easing = FastOutSlowInEasing)
                    },
                )
            }
            if (next.shown.value < 1f) launch {
                next.shown.animateTo(
                    1f,
                    when (kind) {
                        Kind.Fade -> tween(if (reduce) 150 else 220, delayMillis = if (reduce) 0 else 90)
                        else -> tween(320, easing = FastOutSlowInEasing)
                    },
                )
            }
        }
        layers.remove(current)
        next.kind = Kind.None
    }

    BoxWithConstraints(modifier.fillMaxSize()) {
        val width = constraints.maxWidth.toFloat()
        val corner = with(LocalDensity.current) { 28.dp.toPx() }
        val scrim = MaterialTheme.colorScheme.scrim
        val background = MaterialTheme.colorScheme.background
        // Read the gesture's progress only while drawing, so the pages do not recompose per frame.
        val topNow = layers.lastOrNull { !it.leaving }
        layers.forEach { layer ->
            key(layer.key) {
                val isTop = layer === topNow
                val dimmed = back != null && !isTop && !layer.leaving
                Box(
                    Modifier
                        .fillMaxSize()
                        .graphicsLayer {
                            val v = layer.shown.value
                            var x = 0f
                            var scale = 1f
                            var a = 1f
                            var round = 0f
                            when {
                                layer.leaving && layer.kind == Kind.Gesture -> {
                                    val p = layer.gestureAt
                                    val dir = if (layer.fromLeft) 1f else -1f
                                    x = dir * (p * width * 0.25f + (1f - v) * width * 0.2f)
                                    scale = 1f - 0.1f * p
                                    round = corner * p
                                    a = v
                                }
                                layer.leaving -> when (layer.kind) {
                                    Kind.Pop -> { x = (1f - v) * width / 8f; a = v }
                                    else -> a = v
                                }
                                isTop && back != null && back.active && back.progress > 0f -> {
                                    val p = back.progress
                                    x = (if (back.fromLeft) 1f else -1f) * p * width * 0.25f
                                    scale = 1f - 0.1f * p
                                    round = corner * p
                                }
                                layer.kind == Kind.Push -> { x = (1f - v) * width / 8f; a = v }
                                else -> a = v
                            }
                            translationX = x
                            scaleX = scale
                            scaleY = scale
                            alpha = a
                            if (round > 0f) {
                                shape = RoundedCornerShape(round)
                                clip = true
                            } else clip = false
                        }
                        .then(if (layer === topNow || layer.leaving) Modifier.background(background) else Modifier)
                        .then(
                            if (dimmed) Modifier.drawWithContent {
                                drawContent()
                                val p = back?.progress ?: 0f
                                if (back?.active == true) drawRect(scrim, alpha = 0.18f * (1f - p))
                            } else Modifier,
                        ),
                ) {
                    val pushed = remember(layer) {
                        if (!reduce && layer.kind == Kind.Push) android.os.SystemClock.uptimeMillis() else 0L
                    }
                    val moving = layer.kind == Kind.Push || layer.kind == Kind.Pop
                    CompositionLocalProvider(
                        LocalPagePushed provides pushed,
                        LocalAlbumOrigin provides if (isTop || moving) origin else null,
                        LocalAlbumVisible provides !layer.leaving,
                    ) {
                        states.SaveableStateProvider(layer.key) { page(layer.route) }
                    }
                }
            }
        }
    }
}

/**
 * Follows a predictive back gesture (the shell's PredictiveBackHandler): [progress] while the
 * thumb moves; let go, [done] goes back, and the page host takes over from where it was.
 */
internal suspend fun BackGesture.follow(flow: kotlinx.coroutines.flow.Flow<androidx.activity.BackEventCompat>, done: () -> Unit) {
    try {
        flow.collect { e ->
            released = false
            active = true
            fromLeft = e.swipeEdge == androidx.activity.BackEventCompat.EDGE_LEFT
            progress = e.progress
        }
        released = true
        done()
        // Two frames for the page host to see the change and take the gesture's place.
        androidx.compose.runtime.withFrameNanos { }
        androidx.compose.runtime.withFrameNanos { }
    } finally {
        released = false
        active = false
        progress = 0f
    }
}
