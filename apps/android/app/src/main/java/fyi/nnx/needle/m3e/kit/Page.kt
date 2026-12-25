package fyi.nnx.needle.m3e.kit

import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.derivedStateOf
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material3.TopAppBar
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Construction
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.MediumFlexibleTopAppBar
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.m3e.LocalNav

/**
 * The room a page leaves at its foot for the floating bar (0 where there is none: a tablet's
 * rail). [M3Page] adds it to its content padding; a page drawn without M3Page adds it itself.
 */
val LocalBarRoom = compositionLocalOf { 0.dp }

/** Blend scrolling content into the pinned controls above it without moving the list. */
internal fun Modifier.topEdgeFade(background: Color) = drawWithCache {
    val edge = 12.dp.toPx()
    val fade = Brush.verticalGradient(listOf(background, background.copy(alpha = 0f)), endY = edge)
    onDrawWithContent {
        drawContent()
        drawRect(fade, size = size.copy(height = minOf(edge, size.height)))
    }
}

/**
 * A page: its one title at 30 sp (rule 5), which folds into a small top bar as the page scrolls
 * (Material's flexible top app bar), Back when the page has one under it, and [actions] at the
 * top right. The page's scrolling also folds the morphing bar (the shell watches every page; a
 * page does nothing for it).
 *
 * [content] gets the padding to use as its list's `contentPadding`: under the top bar, and clear
 * of the floating bar and the system bars at the foot. Lay lists out edge to edge with it, so
 * they scroll under the bar and fade out there.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun M3Page(
    title: String,
    modifier: Modifier = Modifier,
    subtitle: String? = null,
    onBack: (() -> Unit)? = LocalNav.current.backOrNull(),
    actions: @Composable RowScope.() -> Unit = {},
    containerColor: Color = MaterialTheme.colorScheme.background,
    compactTitle: (@Composable () -> Unit)? = null,
    hideHeading: Boolean = false,
    scrolledContent: (() -> Boolean)? = null,
    scrolledBarColor: Color = MaterialTheme.colorScheme.surfaceContainer,
    content: @Composable (PaddingValues) -> Unit,
) {
    val singleRow = onBack == null && subtitle == null
    // A detached exitUntilCollapsed connection consumes the first swipe with an unbounded
    // height limit. Let root tabs scroll immediately and condense their pinned title.
    val scroll = if (singleRow) TopAppBarDefaults.pinnedScrollBehavior() else TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    val barRoom = LocalBarRoom.current
    Scaffold(
        modifier.nestedScroll(scroll.nestedScrollConnection),
        containerColor = containerColor,
        topBar = {
            if (hideHeading) return@Scaffold
            if (singleRow) {
                val scrolled by remember(scroll, scrolledContent) { derivedStateOf { scrolledContent?.invoke() ?: (scroll.state.contentOffset < -1f) } }
                val height by animateDpAsState(if (scrolled) 60.dp else 76.dp, label = "header")
                TopAppBar(
                    title = compactTitle ?: {
                        Text(
                            title,
                            style = if (scrolled) MaterialTheme.typography.titleLarge else MaterialTheme.typography.headlineMedium,
                            autoSize = TextAutoSize.StepBased(minFontSize = 16.sp, maxFontSize = if (scrolled) 20.sp else 30.sp),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    },
                    expandedHeight = if (compactTitle != null) 56.dp else height,
                    scrollBehavior = scroll,
                    actions = actions,
                    colors = TopAppBarDefaults.topAppBarColors(
                        containerColor = containerColor,
                        scrolledContainerColor = scrolledBarColor,
                    ),
                )
            } else MediumFlexibleTopAppBar(
                title = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                subtitle = subtitle?.let { { Text(it, maxLines = 1, overflow = TextOverflow.Ellipsis) } },
                navigationIcon = {
                    if (onBack != null) IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, "Back") }
                },
                actions = actions,
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = containerColor,
                    scrolledContainerColor = scrolledBarColor,
                ),
                scrollBehavior = scroll,
            )
        },
    ) { inner ->
        val direction = LocalLayoutDirection.current
        content(
            PaddingValues(
                start = inner.calculateStartPadding(direction),
                end = inner.calculateEndPadding(direction),
                top = inner.calculateTopPadding(),
                bottom = inner.calculateBottomPadding() + barRoom + 16.dp,
            ),
        )
    }
}

/**
 * The stand-in for a page or sheet not built yet: its title, "Not built yet", and the route's
 * name, so a tester knows which one it is. Each later helper replaces these in its own files.
 */
@Composable
fun NotBuiltYet(title: String, route: Any, modifier: Modifier = Modifier) {
    M3Page(title, modifier) { padding ->
        NotBuiltYetBody(route, Modifier.padding(padding))
    }
}

/** The body of [NotBuiltYet], for places that are not a whole page (a sheet, a look, a pane). */
@Composable
fun NotBuiltYetBody(route: Any, modifier: Modifier = Modifier, height: Dp? = null) {
    Column(
        (if (height != null) modifier.height(height) else modifier.fillMaxSize()).verticalScroll(rememberScrollState()).padding(24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Icon(Icons.Rounded.Construction, null, Modifier.size(40.dp), tint = MaterialTheme.colorScheme.primary)
        Spacer(Modifier.height(12.dp))
        Text("Not built yet", style = MaterialTheme.typography.titleLarge, textAlign = TextAlign.Center)
        Spacer(Modifier.height(4.dp))
        Text(route.toString(), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
    }
}
