package fyi.nnx.needle.m3e

import fyi.nnx.needle.m3e.player.TransportRow
import fyi.nnx.needle.m3e.player.compactTransportWidth
import fyi.nnx.needle.m3e.player.PlayStyle
import fyi.nnx.needle.m3e.player.compactButtons
import fyi.nnx.needle.ui.chosenPillTools
import fyi.nnx.needle.m3e.player.PlayerStyle
import fyi.nnx.needle.ui.rememberShape
import fyi.nnx.needle.ui.ProgressLine
import androidx.compose.material3.IconToggleButton
import fyi.nnx.needle.m3e.player.LocalPlayerUi
import fyi.nnx.needle.ui.VideoSign
import fyi.nnx.needle.ui.signsVideo
import fyi.nnx.needle.ui.onComputer
import fyi.nnx.needle.m3e.player.Tool
import fyi.nnx.needle.ui.miniLyricLines
import fyi.nnx.needle.ui.lyricsAt
import fyi.nnx.needle.ui.lineLead
import androidx.compose.runtime.derivedStateOf
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.runtime.collectAsState
import fyi.nnx.needle.NeedleApp
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.ui.graphics.lerp as mixColor
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import fyi.nnx.needle.ui.SeekStyle
import androidx.compose.material3.FloatingToolbarDefaults
import androidx.compose.material3.HorizontalFloatingToolbar
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.lerp
import fyi.nnx.needle.m3e.kit.CookieCover
import fyi.nnx.needle.m3e.kit.Haptics
import fyi.nnx.needle.m3e.kit.pressSquash
import fyi.nnx.needle.m3e.kit.rememberHaptic
import fyi.nnx.needle.ui.Controls
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.roundToInt

/** The bar's height; pages leave [BarRoom] for it at their foot. */
val BarHeight = 64.dp

/** The room a page leaves under its content for the floating bar (its height and its margin). */
val BarRoom = BarHeight + 16.dp

/**
 * The morphing bar (rule 7, drawing needle-m3e-mini-1 plan 1). Browsing: Material's floating
 * toolbar with Home, Library, Search and Radio, the playing song as the cookie with its wavy
 * ring beside it. [folded] (a page scrolled down): the tabs fold into the open tab's icon (the
 * toolbar's collapse) and the cookie stretches into the mini player: cookie, name, artist, Play,
 * and a wave along its foot. Tapping the folded icon unfolds; swiping the player skips.
 * The cookie and the mini player take the playing song's colours; the toolbar keeps the page's.
 */
@Composable
private fun MiniPlayerTheme(content: @Composable () -> Unit) {
    CoverTheme(NowPlaying.rememberCover(), mini = true, content = content)
}

@Composable
fun MorphBar(
    nav: M3Nav,
    folded: Boolean,
    hasSong: Boolean,
    onUnfold: () -> Unit,
    onOpenPlayer: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val fold = folded && hasSong
    val open = nav.tab
    val reduce = LocalReduceMotion.current
    val position by animateFloatAsState(open.ordinal.toFloat(), if (reduce || fold) snap() else tween(250), label = "active tab")
    val spread by animateFloatAsState(if (fold) 0f else 1f, if (reduce) snap() else tween(240), label = "tabs")
    Row(modifier.fillMaxWidth().height(BarHeight).padding(horizontal = 12.dp), horizontalArrangement = if (hasSong) Arrangement.Start else Arrangement.Center, verticalAlignment = Alignment.CenterVertically) {
        HorizontalFloatingToolbar(
            expanded = !fold,
            colors = FloatingToolbarDefaults.standardFloatingToolbarColors(toolbarContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh),
            contentPadding = PaddingValues(horizontal = 8.dp),
            expandedShadowElevation = 3.dp,
            collapsedShadowElevation = 3.dp,
        ) {
            // A single travelling indicator, with stable tab identities even when the selection changes.
            val active = if (fold) open.ordinal.toFloat() else position
            Box(Modifier.width(48.dp + (48.dp * (M3Tab.entries.size - 1) + 12.dp) * spread)) {
                Box(Modifier.offset(x = 48.dp * active * spread)
                    .size(48.dp + 12.dp * spread, 48.dp)
                    .background(if (LocalDark.current) MaterialTheme.colorScheme.onSecondaryContainer else MaterialTheme.colorScheme.primaryContainer, RoundedCornerShape(24.dp)))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    M3Tab.entries.forEach { tab ->
                        val isOpen = tab == open
                        val lit = (1f - abs(active - tab.ordinal)).coerceIn(0f, 1f)
                        if (isOpen || spread > 0f) androidx.compose.runtime.key(tab) {
                            val width = 48.dp * (if (isOpen) 1f else spread) + 12.dp * spread * lit
                            TabItem(tab, isOpen, fold, lit, Modifier.width(width).alpha(if (isOpen) 1f else spread)) {
                                if (fold) onUnfold() else nav.choose(tab)
                            }
                        }
                    }
                }
            }
        }
        if (hasSong) {
            Spacer(Modifier.width(8.dp))
            MiniPlayerTheme() {
                androidx.compose.runtime.CompositionLocalProvider(androidx.compose.material3.LocalContentColor provides MaterialTheme.colorScheme.onSurface) {
                    NowPlayingPill(fold, onOpenPlayer, Modifier.weight(1f))
                }
            }
        }
    }
}

/**
 * The playing song as a small floating player, for a window with the navigation rail and no
 * player pane (adaptive/): the morphing bar's mini player on its own (cookie, name, Play, the
 * wave), in the song's colours. Tap opens the player (the hero motion starts from its cookie);
 * swipe skips.
 */
@Composable
fun FloatingMiniPlayer(onOpenPlayer: () -> Unit, onTool: ((Tool) -> Unit)?, modifier: Modifier = Modifier) {
    MiniPlayerTheme() {
        androidx.compose.runtime.CompositionLocalProvider(androidx.compose.material3.LocalContentColor provides MaterialTheme.colorScheme.onSurface) {
            NowPlayingPill(folded = true, onOpenPlayer = onOpenPlayer, modifier = modifier, onTool = onTool)
        }
    }
}

@Composable
private fun TabItem(tab: M3Tab, selected: Boolean, folded: Boolean, lit: Float, modifier: Modifier, onClick: () -> Unit) {
    val haptic = rememberHaptic()
    val interaction = remember { MutableInteractionSource() }
    Box(
        modifier.height(48.dp)
            .pressSquash(interaction)
            .clip(RoundedCornerShape(24.dp))
            .clickable(interaction, ripple(), role = Role.Tab) { Haptics.tick(haptic); onClick() }
            .semantics {
                this.selected = selected
                contentDescription = if (folded) "${tab.label}, show the tabs" else tab.label
            },
        contentAlignment = Alignment.Center,
    ) {
        val colors = MaterialTheme.colorScheme
        val active = if (LocalDark.current) colors.secondaryContainer else colors.onPrimaryContainer
        Icon(tab.icon, null, tint = mixColor(colors.onSurfaceVariant, active, lit))
    }
}

/**
 * The right part of the bar: the playing cookie with its wavy ring (open), stretched into the
 * mini player (folded). Tap opens the player (the hero motion starts from this cookie). Swiping
 * sideways skips to the next or last song.
 */
@Composable
private fun NowPlayingPill(folded: Boolean, onOpenPlayer: () -> Unit, modifier: Modifier = Modifier, onTool: ((Tool) -> Unit)? = null) {
    val song = NowPlaying.rememberSong()
    val playing = NowPlaying.rememberPlaying()
    val playback = NowPlaying.rememberPlayback()
    val cover = NowPlaying.rememberCover()
    val settings by NeedleApp.instance.app.collectAsState()
    val more by NeedleApp.instance.more.collectAsState()
    val lines = if (song != null && settings.miniPlayerLyrics && folded) {
        androidx.compose.runtime.key(song.id) { miniLyricLines(song) }
    } else null
    val lyric by remember(lines) {
        derivedStateOf {
            val at = playback.value.lyricsAt()
            if (lines.isNullOrEmpty() || at == null) null
            else lines.lastOrNull { it.time <= at + lineLead() }?.text?.ifBlank { "♪" }
        }
    }
    val haptic = rememberHaptic()
    val scope = rememberCoroutineScope()
    val p by animateFloatAsState(if (folded) 1f else 0f, if (LocalReduceMotion.current) androidx.compose.animation.core.snap() else MaterialTheme.motionScheme.defaultSpatialSpec(), label = "fold")
    val swipe = remember { Animatable(0f) }
    val interaction = remember { MutableInteractionSource() }
    BoxWithConstraints(modifier.height(BarHeight), contentAlignment = Alignment.CenterEnd) {
        val available = maxWidth
        val width = lerp(BarHeight, available, p.coerceIn(0f, 1f))
        val style = PlayerStyle.seek
        val waveform = if (song != null && style == SeekStyle.Shape) rememberShape(song, style = style) else null
        val radius = PlayerStyle.cover.badgeRadius()
        val frame = RoundedCornerShape(lerp(radius, BarHeight / 2, p.coerceIn(0f, 1f)))
        val scheme = MaterialTheme.colorScheme
        val base = scheme.surfaceContainerHighest
        val tinted = settings.miniPlayerColored && !LocalArtwork.current.custom && cover != null
        val fill = if (tinted) mixColor(base, scheme.primary, 0.13f) else base
        val skipAt = with(androidx.compose.ui.platform.LocalDensity.current) { 56.dp.toPx() }
        Box(
            Modifier
                .width(width)
                .fillMaxHeight()
                .pressSquash(interaction, 0.03f)
                .shadow(3.dp * p.coerceIn(0f, 1f), frame, clip = false)
                .clip(frame)
                .background(
                    androidx.compose.ui.graphics.Brush.horizontalGradient(listOf(fill, base)),
                    alpha = p.coerceIn(0f, 1f),
                )
                .pointerInput(settings.swipeCover, skipAt) {
                    if (!settings.swipeCover) return@pointerInput
                    detectHorizontalDragGestures(
                        onDragEnd = {
                            val moved = swipe.value
                            if (abs(moved) > skipAt) {
                                Haptics.tick(haptic)
                                if (moved < 0) Controls.next() else Controls.previous()
                            }
                            scope.launch { swipe.animateTo(0f) }
                        },
                        onDragCancel = { scope.launch { swipe.animateTo(0f) } },
                    ) { change, amount ->
                        change.consume()
                        scope.launch { swipe.snapTo(swipe.value + amount) }
                    }
                }
                .clickable(interaction, ripple(), onClickLabel = "Open the player", onClick = onOpenPlayer)
                .semantics { contentDescription = song?.let { "Playing ${it.title} by ${it.artist}" } ?: "Player" },
        ) {
            val shift = IntOffset((swipe.value * 0.5f).roundToInt(), 0)
            val fade = 1f - (abs(swipe.value) / (skipAt * 3f)).coerceIn(0f, 0.6f)
            // The cookie: 64 dp with its ring when open, 48 dp at the pill's start when folded.
            val cookie = lerp(BarHeight, 48.dp, p.coerceIn(0f, 1f))
            Box(
                Modifier.align(Alignment.CenterStart).padding(start = lerp(0.dp, 8.dp, p.coerceIn(0f, 1f))).size(cookie).offset { shift }.alpha(fade),
                contentAlignment = Alignment.Center,
            ) {
                if (p < 0.99f) CoverProgress(
                    progress = { NowPlaying.fraction(playback.value) }, playing = playing,
                    radius = radius, style = style, waveform = waveform,
                    modifier = Modifier.fillMaxSize().alpha(1f - p.coerceIn(0f, 1f)),
                )
                CookieCover(cover, Modifier.fillMaxSize().padding(lerp(BadgeInset, 0.dp, p.coerceIn(0f, 1f))).heroCookie())
            }
            if (p > 0.02f) {
                val tablet = onTool != null && available >= 422.dp
                val capacity = if (tablet) 3 else if (available >= 218.dp) 2 else 1
                val buttons = remember(more.playerButtons, capacity) { compactButtons(more.playerButtons, capacity) }
                val tools = remember(more.playerTools, tablet) {
                    if (tablet) chosenPillTools(more.playerTools).mapNotNull { id ->
                        when (id) {
                            Tool.Lyrics.id -> Tool.Lyrics
                            Tool.UpNext.id -> Tool.UpNext
                            else -> null
                        }
                    } else emptyList()
                }
                val transportWidth = compactTransportWidth(buttons.size)
                val extra = if (PlayerStyle.play == PlayStyle.Wide) {
                    (available - transportWidth - 48.dp * tools.size - 130.dp).coerceIn(0.dp, 20.dp)
                } else 0.dp
                Row(
                    Modifier.fillMaxSize().alpha(p.coerceIn(0f, 1f)).padding(start = 66.dp, end = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f).offset { shift }.alpha(fade)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            if (song?.signsVideo() == true) VideoSign()
                            Text(
                                song?.title.orEmpty(),
                                style = MaterialTheme.typography.titleSmall.copy(lineHeight = androidx.compose.ui.unit.TextUnit.Unspecified),
                                fontWeight = FontWeight.SemiBold,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        Text(
                            when {
                                !playing -> "Paused · " + clock(playback.value?.position ?: 0.0)
                                lyric != null -> lyric.orEmpty()
                                song?.onComputer() == true -> "On your computer · " + song.artist
                                else -> song?.artist.orEmpty()
                            },
                            style = (if (playing && lyric != null) MaterialTheme.typography.labelLarge else MaterialTheme.typography.bodySmall.tabular)
                                .copy(lineHeight = androidx.compose.ui.unit.TextUnit.Unspecified),
                            color = if (playing && lyric != null) scheme.onSurface else scheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        if (song != null) {
                            ProgressLine(NowPlaying.fraction(playback.value), playing, MaterialTheme.colorScheme.primary,
                                MaterialTheme.colorScheme.primary.copy(alpha = 0.2f),
                                Modifier.fillMaxWidth().padding(top = 3.dp).height(7.dp),
                                big = false, style = style, heights = waveform?.heights.orEmpty(),
                                known = waveform?.known ?: 0, loading = waveform?.loading == true)
                        }
                    }
                    Spacer(Modifier.width(8.dp))
                    TransportRow(Modifier.width(transportWidth + extra), compactButtons = buttons)
                    if (onTool != null) tools.forEach { tool ->
                        val selected = LocalPlayerUi.current.floatingTool == tool
                        IconToggleButton(checked = selected, onCheckedChange = { onTool(tool) }) {
                            val colors = MaterialTheme.colorScheme
                            Box(
                                if (selected) Modifier.size(40.dp).background(colors.primary, RoundedCornerShape(16.dp))
                                else Modifier.size(40.dp),
                                contentAlignment = Alignment.Center,
                            ) {
                                Icon(tool.icon, tool.label, tint = if (selected) colors.onPrimary else colors.onSurface)
                            }
                        }
                    }
                }
            }
        }
    }
}
