package fyi.nnx.needle.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionLayout
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.tween
import kotlinx.coroutines.flow.first
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import kotlinx.coroutines.launch
import androidx.compose.foundation.clickable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.foundation.focusGroup
import androidx.compose.ui.zIndex
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.focusRestorer
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.key.key
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import dev.chrisbanes.haze.hazeSource
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Album

/** A page inside a tab. */
sealed interface Route {
    data object Home : Route
    data object Library : Route
    data object Search : Route
    data object Settings : Route
    data object Playlists : Route
    data object Artists : Route
    data object Albums : Route
    data object Songs : Route
    data object Genres : Route
    data class AlbumPage(val album: Album) : Route
    /** The album a song is on, found when the page opens. */
    data class AlbumOf(val title: String, val songId: String) : Route
    data class Artist(val name: String) : Route
    data class Playlist(val id: String, val name: String) : Route
    /**
     * A catalogue source's album, artist, or playlist (Apple Music, a plugin), in the app's own
     * album, artist, and playlist pages. What its tile said fills the header while it comes.
     */
    data class SourceAlbum(val source: String, val id: String, val title: String, val artist: String = "", val cover: String = "", val year: Long = 0) : Route
    data class SourceArtist(val source: String, val id: String, val name: String, val cover: String = "") : Route
    data class SourcePlaylist(val source: String, val id: String, val title: String, val cover: String = "") : Route
    data class Genre(val name: String) : Route
    /** The songs a rule finds (Fix my library's cards: songs with no genre, …). */
    data class Rule(val title: String, val query: String) : Route
    /** One section of Settings. */
    data class SettingsPage(val section: SettingsSection) : Route
    data object Favorites : Route
    data object RecentlyAdded : Route
    data object History : Route
    data object Radio : Route
    /** A music folder or a folder in one; `null` lists the music folders. */
    data class Folder(val path: String?) : Route
    data object Alarm : Route
    data object Numbers : Route
    data object MoodMap : Route
    data object Crate : Route
    data object Plugins : Route
    data class Plugin(val id: String) : Route
    data object Connect : Route
    data object Sync : Route
    data object WhatsNew : Route
    /** Timing a song's lyrics by tapping along. */
    data class Timing(val songId: String) : Route
    /** Privacy or Help, in the app. */
    data class Document(val doc: Doc) : Route
    data object FixLibrary : Route
    data object Import : Route
    /** A theme of your own; `null` makes a new one. */
    data class ThemeEditor(val id: String?) : Route
}

enum class Tab(val label: String, val icon: ImageVector, val root: Route) {
    Home("Home", Icons.Rounded.Home, Route.Home),
    Library("Library", Icons.Rounded.LibraryMusic, Route.Library),
    Search("Search", Icons.Rounded.Search, Route.Search),
}

@OptIn(ExperimentalSharedTransitionApi::class, androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class, androidx.compose.foundation.layout.ExperimentalLayoutApi::class)
@Composable
fun NeedleRoot(showAppearance: Boolean = false) {
    var tab by rememberSaveable { mutableStateOf(Tab.Home) }
    // Each tab keeps its own pages, as in Apple Music; kept too when Android stops Needle in the
    // background and starts it again (StacksSaver).
    val stacks = rememberSaveable(saver = StacksSaver) {
        mutableStateMapOf<Tab, List<Route>>().apply {
            if (showAppearance) this[Tab.Home] = listOf(Tab.Home.root, Route.Settings, Route.SettingsPage(SettingsSection.Appearance))
        }
    }
    // The pages the side bar put in a tab (by their key). Each sits on its tab's first page, in
    // every layout: with the side bar it is the tab's place (no Back on it, shown at once);
    // with a phone's tabs it is a page with a way back. So when the side bar comes or goes (a
    // foldable opened or closed), the page is the same page: nothing is made again, nothing jumps.
    var sidePlaces by rememberSaveable { mutableStateOf(listOf<String>()) }
    val isSide: (Tab, List<Route>) -> Boolean = { t, pages -> pages.size == 2 && pageKey(t, 1, pages[1]) in sidePlaces }
    var playerOpen by rememberSaveable { mutableStateOf(false) }
    // The player was thrown down and is already off the screen: it goes without its own slide.
    var playerThrown by remember { mutableStateOf(false) }
    // Only whether a song is there, and its cover: the whole playback changes five times a
    // second as it plays, and would redraw every page with it.
    val currentSongState = NeedleApp.instance.currentSong.collectAsState()
    val songNow by remember { androidx.compose.runtime.derivedStateOf { currentSongState.value != null } }
    // A new list of songs has no song for a moment, until its first plays: the mini player and
    // the room the pages leave for it stay meanwhile, or the dock would shrink and the page
    // under it jump. Gone only once nothing plays for a while.
    var hasSong by remember { mutableStateOf(songNow) }
    LaunchedEffect(songNow) {
        if (!songNow) kotlinx.coroutines.delay(1500)
        hasSong = songNow
    }
    val playingArt by remember { androidx.compose.runtime.derivedStateOf { currentSongState.value?.shownCover } }
    val reduce = reduceMotion()
    // The Material style: nothing blurs, so nothing is captured for it (material/Style.kt).
    val material = materialStyle()
    // A foldable half closed (Fold.kt): held as a book, the library at the left of the crease
    // and the player at its right; standing as a laptop (tabletop), the pages above the crease
    // and the bar of controls below it. Flat or closed, the screen is used whole, by its width.
    val hinge = rememberHinge()
    val density = LocalDensity.current
    var window by remember { mutableStateOf(androidx.compose.ui.unit.DpSize.Zero) }
    val book = hinge != null && !hinge.tabletop && hasSong && window.width > hinge.right
    val tabletop = hinge != null && hinge.tabletop && window.height > hinge.bottom
    // The library's half, when held as a book: laid out by its own width.
    val config = androidx.compose.ui.platform.LocalConfiguration.current
    val left = remember(config, book, hinge?.left) {
        if (book && hinge != null) android.content.res.Configuration(config).apply { screenWidthDp = hinge.left.value.toInt() } else config
    }
    // The same list each time while the tab has only its first page, so what takes `open`
    // is not redrawn for nothing.
    val rootStack = remember(tab) { listOf(tab.root) }
    val stack = stacks[tab] ?: rootStack
    // When each page was opened from another (by its key in the stack): only a page just opened
    // brings its rows in one after another (Motion.kt entrance), not one switched or gone back to.
    val pushed = remember { HashMap<String, Long>() }
    // A second tap while the page slides in (or OK pressed twice) does not open it twice.
    val open: (Route) -> Unit = {
        if (stack.lastOrNull() != it) {
            // A page opened from a tab's first page is a page as any other, not the side bar's place.
            if (stack.size == 1) sidePlaces = sidePlaces.filterNot { key -> key.startsWith(tab.name + "/") }
            pushed[pageKey(tab, stack.size, it)] = android.os.SystemClock.uptimeMillis()
            stacks[tab] = stack + it
        }
    }
    val snackbar = remember { SnackbarHostState() }
    // What the floating glass blurs (Dock.kt).
    val haze = dev.chrisbanes.haze.rememberHazeState()
    // How tall the mini player, the tabs, and the bar of chosen songs are together, so
    // messages show above them instead of over them.
    var barHeight by remember { mutableStateOf(0) }
    // The room the pages leave for those bars: their tallest while they hold the same things, so
    // a line that comes and goes in the mini player (the lyrics of a new song) does not move a
    // page scrolled to its foot. It follows them again when what they hold changes.
    var footRoom by remember { mutableStateOf(0) }
    var footHolds by remember { mutableStateOf<Any?>(null) }
    // Tablets and unfolded phones get a side bar of tabs, playlists, and albums (SideBar.kt).
    val wide = hasSideBar() && !book
    // What each page in a tab's stack had (its scroll, its filter, its search words) is kept
    // while the page is under another, so Back finds it as it was; dropped once the page is.
    val pageStates = androidx.compose.runtime.saveable.rememberSaveableStateHolder()
    val kept = remember { HashSet<String>() }
    // Which pages have scrolled from their top (by their key in the stack), for the soft edge at
    // the top (Glass.kt TopEdge): it blurs only once there is something under it. Told by the
    // lists' own scrolling, seen on its way up (see pageScroll).
    val scrolledPages = remember { mutableStateMapOf<String, Boolean>() }
    val shownKey = pageKey(tab, stack.lastIndex, stack.last())
    val pageScroll = remember(shownKey) { topWatch { scrolledPages[shownKey] = it } }
    androidx.compose.runtime.SideEffect {
        val live = Tab.entries.flatMap { t -> (stacks[t] ?: listOf(t.root)).mapIndexed { i, r -> pageKey(t, i, r) } }.toSet()
        (kept - live).forEach { pageStates.removeState(it); scrolledPages.remove(it) }
        pushed.keys.retainAll(live)
        kept.clear()
        kept += live
    }
    // A place chosen in a tablet's side bar: the tab's place, on the tab's first page (see sidePlaces).
    val show: (Tab, Route) -> Unit = { t, r ->
        sidePlaces = sidePlaces.filterNot { it.startsWith(t.name + "/") } + if (r == t.root) emptyList() else listOf(pageKey(t, 1, r))
        stacks[t] = if (r == t.root) listOf(r) else listOf(t.root, r)
        tab = t
    }
    val chooseTab: (Tab) -> Unit = { t ->
        // Tapping the open tab again goes back to its first page.
        if (t == tab) stacks[t] = listOf(t.root) else tab = t
    }
    // Pages kept from before 2.0.7, when the side bar put a page alone in its tab: each gets its
    // tab's first page under it, once.
    LaunchedEffect(Unit) {
        Tab.entries.forEach { t ->
            val pages = stacks[t] ?: return@forEach
            if (pages.firstOrNull() != t.root) {
                if (pages.size == 1) sidePlaces = sidePlaces + pageKey(t, 1, pages[0])
                stacks[t] = listOf(t.root) + pages
            }
        }
    }

    LaunchedEffect(playerOpen) { if (playerOpen) playerThrown = false }
    LaunchedEffect(Unit) { Ui.showPlayer.collect { if (hasSong) playerOpen = true } }
    LaunchedEffect(Unit) {
        Ui.welcomeDestination?.let { route ->
            Ui.welcomeDestination = null
            open(route)
        }
        Ui.openRoute.collect { open(it) }
    }
    // A change that went to a copy of a playlist: its page, where it shows, becomes the copy's.
    LaunchedEffect(Unit) {
        Ui.toCopy.collect { (from, copy) ->
            val pages = stacks[tab] ?: return@collect
            val top = pages.last()
            if (top is Route.Playlist && top.id == from) {
                // The side bar's place stays the side bar's place when it becomes the copy.
                if (isSide(tab, pages)) sidePlaces = sidePlaces.filterNot { it.startsWith(tab.name + "/") } + pageKey(tab, 1, copy)
                stacks[tab] = pages.dropLast(1) + copy
            }
        }
    }
    LaunchedEffect(Unit) {
        Ui.leavePlaylist.collect { id ->
            val pages = stacks[tab] ?: return@collect
            val top = pages.last()
            if (top is Route.Playlist && top.id == id) stacks[tab] = pages.dropLast(1).ifEmpty { listOf(tab.root) }
        }
    }
    LaunchedEffect(Unit) {
        NeedleApp.instance.openPlayer.collect {
            if (NeedleApp.instance.app.value.openPlayerOnPlay) playerOpen = true
        }
    }
    // Nothing playing (the computer went, or Needle came back without its song): the player is
    // shut, so Back is not spent on it, and it does not open by itself with the next song.
    LaunchedEffect(hasSong) { if (!hasSong) playerOpen = false }
    // `playerOpen` is one fact: the listener wants the player. A change of the fold's posture or
    // of the screen never writes it (unfolded through the book posture, the player closed: the
    // testers' Galaxy Z Fold7). Held as a book, the player is the fixed pane at the right whatever
    // it holds; `playerOver` is the player as a sheet over the pages (every other layout).
    val playerOver = playerOpen && !book
    // Back first stops choosing songs, when some are chosen.
    val choosing by Selection.songs.collectAsState()
    // What the bars at the foot hold, for their room (see footRoom).
    val holds = listOf(hasSong, playerOver, choosing.isNotEmpty(), wide, book)
    // Not while the player covers the bar of chosen songs: Back closes the player first.
    BackHandler(enabled = choosing.isNotEmpty() && !playerOver) { Selection.clear() }
    // Held as a book, Back goes to the library's pages: the pane stays.
    BackHandler(enabled = playerOver) { playerOpen = false }
    // The pages: Android's predictive back. The back swipe shows the page behind sliding in as the
    // finger moves (the same motion as Back, held at the swipe's place), and goes there on release;
    // let go early, it slides back. Back pressed (a remote, a key) plays it whole.
    val pageTarget = tab to stack
    val pageMotion = remember { androidx.compose.animation.core.SeekableTransitionState(pageTarget) }
    val backScope = androidx.compose.runtime.rememberCoroutineScope()
    var swiping by remember { mutableStateOf(false) }
    LaunchedEffect(pageTarget) { if (!swiping) pageMotion.animateTo(pageTarget) }
    // A cancelled swipe settling back (see below): stopped if a new swipe catches the page.
    val settling = remember { arrayOfNulls<kotlinx.coroutines.Job>(1) }
    androidx.activity.compose.PredictiveBackHandler(enabled = !playerOver && choosing.isEmpty() && stack.size > 1 && !(wide && isSide(tab, stack))) { progress ->
        val from = tab to stack
        val behind = tab to stack.dropLast(1)
        // A new swipe while the last one settles back: that settle stops, and this swipe leads.
        settling[0]?.cancel()
        var at = 0f
        try {
            swiping = true
            progress.collect { event ->
                at = event.progress.coerceIn(0f, 1f)
                pageMotion.seekTo(at, behind)
            }
            swiping = false
            // The page behind is the page now: the effect above plays the rest of the motion.
            stacks[tab] = behind.second
        } catch (e: kotlin.coroutines.cancellation.CancellationException) {
            // Let go before it went (or moved back to the edge): the same slide runs back to where
            // it began, from where the finger left it, and only then is the page at rest. Asking
            // the transition for the page it started on made a step from the page to itself,
            // which has no motion: the page snapped and jittered instead of settling (FIXES-2.1.2
            // item 8).
            // Stopped by a new swipe, it leaves `swiping` to that swipe.
            settling[0] = backScope.launch {
                if (at > 0f) {
                    // No bounce: the page is put back, not thrown.
                    val back = androidx.compose.animation.core.Animatable(at)
                    val follow = launch { androidx.compose.runtime.snapshotFlow { back.value }.collect { pageMotion.seekTo(it, behind) } }
                    back.animateTo(0f, androidx.compose.animation.core.spring(dampingRatio = 1f, stiffness = 700f, visibilityThreshold = 0.001f))
                    follow.cancel()
                }
                pageMotion.snapTo(from)
                swiping = false
            }
            throw e
        }
    }

    val app by NeedleApp.instance.app.collectAsState()
    // The welcome guide, the first time Needle opens with no music yet.
    val songsLoad = rememberLoaded { songCount() }
    val songs by songsLoad
    val again by Ui.welcome.collectAsState()
    // Once begun, it stays until it is finished: the songs the first folder brings in would
    // otherwise close it before its last step.
    var guiding by rememberSaveable { mutableStateOf(false) }
    if (!app.welcomed && songs == 0u) guiding = true
    val welcoming = again || (guiding && !app.welcomed)
    // With a remote (TvFocus.kt): the player and the guide hold the focus while they cover the
    // app. A page opened from the page takes the focus, and so does the page under the player
    // or the guide when it closes; otherwise Android would give it to the side bar's first
    // button when what had it goes.
    // The year story over everything takes the remote's focus while it is open.
    val storyOpen = YearStoryUi.request.collectAsState().value != null
    val covered = welcoming || (playerOver && hasSong) || storyOpen
    val keys = usingKeys()
    val focus = androidx.compose.ui.platform.LocalFocusManager.current
    val pageFocus = remember { androidx.compose.ui.focus.FocusRequester() }
    var inPage by remember { mutableStateOf(false) }
    var toPage by remember { androidx.compose.runtime.mutableIntStateOf(0) }
    // When a key was last pressed: the page losing the focus with no key pressed is what had
    // it going (a filter changing the page), not the remote moving on.
    var lastKey by remember { androidx.compose.runtime.mutableLongStateOf(0L) }
    LaunchedEffect(tab, stack.last()) { if (inPage) toPage++ }
    LaunchedEffect(covered) { if (!covered) toPage++ }
    val shownPages by androidx.compose.runtime.rememberUpdatedState(pageTarget)
    LaunchedEffect(toPage, keys, covered) {
        if (!keys || covered) return@LaunchedEffect
        // Once the page has come in, so the focus lands on the new page, not the old: as soon as
        // it is there, not after a fixed wait a quick press could beat.
        androidx.compose.runtime.snapshotFlow { pageMotion.currentState == shownPages && pageMotion.targetState == shownPages }.first { it }
        // A page can take a moment to load its first buttons, the first time most.
        repeat(60) {
            // Something in the page has it already (its Play): asking the page again would
            // move it back to the page's first button.
            if (inPage) return@LaunchedEffect
            if (runCatching { pageFocus.requestFocus() }.getOrDefault(false)) return@LaunchedEffect
            kotlinx.coroutines.delay(50)
        }
    }
    // Settings › Appearance › Colours from the music: every page in the song's colours.
    CoverTheme(if (app.ambientColors) playingArt else null) {
    // Where a page's flying cover may be drawn: the pages, not the side bar or the dock (Motion.kt).
    val coverClip = remember { CoverClip() }
    SharedTransitionLayout(Modifier.fillMaxSize()) {
        CompositionLocalProvider(LocalShared provides this, LocalHinge provides hinge) {
            Box(
                Modifier
                    .fillMaxSize()
                    .onGloballyPositioned { coverClip.layout = it }
                    .onSizeChanged {
                        window = with(density) { androidx.compose.ui.unit.DpSize(it.width.toDp(), it.height.toDp()) }
                        RootSize.changed()
                    }
                    .onPreviewKeyEvent { lastKey = android.os.SystemClock.uptimeMillis(); false }
                    // A remote's up or down held goes faster the longer it is held (a long
                    // playlist), as only what nothing below used for itself (a slider's arrows).
                    .onKeyEvent { event ->
                        val direction = when (event.key) {
                            androidx.compose.ui.input.key.Key.DirectionDown -> androidx.compose.ui.focus.FocusDirection.Down
                            androidx.compose.ui.input.key.Key.DirectionUp -> androidx.compose.ui.focus.FocusDirection.Up
                            else -> return@onKeyEvent false
                        }
                        val held = event.nativeKeyEvent.repeatCount
                        if (!keys || event.type != androidx.compose.ui.input.key.KeyEventType.KeyDown || held < HeldFrom) return@onKeyEvent false
                        repeat(if (held < HeldFaster) 3 else 8) { focus.moveFocus(direction) }
                        true
                    },
            ) {
                CompositionLocalProvider(androidx.compose.ui.platform.LocalConfiguration provides left) {
                // The keyboard takes room from the pages, so a text box low on a page shows above it.
                // On a tablet the side bar sits on the window, a shade darker, and the pages on a
                // sheet beside it with one round corner, as the Mac's and the computer's.
                Row(
                    Modifier
                        .fillMaxSize()
                        // Held as a book: the library stops at the crease.
                        .then(if (book && hinge != null) Modifier.padding(end = (window.width - hinge.left).coerceAtLeast(0.dp)) else Modifier)
                        .imePadding()
                        .focusCovered(covered)
                        .background(if (wide) MaterialTheme.colorScheme.surfaceContainerLowest else MaterialTheme.colorScheme.background),
                ) {
                if (wide) {
                    // Standing as a laptop, the side bar stays above the crease, as the pages do.
                    // Drawn over the page: on a TV the bar opens over it (SideBar.kt).
                    Box((if (tabletop && hinge != null) Modifier.padding(bottom = (window.height - hinge.top).coerceAtLeast(0.dp)) else Modifier).zIndex(1f)) {
                        SideBar(tab, stack.last(), chooseTab, open, show)
                    }
                }
                // Pages lay out by the room they have (see Adaptive.kt).
                androidx.compose.foundation.layout.BoxWithConstraints(Modifier.weight(1f).then(if (wide) Modifier.pane() else Modifier).onGloballyPositioned { coverClip.pages = it }.focusRequester(pageFocus).onFocusChanged {
                    if (inPage && !it.hasFocus && android.os.SystemClock.uptimeMillis() - lastKey > 250) toPage++
                    inPage = it.hasFocus
                }.focusRestorer().focusGroup()) {
                CompositionLocalProvider(LocalPageWidth provides maxWidth) {
                // The room the dock takes at the foot, with a little to spare, for the pages' lists.
                // Standing as a laptop, the bar sits below the crease, not over the pages.
                val dockRoom = if (tabletop) 16.dp else with(LocalDensity.current) { footRoom.toDp() } + 12.dp
                val aboveCrease = if (tabletop && hinge != null) Modifier.padding(bottom = (window.height - hinge.top).coerceAtLeast(0.dp)) else Modifier
                // The pages run on under the floating dock (or a tablet's floating player); what
                // floats blurs them (Dock.kt).
                Scaffold(
                    containerColor = MaterialTheme.colorScheme.background,
                    // The top is left to each page: most keep clear of the status bar, and the
                    // album, artist, and playlist pages run their colour up under it. The foot is
                    // left to the dock, which floats over the page.
                    contentWindowInsets = androidx.compose.material3.ScaffoldDefaults.contentWindowInsets.only(
                        androidx.compose.foundation.layout.WindowInsetsSides.Horizontal,
                    ),
                    modifier = Modifier.then(aboveCrease).then(if (wide) Modifier.paneSheet() else Modifier).nestedScroll(pageScroll).then(if (material) Modifier else Modifier.hazeSource(haze)),
                ) { padding ->
                    androidx.compose.animation.core.rememberTransition(pageMotion, label = "page").AnimatedContent(
                        transitionSpec = {
                            val (fromTab, from) = initialState
                            val (toTab, to) = targetState
                            when {
                                reduce -> fadeIn(tween(120)) togetherWith fadeOut(tween(120))
                                // A place in the side bar shows at once, as another tab does.
                                wide && fromTab == toTab && from.size <= 2 && to.size <= 2 && (isSide(toTab, to) || isSide(fromTab, from)) ->
                                    androidx.compose.animation.EnterTransition.None togetherWith androidx.compose.animation.ExitTransition.None
                                // A back swipe: the page slides off to the right, solid, over the
                                // page behind, which comes in from a little to the left.
                                // Linear, so the page stays under the thumb all the way.
                                swiping && fromTab == toTab && to.size < from.size ->
                                    ((slideInHorizontally(tween(300, easing = LinearEasing)) { -it / 10 } + fadeIn(tween(300, easing = LinearEasing))) togetherWith
                                        slideOutHorizontally(tween(300, easing = LinearEasing)) { it }).apply { targetContentZIndex = -1f }
                                // Deeper pages slide in from the side, as Android's shared axis.
                                fromTab == toTab && to.size > from.size ->
                                    (slideInHorizontally(tween(300)) { it / 5 } + fadeIn(tween(250))) togetherWith
                                        (slideOutHorizontally(tween(300)) { -it / 10 } + fadeOut(tween(200)))
                                fromTab == toTab && to.size < from.size ->
                                    (slideInHorizontally(tween(300)) { -it / 10 } + fadeIn(tween(250))) togetherWith
                                        (slideOutHorizontally(tween(300)) { it / 5 } + fadeOut(tween(200)))
                                // Another tab (or a place in the side bar) shows at once.
                                else -> androidx.compose.animation.EnterTransition.None togetherWith androidx.compose.animation.ExitTransition.None
                            }
                        },
                    ) { (pageTab, pages) ->
                        val opened = remember { android.os.SystemClock.uptimeMillis() }
                        val pushedAt = remember { pushed[pageKey(pageTab, pages.lastIndex, pages.last())] ?: 0L }
                        CompositionLocalProvider(
                            LocalAnimated provides this,
                            LocalPageOpened provides opened,
                            LocalPagePushed provides pushedAt,
                            // The side bar's place has no Back while the side bar shows.
                            LocalCanGoBack provides (pages.size > 1 && !(wide && isSide(pageTab, pages))),
                            // Covers fly only between pages of one tab, never across tabs.
                            LocalSharedScope provides pageTab.name,
                            LocalCoverClip provides coverClip,
                        ) {
                            val route = pages.last()
                            pageStates.SaveableStateProvider(pageKey(pageTab, pages.lastIndex, route)) {
                            val fullBleed = route is Route.AlbumPage || route is Route.AlbumOf || route is Route.Artist || route is Route.Playlist || route is Route.SourceAlbum || route is Route.SourceArtist || route is Route.SourcePlaylist
                            // Every page runs on behind the dock; its list leaves room at the foot.
                            CompositionLocalProvider(LocalBottomInset provides dockRoom) {
                                // On the page's colour, so a page sliding off over another hides it.
                                Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
                                    // Beside the side bar the pane has taken the status bar's room
                                    // already (Adaptive.kt pane). Said here outright, so the room is
                                    // right at once when the side bar comes or goes, never twice.
                                    Box(if (fullBleed) Modifier else Modifier.padding(padding).then(if (wide) Modifier else Modifier.statusBarsPadding())) {
                                        Page(route, open)
                                    }
                                }
                            }
                            }
                        }
                    }
                }
                // Glass over the pages blurs them (Glass.kt): the top edge, the side pane, the dock.
                CompositionLocalProvider(LocalHaze provides haze) {
                // What scrolls up blurs and fades into the page under the status bar (on a tablet,
                // under the top of the sheet), rather than stopping at a hard edge. Not on the
                // album, artist, and playlist pages, which run their cover up under it.
                val bleeds = stack.last().let { it is Route.AlbumPage || it is Route.AlbumOf || it is Route.Artist || it is Route.Playlist || it is Route.SourceAlbum || it is Route.SourceArtist || it is Route.SourcePlaylist }
                // Nor on Search and the Library: their own pinned part (the field and kinds, the bar
                // of words) stays at the top, and their lists fade under it (Design.kt pinnedFade);
                // this edge would lie on the pinned part.
                val pinnedTop = stack.last().let { it == Route.Search || it == Route.Library }
                val edge by androidx.compose.animation.core.animateFloatAsState(if (bleeds || pinnedTop) 0f else 1f, tween(200), label = "top edge")
                if (edge > 0f) {
                    val status = if (wide) 0.dp else with(LocalDensity.current) { androidx.compose.foundation.layout.WindowInsets.statusBars.getTop(this).toDp() }
                    TopEdge(status, 20.dp, scrolledPages[shownKey] == true, Modifier.align(androidx.compose.ui.Alignment.TopStart).then(if (wide) Modifier.paneSheet() else Modifier).then(Modifier.alpha(edge)))
                }
                // A tablet's side pane, floating over the page's right side above the player.
                if (wide) {
                    val pane by Ui.pane.collectAsState()
                    val shown = pane
                    Column(Modifier.align(androidx.compose.ui.Alignment.TopEnd)) {
                    AnimatedVisibility(
                        visible = shown != null && hasSong && !playerOver,
                        // Reduce motion: a fade alone (Motion.kt).
                        enter = if (reduce) fadeIn(tween(150)) else fadeIn(tween(200)) + slideInHorizontally(tween(260)) { it / 3 },
                        exit = if (reduce) fadeOut(tween(150)) else fadeOut(tween(150)) + slideOutHorizontally(tween(200)) { it / 3 },
                    ) {
                        val bars = with(LocalDensity.current) { barHeight.toDp() }
                        // The last kind shown stays while the pane slides away.
                        var last by remember { mutableStateOf(SideKind.Lyrics) }
                        if (shown != null) last = shown
                        SidePane(last, open, Modifier.then(aboveCrease).padding(top = 12.dp, end = 20.dp, bottom = if (tabletop) 8.dp else bars + 8.dp))
                    }
                    }
                }
                // The bar of chosen songs, and under it the dock: the mini player and the tabs as
                // one floating glass bar on a phone; on a tablet or TV, the player alone.
                val typing = androidx.compose.foundation.layout.WindowInsets.isImeVisible
                if (!typing && !wide && !material && !tabletop) {
                    DockFoot(Modifier.align(androidx.compose.ui.Alignment.BottomCenter))
                }
                    Column(
                        Modifier
                            .align(androidx.compose.ui.Alignment.BottomCenter)
                            .onSizeChanged {
                                barHeight = it.height
                                footRoom = if (footHolds == holds) maxOf(footRoom, it.height) else it.height
                                footHolds = holds
                            }
                            // The Material style's navigation bar keeps clear of the system's bar
                            // itself, and sits on the screen's foot (material/MaterialChrome.kt).
                            .then(if (material && !wide) Modifier else Modifier.navigationBarsPadding())
                            .padding(horizontal = if (wide) 20.dp else 10.dp)
                            .padding(bottom = if (material && !wide) 0.dp else FootGap)
                            // The bars themselves: a page's flying cover passes under them.
                            .onGloballyPositioned { coverClip.foot = it },
                    ) {
                        if (!typing) LoadErrorBar(Modifier.padding(bottom = 8.dp))
                        if (!typing) SelectionBar()
                        if (!typing) {
                            if (!wide) {
                                // Held as a book, the player is at the right: the tabs alone here.
                                Dock(tab, chooseTab, hasSong && !playerOver && !book, { playerOpen = true }, null)
                            } else {
                                AnimatedVisibility(
                                    visible = hasSong && !playerOver,
                                    enter = if (reduce) fadeIn(tween(150)) else fadeIn(tween(200)) + slideInVertically(tween(250)) { it / 2 },
                                    exit = fadeOut(tween(150)),
                                ) {
                                    CompositionLocalProvider(LocalAnimated provides this) {
                                        // With a remote: up from the player goes back into the page,
                                        // to what had the focus there (Android's own search could
                                        // take it to the side bar instead), and down goes nowhere.
                                        Box(
                                            Modifier
                                                .focusProperties {
                                                    onExit = {
                                                        when (requestedFocusDirection) {
                                                            androidx.compose.ui.focus.FocusDirection.Up -> runCatching { pageFocus.requestFocus() }
                                                            androidx.compose.ui.focus.FocusDirection.Down -> cancelFocusChange()
                                                            else -> {}
                                                        }
                                                    }
                                                }
                                                .focusGroup(),
                                        ) {
                                            FloatingPlayer({ playerOpen = true })
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                }
                }
                }
                }
                // Set at the press, in the same frame as the player's first one: the music
                // video's engine starts or wakes at the motion's end, not before.
                val playerVisible = (playerOpen || book) && hasSong
                val motion = remember { androidx.compose.animation.core.MutableTransitionState(playerVisible) }
                motion.targetState = playerVisible
                playerMotion = motion
                LaunchedEffect(motion) {
                    androidx.compose.runtime.snapshotFlow { motion.isIdle }.collect { idle ->
                        if (idle) fyi.nnx.needle.video.VideoShow.settled()
                    }
                }
                // Held as a book: the room at the hinge has one steady fill (the library's), in
                // every frame, whatever the player shows.
                if (book && hinge != null && hinge.right > hinge.left) {
                    Box(
                        Modifier
                            .offset(x = hinge.left)
                            .width(hinge.right - hinge.left)
                            .fillMaxHeight()
                            .background(MaterialTheme.colorScheme.background),
                    )
                }
                AnimatedVisibility(
                    visibleState = motion,
                    // Held as a book: the player has the right of the crease.
                    modifier = if (book && hinge != null) {
                        Modifier.align(androidx.compose.ui.Alignment.TopEnd).then(Modifier.fillMaxHeight()).width((window.width - hinge.right).coerceAtLeast(0.dp))
                    } else Modifier,
                    enter = if (reduce) fadeIn(tween(150)) else slideInVertically(tween(380)) { it } + fadeIn(tween(200)),
                    exit = when {
                        reduce -> fadeOut(tween(150))
                        playerThrown -> androidx.compose.animation.ExitTransition.None
                        else -> slideOutVertically(tween(300)) { it } + fadeOut(tween(250))
                    },
                ) {
                    CompositionLocalProvider(LocalAnimated provides this) {
                        Box(Modifier.focusLayer()) {
                            FullPlayer(
                                // Held as a book the player is a fixed pane: it does not close.
                                onClose = { if (!book) playerOpen = false },
                                open = { if (!book) playerOpen = false; open(it) },
                                onThrown = { if (!book) { playerThrown = true; playerOpen = false } },
                                fixed = book,
                                onUse = { playerOpen = true },
                            )
                        }
                    }
                }
                // The year story, grown out of its card, over the pages and the player.
                YearStoryHost()
                // Messages show above everything, the player too, and clear of the bars below.
                val bars = with(LocalDensity.current) { barHeight.toDp() }
                // Needle's own host for Material's messages: each fades in and out (over the
                // player it lies on the song's title, so the two cross-fade there rather than one
                // taking the other's place in a frame). TalkBack hears it as a polite live region.
                val message = snackbar.currentSnackbarData
                AnimatedContent(
                    message,
                    // Over the player, at the top: at the foot it would cover the player's buttons.
                    if (playerOver && hasSong) {
                        Modifier.align(androidx.compose.ui.Alignment.TopCenter).statusBarsPadding().padding(top = 56.dp)
                    } else {
                        Modifier
                            .align(androidx.compose.ui.Alignment.BottomCenter)
                            // Above the keyboard while it is up, where it would otherwise hide.
                            .imePadding()
                            // Above the dock, which already counts the navigation bar.
                            .then(if (bars == 0.dp) Modifier.navigationBarsPadding() else Modifier)
                            .padding(bottom = bars + 8.dp)
                    },
                    transitionSpec = {
                        (fadeIn(tween(if (reduce) 150 else 240)) togetherWith fadeOut(tween(if (reduce) 120 else 200)))
                            .using(androidx.compose.animation.SizeTransform(clip = false))
                    },
                    contentAlignment = androidx.compose.ui.Alignment.Center,
                    label = "message",
                ) { data ->
                    if (data == null) return@AnimatedContent
                    // A tap or a swipe sends it away at once.
                    val swipe = androidx.compose.material3.rememberSwipeToDismissBoxState()
                    LaunchedEffect(swipe.currentValue) {
                        if (swipe.currentValue != androidx.compose.material3.SwipeToDismissBoxValue.Settled) data.dismiss()
                    }
                    androidx.compose.material3.SwipeToDismissBox(
                        swipe,
                        backgroundContent = {},
                        modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                    ) {
                        // On glass, over the page it blurs; over the player (not what the glass
                        // blurs), its solid fill.
                        CompositionLocalProvider(LocalHaze provides if (playerOver && hasSong) null else haze) {
                            GlassMessage(
                                data.visuals.message,
                                action = data.visuals.actionLabel?.let { label -> label to { data.performAction() } },
                                modifier = Modifier.padding(horizontal = if (wide) 20.dp else 10.dp),
                                onClick = { data.dismiss() },
                            )
                        }
                    }
                }
                // The visualizer full screen, over everything, while a song is there.
                val fullVisualizer by Ui.fullVisualizer.collectAsState()
                if (fullVisualizer && hasSong) Box(Modifier.focusLayer()) { FullVisualizer { Ui.fullVisualizer.value = false } }
                // A music video's picture, full screen (the player's button, or the phone on its side).
                val fullVideo by VideoUi.full.collectAsState()
                if (fullVideo && hasSong) Box(Modifier.focusLayer()) {
                    FullVideo {
                        if (VideoUi.fullBySide) VideoUi.sideClosed = NeedleApp.instance.playback.value?.current?.id
                        VideoUi.fullBySide = false
                        VideoUi.full.value = false
                    }
                }
                Overlays(snackbar)
                if (welcoming) Box(Modifier.focusLayer()) { WelcomeGuide(open) }
            }
        }
    }
    }
}

@Composable
private fun Page(route: Route, open: (Route) -> Unit) {
    when (route) {
        Route.Home -> HomeScreen(open)
        Route.Library -> LibraryScreen(open)
        Route.Search -> SearchScreen(open)
        Route.Settings -> SettingsScreen(open)
        Route.Playlists -> PlaylistsScreen(open)
        Route.Artists -> ArtistsScreen(open)
        Route.Albums -> AlbumsScreen(open)
        Route.Songs -> SongsScreen(open)
        Route.Genres -> GenresScreen(open)
        is Route.AlbumPage -> AlbumScreen(route.album, open)
        is Route.AlbumOf -> AlbumOfScreen(route, open)
        is Route.Artist -> ArtistScreen(route.name, open)
        is Route.Playlist -> PlaylistScreen(route, open)
        is Route.SourceAlbum -> SourceAlbumScreen(route, open)
        is Route.SourceArtist -> SourceArtistScreen(route, open)
        is Route.SourcePlaylist -> SourcePlaylistScreen(route, open)
        is Route.Genre -> GenreScreen(route.name, open)
        is Route.Rule -> RuleScreen(route.title, route.query, open)
        is Route.SettingsPage -> SettingsSectionScreen(route.section, open)
        Route.Favorites -> FavoritesScreen(open)
        Route.RecentlyAdded -> RecentlyAddedScreen(open)
        Route.History -> HistoryScreen(open)
        Route.Radio -> RadioScreen(open)
        is Route.Folder -> FoldersScreen(route.path, open)
        Route.Alarm -> AlarmScreen()
        Route.Numbers -> NumbersScreen(open)
        Route.MoodMap -> MoodMapScreen()
        Route.Crate -> CrateScreen(open)
        Route.Plugins -> PluginsScreen(open)
        is Route.Plugin -> PluginScreen(route.id)
        Route.Connect -> ConnectScreen()
        Route.Sync -> SyncScreen()
        Route.WhatsNew -> WhatsNewScreen()
        is Route.Timing -> TimingScreen(route.songId)
        is Route.Document -> DocScreen(route.doc)
        Route.FixLibrary -> FixLibraryScreen()
        Route.Import -> ImportScreen()
        is Route.ThemeEditor -> {
            val back = androidx.activity.compose.LocalOnBackPressedDispatcherOwner.current
            ThemeEditorScreen(route.id) { back?.onBackPressedDispatcher?.onBackPressed() }
        }
    }
}

/**
 * A short message on glass in the dock's shape (a snackbar, a page that could not load): its
 * words, and a button at its right when there is something to do.
 */
@Composable
fun GlassMessage(
    text: String,
    action: Pair<String, () -> Unit>?,
    modifier: Modifier = Modifier,
    error: Boolean = false,
    onClick: (() -> Unit)? = null,
) {
    Box(modifier.fillMaxWidth(), contentAlignment = androidx.compose.ui.Alignment.Center) {
    Row(
        Modifier
            .widthIn(max = 640.dp)
            .fillMaxWidth()
            .glass(DockShape, shadow = 12.dp)
            .then(if (onClick != null) Modifier.clickable(onClickLabel = "Dismiss", onClick = onClick) else Modifier)
            .heightIn(min = 52.dp)
            .padding(start = 20.dp, end = 8.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = androidx.compose.ui.Alignment.CenterVertically,
    ) {
        Text(
            text,
            style = MaterialTheme.typography.bodyMedium,
            color = if (error) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurface,
            modifier = Modifier.weight(1f).padding(vertical = 8.dp),
        )
        if (action != null) androidx.compose.material3.TextButton(onClick = action.second) { Text(action.first) }
    }
    }
}

/**
 * The loads on the page that failed, told once, above the dock (inside the page, which it does not
 * cover): the first one's words and Retry, which tries them all again. A remote reaches Retry by
 * moving down from the page.
 */
@Composable
private fun LoadErrorBar(modifier: Modifier = Modifier) {
    val failure = LoadErrors.list.firstOrNull()
    var last by remember { mutableStateOf("") }
    if (failure != null) last = failure.message
    AnimatedVisibility(failure != null, enter = fadeIn(tween(150)), exit = fadeOut(tween(150))) {
        GlassMessage(last, action = "Retry" to { LoadErrors.retry() }, modifier = modifier, error = true)
    }
}

/**
 * Watches a page's lists scroll, to tell whether the page is away from its top: a list that moves
 * its content up has scrolled; a pull down that the list could not take all of (it is at its top)
 * means it is back. Sideways scrolling (a shelf) says nothing.
 */
private fun topWatch(scrolled: (Boolean) -> Unit) = object : androidx.compose.ui.input.nestedscroll.NestedScrollConnection {
    override fun onPostScroll(
        consumed: androidx.compose.ui.geometry.Offset,
        available: androidx.compose.ui.geometry.Offset,
        source: androidx.compose.ui.input.nestedscroll.NestedScrollSource,
    ): androidx.compose.ui.geometry.Offset {
        when {
            available.y > 0.5f -> scrolled(false)
            consumed.y < -0.5f -> scrolled(true)
        }
        return androidx.compose.ui.geometry.Offset.Zero
    }
}

/**
 * The tabs' pages as text, to be kept while Android stops Needle in the background: each page by
 * its kind and what it shows. A page that cannot be read back (a theme or a section gone in a
 * new version) is left out, with the pages above it.
 */
private val StacksSaver = androidx.compose.runtime.saveable.Saver<androidx.compose.runtime.snapshots.SnapshotStateMap<Tab, List<Route>>, String>(
    save = { stacks ->
        org.json.JSONObject().apply {
            stacks.forEach { (tab, pages) -> put(tab.name, org.json.JSONArray(pages.map { routeJson(it) })) }
        }.toString()
    },
    restore = { text ->
        val stacks = mutableStateMapOf<Tab, List<Route>>()
        runCatching {
            val o = org.json.JSONObject(text)
            Tab.entries.forEach { tab ->
                val pages = o.optJSONArray(tab.name) ?: return@forEach
                val read = (0 until pages.length()).map { routeFrom(pages.optJSONObject(it)) }
                val kept = read.takeWhile { it != null }.filterNotNull()
                if (kept.isNotEmpty()) stacks[tab] = kept
            }
        }
        stacks
    },
)

internal fun routeJson(route: Route): org.json.JSONObject {
    val o = org.json.JSONObject()
    fun kind(k: String, vararg fields: Pair<String, Any?>) {
        o.put("k", k)
        fields.forEach { (name, value) -> if (value != null) o.put(name, value) }
    }
    when (route) {
        Route.Home -> kind("home")
        Route.Library -> kind("library")
        Route.Search -> kind("search")
        Route.Settings -> kind("settings")
        Route.Playlists -> kind("playlists")
        Route.Artists -> kind("artists")
        Route.Albums -> kind("albums")
        Route.Songs -> kind("songs")
        Route.Genres -> kind("genres")
        is Route.AlbumPage -> route.album.let {
            kind("album", "key" to it.key, "title" to it.title, "artist" to it.artist, "year" to it.year, "songs" to it.songs.toLong(), "duration" to it.duration, "artwork" to it.artwork, "added" to it.addedAt)
        }
        is Route.AlbumOf -> kind("albumOf", "title" to route.title, "song" to route.songId)
        is Route.Artist -> kind("artist", "name" to route.name)
        is Route.Playlist -> kind("playlist", "id" to route.id, "name" to route.name)
        is Route.SourceAlbum -> kind("sourceAlbum", "source" to route.source, "id" to route.id, "title" to route.title, "artist" to route.artist, "cover" to route.cover, "year" to route.year)
        is Route.SourceArtist -> kind("sourceArtist", "source" to route.source, "id" to route.id, "name" to route.name, "cover" to route.cover)
        is Route.SourcePlaylist -> kind("sourcePlaylist", "source" to route.source, "id" to route.id, "title" to route.title, "cover" to route.cover)
        is Route.Genre -> kind("genre", "name" to route.name)
        is Route.Rule -> kind("rule", "title" to route.title, "query" to route.query)
        is Route.SettingsPage -> kind("settingsPage", "section" to route.section.name)
        Route.Favorites -> kind("favorites")
        Route.RecentlyAdded -> kind("recent")
        Route.History -> kind("history")
        Route.Radio -> kind("radio")
        is Route.Folder -> kind("folder", "path" to route.path)
        Route.Alarm -> kind("alarm")
        Route.Numbers -> kind("numbers")
        Route.MoodMap -> kind("moodMap")
        Route.Crate -> kind("crate")
        Route.Plugins -> kind("plugins")
        is Route.Plugin -> kind("plugin", "id" to route.id)
        Route.Connect -> kind("connect")
        Route.Sync -> kind("sync")
        Route.WhatsNew -> kind("whatsNew")
        is Route.Timing -> kind("timing", "song" to route.songId)
        is Route.Document -> kind("doc", "doc" to route.doc.name)
        Route.FixLibrary -> kind("fix")
        Route.Import -> kind("import")
        is Route.ThemeEditor -> kind("theme", "id" to route.id)
    }
    return o
}

internal fun routeFrom(o: org.json.JSONObject?): Route? {
    o ?: return null
    fun str(name: String) = if (o.has(name) && !o.isNull(name)) o.getString(name) else null
    fun int(name: String) = if (o.has(name) && !o.isNull(name)) o.getInt(name) else null
    return runCatching {
        when (o.getString("k")) {
            "home" -> Route.Home
            "library" -> Route.Library
            "search" -> Route.Search
            "settings" -> Route.Settings
            "playlists" -> Route.Playlists
            "artists" -> Route.Artists
            "albums" -> Route.Albums
            "songs" -> Route.Songs
            "genres" -> Route.Genres
            "album" -> Route.AlbumPage(
                Album(
                    o.getString("key"), o.getString("title"), o.getString("artist"), o.getLong("year"),
                    o.getLong("songs").toUInt(), o.getDouble("duration"), str("artwork"), o.getLong("added"),
                ),
            )
            "albumOf" -> Route.AlbumOf(o.getString("title"), o.getString("song"))
            "artist" -> Route.Artist(o.getString("name"))
            "playlist" -> Route.Playlist(o.getString("id"), o.getString("name"))
            "sourceAlbum" -> Route.SourceAlbum(o.getString("source"), o.getString("id"), o.getString("title"), str("artist").orEmpty(), str("cover").orEmpty(), o.optLong("year", 0))
            "sourceArtist" -> Route.SourceArtist(o.getString("source"), o.getString("id"), o.getString("name"), str("cover").orEmpty())
            "sourcePlaylist" -> Route.SourcePlaylist(o.getString("source"), o.getString("id"), o.getString("title"), str("cover").orEmpty())
            "genre" -> Route.Genre(o.getString("name"))
            "rule" -> Route.Rule(o.getString("title"), o.getString("query"))
            "settingsPage" -> Route.SettingsPage(SettingsSection.valueOf(o.getString("section")))
            "favorites" -> Route.Favorites
            "recent" -> Route.RecentlyAdded
            "history" -> Route.History
            "radio" -> Route.Radio
            "folder" -> Route.Folder(str("path"))
            // The old year pages (before 2.1.2) come back as History, where the year story is.
            "wrapped", "yearReview" -> Route.History
            "alarm" -> Route.Alarm
            "numbers" -> Route.Numbers
            "moodMap" -> Route.MoodMap
            "crate" -> Route.Crate
            "plugins" -> Route.Plugins
            "plugin" -> Route.Plugin(o.getString("id"))
            "connect" -> Route.Connect
            "sync" -> Route.Sync
            "whatsNew" -> Route.WhatsNew
            "timing" -> Route.Timing(o.getString("song"))
            "doc" -> Route.Document(Doc.valueOf(o.getString("doc")))
            "fix" -> Route.FixLibrary
            "import" -> Route.Import
            "theme" -> Route.ThemeEditor(str("id"))
            else -> null
        }
    }.getOrNull()
}

/** A page's place in its tab's stack, the key its kept state is held under. */
private fun pageKey(tab: Tab, index: Int, route: Route) = "${tab.name}/$index/$route"

/** Repeats of a held arrow before it moves three rows at a time (about half a second)… */
private const val HeldFrom = 10
/** …and eight (about two seconds). */
private const val HeldFaster = 40
