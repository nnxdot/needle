package fyi.nnx.needle.ui

import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.layout.layout
import androidx.compose.foundation.layout.heightIn

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.indication
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ViewSidebar
import androidx.compose.material.icons.outlined.Album
import androidx.compose.material.icons.outlined.FavoriteBorder
import androidx.compose.material.icons.outlined.Folder
import androidx.compose.material.icons.outlined.Home
import androidx.compose.material.icons.outlined.Radio
import androidx.compose.material.icons.outlined.LibraryMusic
import androidx.compose.material.icons.outlined.MusicNote
import androidx.compose.material.icons.outlined.Person
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.BarChart
import androidx.compose.material.icons.outlined.Build
import androidx.compose.material.icons.outlined.CreateNewFolder
import androidx.compose.material.icons.outlined.Download
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Dns
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import fyi.nnx.needle.NeedleApp
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** The side bar open, as the Mac's and the computer's. */
private val Open = 240.dp

/** The side bar folded to its icons (a TV until the focus moves to it; a narrow tablet). */
private val Folded = 64.dp

/** The side bar's glass corners. */
private val SideBarShape = RoundedCornerShape(20.dp)

/** A row's corners, and its soft highlight's. */
private val RowCorners = RoundedCornerShape(8.dp)

/**
 * The side bar on tablets and TVs, as on the Mac and the computer: the search field at the top;
 * Home, Radio, Songs, Albums, Artists, and Folders; a grey "Collections" label with Favorites,
 * Recently added, and Listening history; a grey "Playlists" label with a + and the playlists
 * with small covers; and the library's tools and Settings at the foot. Small rows, grey
 * icons; the row open has a soft highlight and an amber icon. On a TV it is folded to its
 * icons and opens while the focus is in it; on a narrow tablet the button at its top folds it.
 */
@Composable
fun SideBar(tab: Tab, page: Route, onTab: (Tab) -> Unit, open: (Route) -> Unit, show: (Tab, Route) -> Unit) {
    val tv = isTv()
    val roomy = LocalConfiguration.current.screenWidthDp >= 840
    var chosenOpen by rememberSaveable(roomy) { mutableStateOf(roomy) }
    var focused by remember { mutableStateOf(false) }
    val unfolded = if (tv) focused else chosenOpen
    val reduce = reduceMotion()
    // On a TV it opens with the remote, often: quickly. The words show in the last part of its
    // opening, once there is room for them, and go first as it folds.
    // About 250 ms with no bounce. Reduce motion: the width changes at once, the words fade in
    // (150 ms).
    val width by animateDpAsState(
        if (unfolded) Open else Folded,
        if (reduce) snap() else spring(dampingRatio = 1f, stiffness = Spring.StiffnessMedium),
        label = "side bar",
    )
    val fade by androidx.compose.animation.core.animateFloatAsState(if (unfolded) 1f else 0f, tween(if (reduce) 150 else 0), label = "side bar words")
    val words = if (reduce) fade else ((width - Folded) / (Open - Folded) - 0.6f).div(0.4f).coerceIn(0f, 1f)
    // The room the bar takes beside the page changes ONCE, never at each frame of its motion
    // (each frame laid the whole page out again: the first frames came so late that the bar was
    // folded for nine frames and then open in one, the tester's "no animation"). Opening, the bar
    // grows over the page's left edge and the page takes its new width at the end; folding, the
    // page takes its width at once, under the bar that still covers it, so no empty strip shows.
    // A TV's bar always opens over the page (its room stays folded).
    val room = if (!tv && unfolded && width >= Open - 0.5.dp) Open else Folded
    val playlists by rememberLoaded { playlists() }
    val serverMark = NeedleApp.instance.app.collectAsState().value.serverMark
    val inSettings = page == Route.Settings || page is Route.SettingsPage
    val colors = MaterialTheme.colorScheme
    // A place in the library opens as the Library tab's page; one open already is left be.
    val library: (Route) -> Unit = { r -> if (page != r) show(Tab.Library, r) }

    OverPage(room) {
    Column(
        Modifier
            .fillMaxHeight()
            // Clear of the bars and a camera cut-out on its own side only.
            .windowInsetsPadding(
                androidx.compose.foundation.layout.WindowInsets.systemBars
                    .union(androidx.compose.foundation.layout.WindowInsets.displayCutout)
                    .only(androidx.compose.foundation.layout.WindowInsetsSides.Top + androidx.compose.foundation.layout.WindowInsetsSides.Bottom + androidx.compose.foundation.layout.WindowInsetsSides.Start),
            )
            .width(width)
            .onFocusChanged { focused = it.hasFocus }
            // A pane of glass floating on the window, as the Mac's side bar (Glass.kt): inset a
            // little, round corners, the edge light. Nothing but the window is under it on a
            // tablet, and a TV does not blur so big a pane, so its fill is solid: a shade between
            // the window's colour and the page's.
            .padding(6.dp)
            .glass(SideBarShape, large = true, shadow = 8.dp, solid = colors.surfaceContainerLow)
            .padding(horizontal = 4.dp),
    ) {
        // The search field (folded: its icon), and the fold button on a tablet.
        Row(Modifier.fillMaxWidth().padding(top = 10.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            SearchField(tab == Tab.Search, words, Modifier.weight(1f)) { onTab(Tab.Search) }
            // The fold button grows in with the bar's second half (never in one frame).
            val fold = ((words - 0.5f) * 2f).coerceIn(0f, 1f)
            if (!tv && fold > 0f) {
                Box(Modifier.width(48.dp * fold).clipToBounds().graphicsLayer { alpha = fold }) {
                    SmallButton(Icons.AutoMirrored.Rounded.ViewSidebar, "Fold the side bar") { chosenOpen = false }
                }
            }
        }
        // The open button: an icon (its name for TalkBack only), which shrinks away with the
        // bar's first half: the rows under it glide up, never by a row in one frame.
        val openButton = 1f - (words * 2f).coerceIn(0f, 1f)
        if (!tv && openButton > 0f) {
            Box(Modifier.grow(openButton)) {
                SideRow("Open the side bar", Icons.AutoMirrored.Rounded.ViewSidebar, false, 0f) { chosenOpen = true }
            }
        }
        val list = rememberLazyListState()
        // The Playlists heading reads where the list is cut: while it would be under the list's
        // foot (below it, or in its fade), it stays under the list as its own row, and the list's
        // copy waits; scrolled up into full view, it is the list's again. The list's foot is then
        // above it, so the pinned heading is never faded nor drawn over rows.
        val fadePx = with(androidx.compose.ui.platform.LocalDensity.current) { FadeCut.toPx() }
        val pinPlaylists by remember {
            androidx.compose.runtime.derivedStateOf {
                val info = list.layoutInfo
                val label = info.visibleItemsInfo.firstOrNull { it.key == PlaylistsLabel }
                when {
                    label == null -> info.visibleItemsInfo.isNotEmpty() && info.visibleItemsInfo.last().index < PlaylistsLabelAt
                    else -> list.canScrollForward && label.offset + label.size > info.viewportEndOffset - fadePx
                }
            }
        }
        val pinned = pinPlaylists && words > 0f
        LazyColumn(Modifier.weight(1f).fadeCut(list.canScrollBackward, list.canScrollForward), list) {
            item { SideRow("Home", Icons.Outlined.Home, tab == Tab.Home && page == Route.Home, words) { show(Tab.Home, Route.Home) } }
            // The iPhone's Radio tab: your station and quick mixes.
            item { SideRow("Radio", Icons.Outlined.Radio, page == Route.Radio, words) { library(Route.Radio) } }
            item { SideRow("Songs", Icons.Outlined.MusicNote, page == Route.Songs, words) { library(Route.Songs) } }
            item { SideRow("Albums", Icons.Outlined.Album, page == Route.Albums, words) { library(Route.Albums) } }
            item { SideRow("Artists", Icons.Outlined.Person, page == Route.Artists, words) { library(Route.Artists) } }
            item { SideRow("Folders", Icons.Outlined.Folder, page is Route.Folder, words) { library(Route.Folder(null)) } }
            item { SideLabel("Collections", words) }
            item { SideRow("Favorites", Icons.Outlined.FavoriteBorder, page == Route.Favorites, words) { library(Route.Favorites) } }
            item { SideRow("Recently added", Icons.Outlined.Schedule, page == Route.RecentlyAdded, words) { library(Route.RecentlyAdded) } }
            item { SideRow("Listening history", Icons.Outlined.BarChart, page == Route.History, words) { library(Route.History) } }
            item(key = PlaylistsLabel) {
                Box(Modifier.graphicsLayer { alpha = if (pinned) 0f else 1f }) {
                    SideLabel("Playlists", words) { Ui.sheet.value = Sheet.NewPlaylist(emptyList()) }
                }
            }
            val mine = playlists.orEmpty()
            if (playlists != null && mine.isEmpty() && words > 0f) {
                item {
                    Text(
                        "Make one with the +, or from a song's menu.",
                        style = MaterialTheme.typography.bodySmall,
                        color = colors.onSurfaceVariant,
                        modifier = Modifier.grow(words).padding(start = 10.dp, end = 10.dp, bottom = 6.dp),
                    )
                }
            }
            items(mine, key = { "p" + it.id }) { p ->
                // By its id: a page opened before a rename still has the old name.
                val here = page is Route.Playlist && page.id == p.id
                SideRow(
                    p.name, null, here, words,
                    lead = { PlaylistCover(p, Modifier.size(18.dp), RoundedCornerShape(4.dp)) },
                    // A playlist on a music server, marked as its songs are; always one the server
                    // lets you only read.
                    server = (p.server && serverMark) || p.readOnly,
                    readOnly = p.readOnly,
                ) {
                    if (!here) library(Route.Playlist(p.id, p.name))
                }
            }
        }
        if (pinned) SideLabel("Playlists", words) { Ui.sheet.value = Sheet.NewPlaylist(emptyList()) }
        // The library's tools and Settings, at the foot.
        Column(Modifier.padding(top = 6.dp, bottom = 8.dp)) {
            SideRow("Add music folder", Icons.Outlined.CreateNewFolder, false, words) { show(tab, Route.SettingsPage(SettingsSection.Library)) }
            SideRow("Fix my library", Icons.Outlined.Build, page == Route.FixLibrary, words) { open(Route.FixLibrary) }
            SideRow("Import", Icons.Outlined.Download, page == Route.Import, words) { open(Route.Import) }
            SideRow("Settings", Icons.Outlined.Settings, inSettings, words) { if (page != Route.Settings) open(Route.Settings) }
        }
    }
    }
}

/**
 * On a TV the side bar opens over the page, not beside it: it takes only its folded width, so
 * the page keeps its width while the remote is in the bar. Pushed aside, the page changed its
 * layout (Settings from two columns to one) each time the bar opened or folded, and the row the
 * remote had just moved to was replaced, so its focus fell back to the search field: Settings
 * could not be reached with a remote.
 */
@Composable
private fun OverPage(room: androidx.compose.ui.unit.Dp, bar: @Composable () -> Unit) {
    // The bar in a box of `room`: wider than it, it is drawn over the page beside it (the box
    // sits over the page in Root.kt), and the page is laid out only when `room` changes.
    Box(Modifier.fillMaxHeight().width(room).wrapContentWidth(Alignment.Start, unbounded = true)) { bar() }
}

/** How tall the list's faded edges are. */
private val FadeCut = 28.dp

/** The Playlists heading's key in the side bar's list, and its place there (the rows above it). */
private const val PlaylistsLabel = "playlists-label"
private const val PlaylistsLabelAt = 10

/** The list's edges fade where rows go on past them, so a row cut in half looks soft (a short TV). */
private fun Modifier.fadeCut(above: Boolean, below: Boolean): Modifier = this
    .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
    .drawWithContent {
        drawContent()
        val fade = FadeCut.toPx()
        if (above) {
            drawRect(Brush.verticalGradient(0f to Color.Transparent, 1f to Color.Black, endY = fade), size = Size(size.width, fade), blendMode = BlendMode.DstIn)
        }
        if (below) {
            val top = size.height - fade
            drawRect(
                Brush.verticalGradient(0f to Color.Black, 1f to Color.Transparent, startY = top, endY = size.height),
                topLeft = Offset(0f, top),
                size = Size(size.width, fade),
                blendMode = BlendMode.DstIn,
            )
        }
    }

/** A tab's icon while another tab is open: outlined, as on the dock. */
internal val Tab.outline: ImageVector
    get() = when (this) {
        Tab.Home -> Icons.Outlined.Home
        Tab.Library -> Icons.Outlined.LibraryMusic
        Tab.Search -> Icons.Outlined.Search
    }

/** The search field at the top: a rounded box saying "Search"; it opens the Search page. */
@Composable
private fun SearchField(here: Boolean, words: Float, modifier: Modifier, onClick: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    val interaction = remember { MutableInteractionSource() }
    // A 36 dp field, in a 48 dp place to touch.
    Box(
        modifier
            .height(48.dp)
            .selectable(here, interactionSource = interaction, indication = null, role = androidx.compose.ui.semantics.Role.Button, onClick = onClick)
            .semantics { contentDescription = "Search" },
        contentAlignment = Alignment.CenterStart,
    ) {
    Row(
        Modifier
            .fillMaxWidth()
            .height(36.dp)
            .softRing(interaction, 10.dp)
            .clip(RoundedCornerShape(10.dp))
            .background(colors.onSurface.copy(alpha = if (here) 0.12f else 0.07f))
            .indication(interaction, ripple())
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(Icons.Outlined.Search, contentDescription = null, tint = if (here) colors.primary else colors.onSurfaceVariant, modifier = Modifier.size(18.dp))
        if (words > 0f) {
            Text(
                "Search",
                fontSize = 14.sp,
                color = colors.onSurfaceVariant,
                maxLines = 1,
                softWrap = false,
                modifier = Modifier.padding(start = 10.dp).graphicsLayer { alpha = words },
            )
        }
    }
    }
}

/** A small icon button beside the search field. */
@Composable
private fun SmallButton(icon: ImageVector, label: String, touch: androidx.compose.ui.unit.Dp = 48.dp, onClick: () -> Unit) {
    val interaction = remember { MutableInteractionSource() }
    // A 36 dp button, in a 48 dp place to touch (where its row has the room).
    Box(
        Modifier
            .size(touch)
            .selectable(false, interactionSource = interaction, indication = null, role = androidx.compose.ui.semantics.Role.Button, onClick = onClick)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier.size(36.dp).softRing(interaction, 8.dp).clip(RowCorners).indication(interaction, ripple()),
            contentAlignment = Alignment.Center,
        ) { Icon(icon, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(18.dp)) }
    }
}

/**
 * One row of the side bar: a small grey icon (or a playlist's cover) and the name; the row open
 * takes a soft highlight and an amber icon. Folded, the icon alone, named for TalkBack.
 */
@Composable
private fun SideRow(
    label: String,
    icon: ImageVector?,
    selected: Boolean,
    words: Float,
    lead: (@Composable () -> Unit)? = null,
    server: Boolean = false,
    readOnly: Boolean = false,
    onClick: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val fill by animateColorAsState(if (selected) colors.onSurface.copy(alpha = 0.08f) else Color.Transparent, tween(160), label = "side row")
    val interaction = remember { MutableInteractionSource() }
    Row(
        Modifier
            .padding(vertical = 1.dp)
            .fillMaxWidth()
            // Taller with large text, so its words are never cut.
            .heightIn(min = 34.dp)
            .softRing(interaction, 8.dp)
            .clip(RowCorners)
            .background(fill)
            // TalkBack says which one is open.
            .selectable(selected, interactionSource = interaction, indication = ripple(), role = androidx.compose.ui.semantics.Role.Tab, onClick = onClick)
            .then(if (words < 0.5f) Modifier.semantics { contentDescription = label } else Modifier)
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(20.dp), contentAlignment = Alignment.Center) {
            if (lead != null) lead() else if (icon != null) {
                Icon(icon, contentDescription = null, tint = if (selected) colors.primary else colors.onSurfaceVariant, modifier = Modifier.size(18.dp))
            }
        }
        if (words > 0f) {
            Text(
                label,
                fontSize = 14.sp,
                fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                color = colors.onSurface,
                maxLines = 1,
                softWrap = false,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f).padding(start = 12.dp).graphicsLayer { alpha = words },
            )
            if (server) {
                Icon(
                    Icons.Rounded.Dns,
                    contentDescription = if (readOnly) "Read-only on the server" else "On your music server",
                    tint = colors.onSurfaceVariant,
                    modifier = Modifier.padding(start = 6.dp).size(14.dp).graphicsLayer { alpha = words },
                )
            }
        }
    }
}

/** A small grey label over a part of the side bar, with a + where something can be added. */
@Composable
private fun SideLabel(title: String, words: Float, onAdd: (() -> Unit)? = null) {
    // Folded, a 14 dp gap; open, the label's 44 dp: its room grows with the words (no jump).
    Box(Modifier.fillMaxWidth().height(14.dp + 30.dp * words).clipToBounds()) {
    if (words > 0f) Row(
        Modifier.fillMaxWidth().padding(start = 12.dp, top = 14.dp, bottom = 2.dp).height(28.dp).graphicsLayer { alpha = words },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            title,
            fontSize = 12.sp,
            fontWeight = FontWeight.Medium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1,
            softWrap = false,
            modifier = Modifier.weight(1f).semantics { heading() },
        )
        // In a short label row: no taller than the row.
        if (onAdd != null) SmallButton(Icons.Rounded.Add, "New playlist", touch = 36.dp, onClick = onAdd)
    }
    }
}

/** A remote's focus: a ring in the text colour inside the row, on the soft highlight's corners. */
private fun Modifier.softRing(interaction: androidx.compose.foundation.interaction.InteractionSource, corner: androidx.compose.ui.unit.Dp): Modifier = composed {
    val focused by interaction.collectIsFocusedAsState()
    val ring = MaterialTheme.colorScheme.onSurface
    drawWithContent {
        drawContent()
        if (!focused) return@drawWithContent
        val w = 2.dp.toPx()
        drawRoundRect(ring, Offset(w / 2, w / 2), Size(size.width - w, size.height - w), CornerRadius(corner.toPx()), style = Stroke(w))
    }
}

/** Grows with `f` (0 to 1): laid out at that share of its height, clipped, and faded with it. */
private fun Modifier.grow(f: Float): Modifier = this
    .clipToBounds()
    .layout { measurable, constraints ->
        val placeable = measurable.measure(constraints.copy(minHeight = 0))
        layout(placeable.width, (placeable.height * f.coerceIn(0f, 1f)).toInt()) { placeable.place(0, 0) }
    }
    .graphicsLayer { alpha = f.coerceIn(0f, 1f) }
