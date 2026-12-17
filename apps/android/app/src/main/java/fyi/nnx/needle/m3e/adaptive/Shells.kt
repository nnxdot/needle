package fyi.nnx.needle.m3e.adaptive

import fyi.nnx.needle.m3e.pages.DetailHead
import fyi.nnx.needle.m3e.pages.HeadCover
import fyi.nnx.needle.m3e.pages.PlayButtons
import fyi.nnx.needle.m3e.pages.Gap
import androidx.compose.material3.TextButton
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.runtime.key
import androidx.compose.foundation.layout.size
import androidx.compose.ui.text.style.TextAlign
import fyi.nnx.needle.m3e.kit.M3Page
import fyi.nnx.needle.m3e.library.SongRow
import fyi.nnx.needle.m3e.library.RowPlaceholder
import fyi.nnx.needle.m3e.pages.sourceShelves
import fyi.nnx.needle.m3e.pages.AlbumScreen
import fyi.nnx.needle.m3e.home.LocalSourceHome
import fyi.nnx.needle.ui.asSong
import fyi.nnx.needle.ui.playSourceSongs
import fyi.nnx.needle.ui.rememberLoaded
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.absoluteOffset
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistPlay
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.Build
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FileDownload
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.Menu
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.NewReleases
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.SaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.m3e.CoverTheme
import fyi.nnx.needle.m3e.FloatingMiniPlayer
import fyi.nnx.needle.m3e.LoadErrorBar
import fyi.nnx.needle.m3e.LocalHeroScope
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.LocalReduceMotion
import fyi.nnx.needle.m3e.M3Nav
import fyi.nnx.needle.m3e.M3RoutePage
import fyi.nnx.needle.m3e.M3Tab
import fyi.nnx.needle.m3e.NowPlaying
import fyi.nnx.needle.m3e.extras.SelectionBar
import fyi.nnx.needle.m3e.kit.LocalBarRoom
import fyi.nnx.needle.m3e.player.FloatingToolPanel
import fyi.nnx.needle.m3e.player.FullScreens
import fyi.nnx.needle.m3e.player.PlayerPane
import fyi.nnx.needle.m3e.player.PlayerUi
import fyi.nnx.needle.ui.Route

/** A page's key for its kept state: the tab, its place in the tab's pages, and the page. */
internal fun pageKey(tab: M3Tab, index: Int, route: Route) = "${tab.name}/$index/$route"

/** The same page in a split's detail pane (kept apart, so both panes never share a key). */
internal fun detailKey(tab: M3Tab, index: Int, route: Route) = "D/" + pageKey(tab, index, route)

/** Every page key that can show now (the rest of the kept states can go). */
internal fun liveKeys(nav: M3Nav): Set<String> = M3Tab.entries.flatMap { t ->
    (nav.stacks[t] ?: listOf(t.root)).flatMapIndexed { i, r -> listOf(pageKey(t, i, r), detailKey(t, i, r)) }
}.toSet()

/** The places today's tablet side bar reaches, beyond the four tabs: available through the Browse menu. */
private val RailPlaces: List<Triple<String, ImageVector, Route>> = listOf(
    Triple("Songs", Icons.Rounded.MusicNote, Route.Songs),
    Triple("Albums", Icons.Rounded.Album, Route.Albums),
    Triple("Artists", Icons.Rounded.Person, Route.Artists),
    Triple("Playlists", Icons.AutoMirrored.Rounded.PlaylistPlay, Route.Playlists),
    Triple("Folders", Icons.Rounded.Folder, Route.Folder(null)),
    Triple("Favorites", Icons.Rounded.Favorite, Route.Favorites),
    Triple("Recently added", Icons.Rounded.NewReleases, Route.RecentlyAdded),
    Triple("Listening history", Icons.Rounded.History, Route.History),
    Triple("Fix my library", Icons.Rounded.Build, Route.FixLibrary),
    Triple("Import", Icons.Rounded.FileDownload, Route.Import),
    Triple("Settings", Icons.Rounded.Settings, Route.Settings),
)

/** The fixed rail owns navigation. Browse lists secondary destinations in an anchored menu. */
@Composable
internal fun NavRail(nav: M3Nav, modifier: Modifier = Modifier) {
    var browse by remember { mutableStateOf(false) }
    val place = RailPlaces.firstOrNull { it.third == nav.current }?.third
    BoxWithConstraints(modifier.fillMaxHeight().width(80.dp).background(MaterialTheme.colorScheme.surfaceContainerLow).statusBarsPadding().navigationBarsPadding()) {
        val height = maxHeight
        val roomy = height >= 620.dp
        val short = height < 440.dp
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).heightIn(min = height).padding(vertical = if (short) 0.dp else 12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(if (short) 0.dp else 6.dp),
        ) {
            // The rail never opens another navigation rail. Secondary destinations
            // use a small anchored menu and the same navigation stack as the tabs.
            Box {
                IconButton(onClick = { browse = true }) { Icon(Icons.Rounded.Menu, "Browse all destinations", tint = MaterialTheme.colorScheme.onSurface) }
                DropdownMenu(expanded = browse, onDismissRequest = { browse = false }) {
                    RailPlaces.forEach { (label, icon, route) ->
                        DropdownMenuItem(
                            text = { Text(label) }, leadingIcon = { Icon(icon, null) },
                            onClick = { browse = false; if (nav.current != route) nav.open(route) },
                        )
                    }
                }
            }
            val shortcut = (!short && place == Route.Settings) || (roomy && (place == Route.History || place == Route.Favorites))
            M3Tab.entries.forEach { tab ->
                if (short) {
                    if (nav.tab == tab) FilledTonalIconButton(onClick = { nav.choose(tab) }) { Icon(tab.icon, tab.label) }
                    else IconButton(onClick = { nav.choose(tab) }) { Icon(tab.icon, tab.label, tint = MaterialTheme.colorScheme.onSurface) }
                } else NavigationRailItem(
                    selected = nav.tab == tab && !shortcut,
                    onClick = { nav.choose(tab) },
                    icon = { Icon(tab.icon, null) }, label = { Text(tab.label, maxLines = 1) },
                )
            }
            if (roomy) {
                HorizontalDivider(Modifier.width(40.dp).padding(vertical = 8.dp))
                NavigationRailItem(selected = place == Route.Favorites, onClick = { nav.open(Route.Favorites) },
                    icon = { Icon(Icons.Rounded.Favorite, null) }, label = { Text("Favorites", maxLines = 1) })
                NavigationRailItem(selected = place == Route.History, onClick = { nav.open(Route.History) },
                    icon = { Icon(Icons.Rounded.History, null) }, label = { Text("History", maxLines = 1) })
            }
            Spacer(Modifier.weight(1f))
            if (!short) NavigationRailItem(selected = place == Route.Settings, onClick = { nav.open(Route.Settings) },
                icon = { Icon(Icons.Rounded.Settings, null) }, label = { Text("Settings", maxLines = 1) })
        }
    }
}

/**
 * A tablet or a wide window (600 dp and up): the rail, the open page, and the playing song.
 * [pane] (about 1000 dp and up): the player as its own pane at the right, in the song's colours
 * (drawing needle-m3e-wide-1). Narrower: the song floats as a small player at the page's foot.
 */
@Composable
internal fun RailShell(
    nav: M3Nav,
    paneWidth: Dp,
    hasSong: Boolean,
    player: PlayerUi,
    footRoom: MutableState<Dp>,
    pages: @Composable () -> Unit,
) {
    val reduce = LocalReduceMotion.current
    val density = LocalDensity.current
    val room by footRoom
    val pane = paneWidth > 0.dp
    val floating = !pane && hasSong
    Row(Modifier.fillMaxSize()) {
        NavRail(nav)
        Box(Modifier.weight(1f).fillMaxHeight()) {
            Box(Modifier.align(Alignment.TopCenter).widthIn(max = 1180.dp).fillMaxSize()) {
                CompositionLocalProvider(LocalBarRoom provides room, LocalNavRail provides true) { pages() }
            }
            // The page fades out under the small player, as under the phone's bar (polish rule).
            if (floating && !player.open) {
                val foot = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
                Box(
                    Modifier
                        .align(Alignment.BottomCenter)
                        .fillMaxWidth()
                        .height(foot + room + 20.dp)
                        .background(Brush.verticalGradient(0f to Color.Transparent, 0.44f to MaterialTheme.colorScheme.background.copy(alpha = 0.78f), 0.86f to MaterialTheme.colorScheme.background)),
                )
            }
            // The overlay must never contribute to footRoom or the page's width.
            val barBounds = Modifier.align(Alignment.BottomCenter)
                .navigationBarsPadding()
                .padding(horizontal = 16.dp)
                .widthIn(max = 560.dp)
                .fillMaxWidth()
            if (floating && !player.open) {
                FloatingToolPanel(player, nav.current, barBounds.padding(bottom = room + 6.dp))
            }
            Column(
                barBounds
                    .padding(bottom = 12.dp)
                    .onSizeChanged { footRoom.value = with(density) { it.height.toDp() } + 16.dp },
            ) {
                LoadErrorBar()
                SelectionBar()
                if (floating) AnimatedVisibility(
                    !player.open,
                    enter = if (reduce) fadeIn(tween(150)) else fadeIn(tween(200, delayMillis = 120)) + slideInVertically(tween(320, delayMillis = 80)) { it },
                    exit = if (reduce) fadeOut(tween(150)) else fadeOut(tween(160)) + slideOutVertically(tween(260)) { it },
                ) {
                    CompositionLocalProvider(LocalHeroScope provides this) {
                        FloatingMiniPlayer(player::show, player::toggleFloatingTool, Modifier.fillMaxWidth())
                    }
                }
            }
        }
        if (pane && hasSong && player.open) Spacer(Modifier.width(paneWidth))
        if (pane && hasSong && !player.open) CoverTheme(NowPlaying.rememberCover()) {
            PlayerPane(
                onOpenPlayer = player::show,
                modifier = Modifier.width(paneWidth).statusBarsPadding().navigationBarsPadding().padding(top = 12.dp, end = 12.dp, bottom = 12.dp),
            )
        }
    }
}

/** Browse across the fold while idle. With a song, keep both player sizes on the right. */
@Composable
internal fun SplitShell(
    nav: M3Nav,
    fold: Fold,
    hasSong: Boolean,
    player: PlayerUi,
    states: SaveableStateHolder,
    back: BackGesture,
    expandedPlayer: @Composable () -> Unit,
    browse: @Composable (M3Nav) -> Unit,
) {
    val browser = remember(nav, hasSong) { nav.bookBrowser(hasSong) }
    FoldRegions(fold, first = {
        CompositionLocalProvider(LocalNav provides browser, LocalBookLeft provides true) {
            browse(browser)
        }
    }, second = {
        if (hasSong) {
            if (!player.open) CoverTheme(NowPlaying.rememberCover()) {
                PlayerPane(
                    onOpenPlayer = player::show,
                    modifier = Modifier.fillMaxWidth().statusBarsPadding().navigationBarsPadding().padding(12.dp),
                )
            }
            expandedPlayer()
            FullScreens(hasSong)
        } else {
            CompositionLocalProvider(LocalBarRoom provides 0.dp) {
                val detail = nav.fullStack.mapIndexed { i, r -> detailKey(nav.tab, i, r) to r }.drop(1)
                if (detail.isEmpty()) BookStart()
                else PageHost(detail, nav.tab, states, back) { M3RoutePage(it) }
            }
        }
    })
}

/** A real starting point when nothing is queued. Never start playback on a fold. */
@Composable
internal fun BookStart() {
    val load = rememberLoaded { homeShelves(1u) }
    val album = load.value?.let { it.recent.firstOrNull() ?: it.added.firstOrNull() ?: it.mostPlayed.firstOrNull() }
    if (album != null) {
        key(album.key) { AlbumScreen(Route.AlbumPage(album)) }
        return
    }
    val nav = LocalNav.current
    val home = LocalSourceHome.current
    val picks = home.shelves.firstOrNull { (_, shelf) -> shelf.songs.any { it.playable } }
    if (picks != null) {
        val (source, shelf) = picks
        val songs = remember(shelf) { shelf.songs.filter { it.playable }.distinctBy { it.key } }
        val first = songs.first()
        val oneAlbum = first.albumId.isNotEmpty() && first.album.isNotBlank() && songs.all { it.albumId == first.albumId }
        val title = if (oneAlbum) first.album else shelf.title.ifBlank { first.title }
        val art = first.cover.ifBlank { null }
        CoverTheme(art) {
            M3Page("Quick play", onBack = null) { padding ->
                LazyColumn(Modifier.fillMaxSize(), contentPadding = padding) {
                    item {
                        DetailHead(
                            cover = { HeadCover(art, title, it) },
                            title = title,
                            sub = first.artist.takeIf { oneAlbum },
                            facts = source.name,
                            coverSize = 168.dp,
                            buttons = { PlayButtons({ playSourceSongs(songs) }, if (songs.size > 1) ({ playSourceSongs(songs.shuffled()) }) else null) },
                        )
                        Gap(12.dp)
                    }
                    items(songs.size) { index ->
                        val song = songs[index]
                        SongRow(song.asSong(), number = (index + 1).toString(), time = true,
                            subtitle = song.artist.takeUnless { oneAlbum && it == first.artist }) { playSourceSongs(songs, index) }
                    }
                }
            }
        }
    } else if (home.full) {
        M3Page("From your sources") { padding ->
            LazyColumn(Modifier.fillMaxSize(), contentPadding = padding) { sourceShelves(home.shelves) }
        }
    } else if (load.loading || home.loading) {
        Column(Modifier.statusBarsPadding().padding(top = 16.dp)) { repeat(6) { RowPlaceholder() } }
    } else {
        Column(
            Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().padding(24.dp).verticalScroll(rememberScrollState()),
            horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
        ) {
            Icon(Icons.Rounded.MusicNote, null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(48.dp))
            Text("Ready to play", style = MaterialTheme.typography.headlineSmall, modifier = Modifier.padding(vertical = 12.dp))
            Text("Choose a song to see the player here.", textAlign = TextAlign.Center,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
            TextButton(onClick = { nav.open(Route.Plugins) }, modifier = Modifier.padding(top = 12.dp)) { Text("Sources and plugins") }
        }
    }
}

/** Use physical hinge coordinates even when the app's reading direction changes. */
@Composable
internal fun FoldRegions(fold: Fold, first: @Composable () -> Unit, second: @Composable () -> Unit) {
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val before = if (fold.tabletop) Modifier.fillMaxWidth().height(fold.start)
            else Modifier.width(fold.start).fillMaxHeight()
        val after = if (fold.tabletop) Modifier.absoluteOffset(y = fold.end).fillMaxWidth().height((maxHeight - fold.end).coerceAtLeast(0.dp))
            else Modifier.absoluteOffset(x = fold.end).width((maxWidth - fold.end).coerceAtLeast(0.dp)).fillMaxHeight()
        Box(before.align(AbsoluteAlignment.TopLeft).clipToBounds()) {
            first()
            if (!fold.tabletop) Box(Modifier.align(AbsoluteAlignment.CenterRight).width(1.dp).fillMaxHeight()
                .background(MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.55f)))
        }
        Box(after.align(AbsoluteAlignment.TopLeft).clipToBounds()) { second() }
    }
}
