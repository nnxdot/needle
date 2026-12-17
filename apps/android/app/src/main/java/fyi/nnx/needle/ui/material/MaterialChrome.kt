package fyi.nnx.needle.ui

import androidx.compose.foundation.layout.Row
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Style
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.BottomSheetDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SheetState
import androidx.compose.material3.ShortNavigationBar
import androidx.compose.material3.ShortNavigationBarItem
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties

/*
 * The Material style's parts (Style.kt): what the glass parts in Glass.kt, Dock.kt, and Root.kt
 * draw instead when Settings › Appearance › Look › Style is Material. Plain Material 3: solid
 * surfaces of the theme's colour roles, no blur, no edge light, the usual text colours. Covers,
 * the music, and the accent still give the colours (they are the colour scheme).
 */

/**
 * In place of glass ([glass]): a solid tonal surface in the same shape. A control over a cover or
 * a video (the player's round buttons, its pill of tools, the Video chip: `fill` given) is a tonal
 * button of the player's own scheme (the cover's, always dark) with no shadow; a part over a page
 * (a message, the bar of chosen songs, the side bar) is the raised surface (or its `solid`), with
 * a small elevation where it floats.
 */
@Composable
internal fun Modifier.materialSurface(shape: Shape, large: Boolean, shadow: Dp, solid: Color?, fill: Color?): Modifier {
    val scheme = MaterialTheme.colorScheme
    val overPicture = fill != null
    val color = if (overPicture) scheme.secondaryContainer else solid?.takeIf { it.alpha >= 1f } ?: scheme.surfaceContainerHigh
    val depth = if (overPicture || large || shadow <= 0.dp) 0.dp else 3.dp
    return this
        .then(if (depth > 0.dp) Modifier.shadow(depth, shape) else Modifier)
        .clip(shape)
        .background(color)
}

/**
 * In place of [GlassSheet]: Material's own sheet, its usual solid surface, handle, and text
 * colours. As the glass one, its content is held short of the status bar (a taller one scrolls
 * inside), and it comes and goes at once with Reduce motion.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun MaterialSheet(
    onDismissRequest: () -> Unit,
    sheetState: SheetState,
    maxWidth: Dp,
    atOnce: Boolean,
    content: @Composable ColumnScope.() -> Unit,
) {
    val density = LocalDensity.current
    // Opening where its stand-in stood (GlassSheet's `atOnce`): no slide, no fade.
    val opening = sheetOpening(atOnce, sheetState)
    val screen = with(density) { androidx.compose.ui.platform.LocalWindowInfo.current.containerSize.height.toDp() }
    val topBars = with(density) { WindowInsets.safeDrawing.getTop(density).toDp() }
    val footBars = with(density) { WindowInsets.safeDrawing.getBottom(density).toDp() }
    // The screen less the status bar, a small gap, the handle (48 dp), and the foot's bars.
    val tallest = (screen - topBars - 8.dp - 48.dp - footBars).coerceAtLeast(120.dp)
    StillSheetMotion(reduceMotion() || opening, shade = opening) {
        ModalBottomSheet(
            onDismissRequest = onDismissRequest,
            sheetState = sheetState,
            sheetMaxWidth = maxWidth,
            contentWindowInsets = { WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom) },
        ) {
            Column(Modifier.fillMaxWidth().heightIn(max = tallest)) { content() }
        }
    }
}

/** In place of [GlassAlertDialog]: Material's dialog, as it comes. */
@Composable
internal fun MaterialAlertDialog(
    onDismissRequest: () -> Unit,
    confirmButton: @Composable () -> Unit,
    modifier: Modifier,
    dismissButton: (@Composable () -> Unit)?,
    icon: (@Composable () -> Unit)?,
    title: (@Composable () -> Unit)?,
    text: (@Composable () -> Unit)?,
    properties: DialogProperties,
) {
    AlertDialog(
        onDismissRequest = onDismissRequest,
        confirmButton = confirmButton,
        modifier = modifier,
        dismissButton = dismissButton,
        icon = icon,
        title = title,
        text = text,
        properties = properties,
    )
}

/** In place of [GlassMenu]: Material's menu in Needle's soft corners, with no edge light. */
@Composable
internal fun MaterialMenu(
    expanded: Boolean,
    onDismissRequest: () -> Unit,
    modifier: Modifier,
    offset: DpOffset,
    content: @Composable ColumnScope.() -> Unit,
) {
    DropdownMenu(
        expanded = expanded,
        onDismissRequest = onDismissRequest,
        modifier = modifier,
        offset = offset,
        shape = MenuShape,
        content = content,
    )
}

/**
 * In place of [TopEdge]: the status bar's room in the page's colour, which turns to the raised
 * surface once the page has scrolled, as a page's own title bar does in this style (Design.kt
 * Page): Material's scrolled look, no fade and no blur. Nothing on a tablet's sheet (`solid` 0).
 */
@Composable
internal fun MaterialTopEdge(solid: Dp, scrolled: Boolean, modifier: Modifier) {
    if (solid <= 0.dp) return
    val scheme = MaterialTheme.colorScheme
    val color = animateColorAsState(if (scrolled) scheme.surfaceContainer else scheme.background, tween(if (reduceMotion()) 0 else 200), label = "top bar").value
    Box(modifier.fillMaxWidth().height(solid).drawBehind { drawRect(color) })
}

/** The page's title bar once scrolled, in this style: the raised surface (Design.kt Page). */
@Composable
internal fun materialScrolledBar(): Color = MaterialTheme.colorScheme.surfaceContainer

/**
 * The room Root.kt leaves at each side of a phone's bars (its `padding(horizontal = 10.dp)`): the
 * navigation bar runs out through it, to the screen's edges (Adaptive.kt bleed).
 */
private val PhoneFootSide = 10.dp

/**
 * In place of a phone's [Dock]: one solid surface across the foot of the screen, the mini player
 * on it as in the dock (its cover, words, Play and Next, the lyric line and the progress under
 * them), and Material's navigation bar under it (the shorter bar of Material 3 Expressive, as
 * Needle had before 2.0). The bar keeps clear of the system's navigation bar itself.
 */
@OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun MaterialDock(
    tab: Tab,
    choose: (Tab) -> Unit,
    showPlayer: Boolean,
    onOpenPlayer: () -> Unit,
    animated: AnimatedVisibilityScope?,
    modifier: Modifier,
) {
    val foot = MaterialTheme.colorScheme.surfaceContainer
    Column(modifier.fillMaxWidth().bleed(PhoneFootSide).background(foot)) {
        val reduce = reduceMotion()
        AnimatedVisibility(
            showPlayer,
            enter = if (reduce) fadeIn(tween(150)) else fadeIn() + expandVertically(),
            exit = if (reduce) fadeOut(tween(150)) else fadeOut() + shrinkVertically(),
        ) {
            CompositionLocalProvider(LocalAnimated provides (animated ?: this)) {
                // The dock's mini player, its cover as far in from the edge as in the dock.
                Box(Modifier.padding(start = PhoneFootSide, end = PhoneFootSide, top = 4.dp)) {
                    MiniPlayer(onOpen = onOpenPlayer, docked = true)
                }
            }
        }
        ShortNavigationBar(containerColor = foot) {
            Tab.entries.forEach { t ->
                val chosen = t == tab
                ShortNavigationBarItem(
                    selected = chosen,
                    onClick = { choose(t) },
                    // The open tab's icon filled, the others outlined, as on the side bar.
                    icon = { Icon(if (chosen) t.icon else t.outline, contentDescription = null) },
                    label = { Text(t.label, maxLines = 1) },
                )
            }
        }
    }
}

/**
 * In place of a tablet's (and a TV's) [FloatingPlayer]: the same mini player on a solid raised
 * surface in the dock's shape, at most 820 dp wide.
 */
@Composable
internal fun MaterialFloatingPlayer(onOpenPlayer: () -> Unit, modifier: Modifier) {
    Box(modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
        Surface(
            color = MaterialTheme.colorScheme.surfaceContainerHigh,
            shape = DockShape,
            shadowElevation = 3.dp,
            modifier = Modifier.widthIn(max = 820.dp).fillMaxWidth(),
        ) {
            MiniPlayer(onOpen = onOpenPlayer, docked = true)
        }
    }
}

/**
 * Settings › Appearance › Look › Style: Glass or Material, as two small sketches of a page with
 * what changes in the accent: a bar floating over its foot, or a bar across it.
 */
@Composable
internal fun StyleRow(current: String, onChange: (String) -> Unit) {
    SketchRow(
        Icons.Rounded.Style, "Style", if (isTv()) "How bars, sheets, and buttons are drawn" else "Switch the entire interface, including the player",
        listOf(
            Sketch(UiStyle.Glass.id, "Glass") { accent, grey -> StyleSketch(accent, grey, floating = true) },
            Sketch(UiStyle.Material.id, "Material") { accent, grey -> StyleSketch(accent, grey, floating = false) },
        ),
        UiStyle.of(current, tv = isTv()).id,
        onChange,
    )
}

/** A page of grey lines, and at its foot the bar: floating and round, or across it. */
@Composable
private fun StyleSketch(accent: Color, grey: Color, floating: Boolean) {
    Box(Modifier.size(width = 76.dp, height = 52.dp)) {
        Column(Modifier.padding(start = 10.dp, top = 8.dp), verticalArrangement = androidx.compose.foundation.layout.Arrangement.spacedBy(5.dp)) {
            SketchBar(34, 4, grey)
            SketchBar(48, 4, grey)
            SketchBar(40, 4, grey)
        }
        if (!floating && !isTv()) {
            Row(Modifier.align(Alignment.BottomCenter).padding(bottom = 4.dp), horizontalArrangement = androidx.compose.foundation.layout.Arrangement.spacedBy(4.dp)) {
                SketchBar(38, 12, accent)
                Box(Modifier.size(12.dp).clip(fyi.nnx.needle.m3e.CookieShape()).background(accent))
            }
        } else Box(
            Modifier
                .align(Alignment.BottomCenter)
                .padding(horizontal = if (floating) 8.dp else 0.dp, vertical = if (floating) 5.dp else 0.dp)
                .fillMaxWidth()
                .height(if (floating) 10.dp else 11.dp)
                .clip(RoundedCornerShape(if (floating) 5.dp else 0.dp))
                .background(accent),
        )
    }
}
