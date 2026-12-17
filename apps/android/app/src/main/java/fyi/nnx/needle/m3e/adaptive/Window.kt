package fyi.nnx.needle.m3e.adaptive

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.window.layout.FoldingFeature
import androidx.window.layout.WindowInfoTracker

/**
 * The fold of a foldable, in dp from the window's top left (Jetpack WindowManager).
 *
 * - [tabletop]: half open with the crease across (it stands like a small laptop): the player puts
 *   the picture above the crease and the controls below (M3E.md "Bigger screens").
 * - otherwise the crease runs down the middle (separating hinge or book posture): list and
 *   detail split at it, never across it.
 *
 * [start] and [end] are the crease's edges along the split: left and right for a crease down the
 * middle, top and bottom for a tabletop. A fold with no width (most foldables, flat) has start = end.
 */
@Immutable
data class Fold(val tabletop: Boolean, val start: Dp, val end: Dp)

/** Home can omit its Settings shortcut when the rail supplies it. */
val LocalNavRail = compositionLocalOf { false }

/** The fold, for the shell and the player (null on a phone, a tablet, or a closed foldable). */
val LocalFold = compositionLocalOf<Fold?> { null }

private tailrec fun Context.activity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.activity()
    else -> null
}

/** Ignore non-separating creases advertised by flat displays. */
@Composable
fun rememberFold(): Fold? {
    val activity = LocalContext.current.activity() ?: return null
    val layouts = remember(activity) { WindowInfoTracker.getOrCreate(activity).windowLayoutInfo(activity) }
    val info by layouts.collectAsState(initial = null)
    val folds = info?.displayFeatures?.filterIsInstance<FoldingFeature>().orEmpty()
    val density = LocalDensity.current
    // A flat, continuous screen can still advertise a crease. Only a physical
    // separation or a bent display needs two independent content regions.
    val separating = folds.filter { it.isSeparating || it.state == FoldingFeature.State.HALF_OPENED }
    val down = separating.firstOrNull { it.orientation == FoldingFeature.Orientation.VERTICAL }
    if (down != null) return with(density) { Fold(tabletop = false, start = down.bounds.left.toDp(), end = down.bounds.right.toDp()) }
    val across = separating.firstOrNull { it.orientation == FoldingFeature.Orientation.HORIZONTAL }
    if (across != null) return with(density) { Fold(tabletop = true, start = across.bounds.top.toDp(), end = across.bounds.bottom.toDp()) }
    return null
}

/**
 * How the shell lays Needle out (M3E.md "Bigger screens", Material's window size classes):
 *
 * - [Phone]: under 600 dp wide: the pages full screen and the morphing bar.
 * - [Rail]: 600 to 1000 dp (a small tablet, a phone on its side, a window): the navigation rail at
 *   the side, one page, the playing song as a small floating player at the page's foot.
 * - [RailPane]: from about 1000 dp: the rail, the page, and the player as its own pane.
 * - [Split]: a separating vertical hinge: list and detail at the crease, the
 *   morphing bar over the list only.
 * - [Tabletop]: a horizontal hinge with room for content above and controls below.
 */
enum class Layout { Phone, Rail, RailPane, Split, Tabletop }

val RailFrom = 600.dp
val PaneFrom = 1000.dp

/** Keep room for the library on smaller tablets, and give larger displays a larger player. */
internal fun playerPaneWidth(width: Dp): Dp = (width * 0.32f).coerceIn(344.dp, 440.dp)

/** Each side of a split must have this much room; a narrower fold keeps one page. */
private val SplitSideMin = 280.dp

fun layoutFor(window: DpSize, fold: Fold?): Layout = when {
    fold != null && fold.end >= fold.start && !fold.tabletop &&
        fold.start >= SplitSideMin && window.width - fold.end >= SplitSideMin -> Layout.Split
    fold != null && fold.end >= fold.start && fold.tabletop &&
        fold.start >= 220.dp && window.height - fold.end >= 200.dp -> Layout.Tabletop
    window.width >= PaneFrom -> Layout.RailPane
    window.width >= RailFrom -> Layout.Rail
    else -> Layout.Phone
}
