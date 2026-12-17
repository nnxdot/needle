package fyi.nnx.needle.m3e

import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.widthIn
import fyi.nnx.needle.m3e.adaptive.LocalWindowSize
import fyi.nnx.needle.m3e.adaptive.playerPaneWidth
import fyi.nnx.needle.m3e.home.LocalSourceHome
import fyi.nnx.needle.ui.rememberSourceHome
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.input.pointer.pointerInput
import androidx.activity.compose.BackHandler
import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionLayout
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.movableContentOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.SaveableStateHolder
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.core.view.ViewCompat
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.m3e.adaptive.BackGesture
import fyi.nnx.needle.m3e.adaptive.FoldRegions
import fyi.nnx.needle.m3e.adaptive.Layout
import fyi.nnx.needle.m3e.adaptive.LocalFold
import fyi.nnx.needle.m3e.adaptive.PageHost
import fyi.nnx.needle.m3e.adaptive.RailShell
import fyi.nnx.needle.m3e.adaptive.SplitShell
import fyi.nnx.needle.m3e.adaptive.follow
import fyi.nnx.needle.m3e.adaptive.layoutFor
import fyi.nnx.needle.m3e.adaptive.liveKeys
import fyi.nnx.needle.m3e.adaptive.pageKey
import fyi.nnx.needle.m3e.adaptive.rememberFold
import fyi.nnx.needle.m3e.extras.SelectionBar
import fyi.nnx.needle.m3e.extras.SheetsHost
import fyi.nnx.needle.m3e.extras.WelcomeHost
import fyi.nnx.needle.m3e.extras.YearStoryHost
import fyi.nnx.needle.m3e.kit.LocalBarRoom
import fyi.nnx.needle.m3e.adaptive.BookStart
import fyi.nnx.needle.m3e.player.TabletopPlayer
import fyi.nnx.needle.m3e.player.FullPlayer
import fyi.nnx.needle.m3e.player.FullScreens
import fyi.nnx.needle.m3e.player.LocalPlayerUi
import fyi.nnx.needle.m3e.player.PlayerUi
import fyi.nnx.needle.m3e.player.TabletopDeck
import fyi.nnx.needle.m3e.player.ToolSheets
import fyi.nnx.needle.ui.Controls
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.Selection
import fyi.nnx.needle.ui.Ui

/** Needle M3E's whole app: MainActivity's content in this build (not on a TV, which keeps today's UI). */
@Composable
fun M3eApp(showAppearance: Boolean = false) {
    M3Theme { M3Root(showAppearance) }
}

/**
 * The shell: the pages of the open tab, the morphing bar (or a wide tablet's rail and player
 * pane), the full player with the hero motion, and what floats over everything (sheets, the year
 * story, messages). It also takes the requests the rest of Needle sends to the UI (`Ui.openRoute`
 * from widgets and the tile, `Ui.showPlayer`, a playlist that became its copy, ...).
 */
@OptIn(ExperimentalSharedTransitionApi::class)
@Composable
fun M3Root(showAppearance: Boolean = false) {
    val nav = rememberM3Nav(showAppearance)
    val player = remember { PlayerUi() }
    val fold = rememberBarFold()
    val hasSong = NowPlaying.rememberHasSong()
    val songThere by rememberUpdatedState(hasSong)
    val reduce = LocalReduceMotion.current
    val snackbar = remember { SnackbarHostState() }
    // How tall the bars at the foot are (the bar, and the error and choosing bars over it).
    val footRoom = remember { mutableStateOf(BarRoom) }

    LaunchedEffect(Unit) { Ui.openRoute.collect { player.close(); nav.open(it) } }
    LaunchedEffect(Unit) { Ui.showPlayer.collect { if (songThere) player.show() } }
    LaunchedEffect(Unit) {
        NeedleApp.instance.openPlayer.collect { if (NeedleApp.instance.app.value.openPlayerOnPlay) player.show() }
    }
    LaunchedEffect(Unit) {
        Ui.toCopy.collect { (from, copy) -> nav.current.let { if (it is Route.Playlist && it.id == from) nav.replace(copy) } }
    }
    LaunchedEffect(Unit) {
        Ui.leavePlaylist.collect { id -> nav.current.let { if (it is Route.Playlist && it.id == id) nav.back() } }
    }
    MessagesEffect(snackbar)
    val questions = remember { mutableStateListOf<fyi.nnx.needle.core.Notice.Question>() }
    PluginNoticesEffect(questions)
    val (welcoming, closeWelcome) = rememberWelcoming()
    val choosing by Selection.songs.collectAsState()
    LaunchedEffect(hasSong) { if (!hasSong) player.close() }
    // A new page or tab starts with the bar open.
    LaunchedEffect(nav.tab, nav.stack.size) { fold.unfold() }
    SideEffect { fyi.nnx.needle.ui.playerShowing.value = player.open }

    // Back: the player first, then choosing songs, then the page (the last one here wins). The
    // page and the player follow the thumb while Android's back gesture is held (predictive back).
    val back = remember { BackGesture() }
    val playerBack = remember { BackGesture() }
    PredictiveBackHandler(!player.open && nav.stack.size > 1) { flow -> back.follow(flow) { nav.back() } }
    BackHandler(!player.open && choosing.isNotEmpty()) { Selection.clear() }
    PredictiveBackHandler(player.open) { flow ->
        try {
            flow.collect { playerBack.progress = it.progress }
            player.close()
        } catch (c: kotlin.coroutines.cancellation.CancellationException) {
            playerBack.progress = 0f
            throw c
        }
    }
    // The player shrinks with the gesture and fades out from there; it opens again whole.
    LaunchedEffect(player.open) { if (player.open) playerBack.progress = 0f }
    PlayKeys(songThere)

    // The pages keep what they had (their scroll) while they are under another page, and as the
    // window changes shape (a turn, a fold, a resize): the same pages move between the layouts.
    val states = rememberSaveableStateHolder()
    val kept = remember { HashSet<String>() }
    SideEffect {
        val live = liveKeys(nav)
        (kept - live).forEach { states.removeState(it) }
        kept.clear()
        kept += live
    }
    val pages = remember { movableContentOf { listOnly: Boolean -> Pages(nav, states, back, listOnly) } }
    val hinge = rememberFold()
    val windowDensity = LocalDensity.current

    CompositionLocalProvider(LocalNav provides nav, LocalPlayerUi provides player) {
        BoxWithConstraints(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
            // Density may change without a new activity or a different pixel size.
            val window = with(windowDensity) { DpSize(constraints.maxWidth.toDp(), constraints.maxHeight.toDp()) }
            val layout = layoutFor(window, hinge)
            val split = layout == Layout.Split || layout == Layout.Tabletop
            val tabletop = layout == Layout.Tabletop
            val wide = layout == Layout.RailPane
            LaunchedEffect(layout) {
                if (layout != Layout.Rail) player.dismissFloatingTool(moveToPane = wide || layout == Layout.Split)
            }
            val paneWidth = if (wide) playerPaneWidth(window.width) else 0.dp
            val sources = rememberSourceHome(active = nav.tab == M3Tab.Home || (split && !hasSong && nav.detail == null))
            SharedTransitionLayout(Modifier.fillMaxSize()) {
                CompositionLocalProvider(
                    LocalShared provides this, LocalFold provides hinge.takeIf { split },
                    LocalWindowSize provides window, LocalSourceHome provides sources,
                ) {
                    val expandedPlayer = @Composable {
                        AnimatedVisibility(
                            player.open && hasSong,
                            enter = if (reduce) fadeIn(tween(150)) else fadeIn(tween(230)) + slideInVertically(tween(260)) { it / 12 },
                            exit = fadeOut(tween(if (reduce) 150 else 240)),
                        ) {
                            CompositionLocalProvider(LocalHeroScope provides this) {
                                CoverTheme(NowPlaying.rememberCover()) {
                                    PlayerFrame(playerBack) {
                                        if (tabletop) TabletopPlayer(hinge!!, player::close)
                                        else FullPlayer(onClose = player::close)
                                    }
                                }
                            }
                        }
                    }
                    Box(if (player.open && layout != Layout.Split) Modifier.clearAndSetSemantics {} else Modifier) {
                        when (layout) {
                            Layout.Phone -> FloatingBarShell(nav, fold, hasSong, player, footRoom) { pages(false) }
                            Layout.Rail, Layout.RailPane -> RailShell(nav, paneWidth, hasSong, player, footRoom) { pages(false) }
                            Layout.Tabletop -> FoldRegions(hinge!!, first = {
                                if (window.width >= 520.dp) {
                                    RailShell(nav, 0.dp, false, player, footRoom) { pages(false) }
                                } else FloatingBarShell(nav, fold, false, player, footRoom) { pages(false) }
                            }, second = {
                                if (hasSong) {
                                    if (!player.open) CoverTheme(NowPlaying.rememberCover()) { TabletopDeck(player::show) }
                                } else {
                                    CompositionLocalProvider(LocalBarRoom provides 0.dp) { BookStart() }
                                }
                            })
                            Layout.Split -> SplitShell(nav, hinge!!, hasSong, player, states, back, expandedPlayer) { browser ->
                                // The player stays on the other leaf, even when expanded.
                                FloatingBarShell(browser, fold, false, player, footRoom, barVisible = true) {
                                    pages(browser.listPane)
                                }
                            }
                        }
                    }
                    if (layout != Layout.Split) expandedPlayer()
                    if (hasSong && (player.tool != null || player.more || player.adding || player.card != null)) CoverTheme(NowPlaying.rememberCover()) {
                        ToolSheets(inPane = !player.open && (wide || layout == Layout.Split),
                            inlineQueue = tabletop && player.open)
                    }
                    if (layout != Layout.Split) FullScreens(hasSong)
                    SheetsHost()
                    YearStoryHost()
                    WelcomeHost(welcoming, closeWelcome)
                    questions.firstOrNull()?.let { q -> key(q.id) { PluginQuestion(q) { questions.remove(q) } } }
                    SnackbarHost(
                        snackbar,
                        Modifier
                            .align(if (player.open) Alignment.TopCenter else Alignment.BottomCenter)
                            .then(if (player.open) Modifier.statusBarsPadding().padding(top = 56.dp) else Modifier.navigationBarsPadding())
                            .padding(bottom = if (!wide && !split && !player.open) footRoom.value + 8.dp else 16.dp),
                    ) { data ->
                        if (player.open) CoverTheme(NowPlaying.rememberCover()) { Message(data) }
                        else Message(data)
                    }
                }
            }
        }
    }
}

/** One message: a tap or a swipe sends it away at once; TalkBack hears it politely. */
@Composable
private fun Message(data: androidx.compose.material3.SnackbarData) {
    val swipe = androidx.compose.material3.rememberSwipeToDismissBoxState()
    LaunchedEffect(swipe.currentValue) {
        if (swipe.currentValue != androidx.compose.material3.SwipeToDismissBoxValue.Settled) data.dismiss()
    }
    androidx.compose.material3.SwipeToDismissBox(swipe, backgroundContent = {}) {
        androidx.compose.material3.Surface(
            modifier = Modifier.widthIn(max = 520.dp).padding(horizontal = 16.dp)
                .clickable(onClickLabel = "Dismiss") { data.dismiss() }
                .semantics { liveRegion = LiveRegionMode.Polite },
            shape = RoundedCornerShape(20.dp),
            color = MaterialTheme.colorScheme.primaryContainer,
            contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
            shadowElevation = 4.dp,
        ) {
            androidx.compose.material3.Text(
                data.visuals.message.trim().replace(Regex("\\s+"), " "),
                modifier = Modifier.heightIn(max = 168.dp).verticalScroll(rememberScrollState()).padding(horizontal = 18.dp, vertical = 14.dp),
                style = MaterialTheme.typography.bodyMedium,
            )
        }
    }
}

/** Phone navigation, also used within a single browsing pane on a foldable. */
@Composable
private fun FloatingBarShell(
    nav: M3Nav,
    fold: BarFold,
    hasSong: Boolean,
    player: PlayerUi,
    footRoom: MutableState<Dp>,
    barVisible: Boolean = !player.open,
    pages: @Composable () -> Unit,
) {
    val reduce = LocalReduceMotion.current
    val density = LocalDensity.current
    val room by footRoom
    Box(Modifier.fillMaxSize()) {
        Box(if (hasSong) Modifier.fillMaxSize().nestedScroll(fold.connection) else Modifier.fillMaxSize()) {
            CompositionLocalProvider(LocalBarRoom provides room) { pages() }
        }
        // Pages fade out under the bar, so text never collides with it (polish rule).
        val foot = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
        Box(
            Modifier
                .align(Alignment.BottomCenter)
                .fillMaxWidth()
                .height(foot + room + 20.dp)
                .background(Brush.verticalGradient(0f to Color.Transparent, 0.44f to MaterialTheme.colorScheme.background.copy(alpha = 0.78f), 0.86f to MaterialTheme.colorScheme.background)),
        )
        AnimatedVisibility(
            barVisible,
            Modifier.align(Alignment.BottomCenter),
            enter = if (reduce) fadeIn(tween(150)) else fadeIn(tween(200, delayMillis = 120)) + slideInVertically(tween(320, delayMillis = 80)) { it },
            exit = if (reduce) fadeOut(tween(150)) else fadeOut(tween(160)) + slideOutVertically(tween(260)) { it },
        ) {
            CompositionLocalProvider(LocalHeroScope provides this) {
                Column(
                    Modifier
                        .navigationBarsPadding()
                        .padding(bottom = 12.dp)
                        .onSizeChanged { footRoom.value = with(density) { it.height.toDp() } + 16.dp },
                ) {
                    LoadErrorBar()
                    SelectionBar()
                    MorphBar(
                        nav,
                        folded = fold.folded,
                        hasSong = hasSong,
                        onUnfold = fold::unfold,
                        onOpenPlayer = player::show,
                    )
                }
            }
        }
    }
}

/**
 * The open tab's pages (adaptive/PageHost.kt), with quiet motion (rule 9): a page opened slides
 * in a little and fades, a page left goes back the same way, a tab change fades through; Back
 * held follows the thumb. [listOnly]: a split's list pane, which shows the tab's first page only.
 */
@Composable
private fun Pages(nav: M3Nav, states: SaveableStateHolder, back: BackGesture, listOnly: Boolean) {
    val pages = if (listOnly) listOf(nav.fullStack.first()) else nav.fullStack
    PageHost(pages.mapIndexed { i, r -> pageKey(nav.tab, i, r) to r }, nav.tab, states, if (listOnly) null else back) {
        M3RoutePage(it)
    }
}

/**
 * Around the full player: it shrinks a little and rounds its corners while Android's back
 * gesture is held, and it takes the keys (keyboard, remote) when it opens: left and right go
 * back or on ten seconds, up or down step into its buttons (then the arrows move between them).
 */
@Composable
private fun PlayerFrame(back: BackGesture, content: @Composable () -> Unit) {
    val focus = remember { FocusRequester() }
    val focusManager = LocalFocusManager.current
    var self by remember { mutableStateOf(false) }
    val lift = with(LocalDensity.current) { 48.dp.toPx() }
    val corner = with(LocalDensity.current) { 28.dp.toPx() }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    Box(
        Modifier
            .fillMaxSize()
            .graphicsLayer {
                val p = back.progress
                if (p > 0f) {
                    scaleX = 1f - 0.1f * p
                    scaleY = 1f - 0.1f * p
                    translationY = p * lift
                    shape = RoundedCornerShape(corner * p)
                    clip = true
                }
            }
            // Stop taps in the margins from hitting navigation beneath the player.
            .pointerInput(Unit) { awaitPointerEventScope { while (true) awaitPointerEvent() } }
            .focusRequester(focus)
            .onFocusChanged { self = it.isFocused }
            .onKeyEvent { e ->
                if (!self || e.type != KeyEventType.KeyDown) return@onKeyEvent false
                when (e.key) {
                    Key.DirectionLeft -> { seekBy(-10.0); true }
                    Key.DirectionRight -> { seekBy(10.0); true }
                    Key.DirectionDown, Key.DirectionUp -> focusManager.moveFocus(FocusDirection.Enter)
                    else -> false
                }
            }
            .focusable(),
    ) { content() }
}

/** Seeks [by] seconds from where the song is (within the song). */
private fun seekBy(by: Double) {
    val p = NeedleApp.instance.playback.value ?: return
    val length = p.current?.duration ?: return
    if (length <= 0.0) return
    Controls.seek((p.position + by).coerceIn(0.0, length))
}

/**
 * Space plays or pauses anywhere (a keyboard on a tablet or a phone), when nothing on the screen
 * took the key for itself (a text box types it; a focused button presses).
 */
@Composable
private fun PlayKeys(hasSong: Boolean) {
    val view = LocalView.current
    val song by rememberUpdatedState(hasSong)
    DisposableEffect(view) {
        val listener = ViewCompat.OnUnhandledKeyEventListenerCompat { _, e ->
            if (e.keyCode != android.view.KeyEvent.KEYCODE_SPACE || !song) return@OnUnhandledKeyEventListenerCompat false
            if (e.action == android.view.KeyEvent.ACTION_DOWN && e.repeatCount == 0) Controls.toggle()
            true
        }
        ViewCompat.addOnUnhandledKeyEventListener(view, listener)
        onDispose { ViewCompat.removeOnUnhandledKeyEventListener(view, listener) }
    }
}
