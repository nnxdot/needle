package fyi.nnx.needle.m3e.player

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.collectIsDraggedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AvTimer
import androidx.compose.material.icons.rounded.IosShare
import androidx.compose.material.icons.rounded.Translate
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.m3e.LocalReduceMotion
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.kit.CookieCover
import fyi.nnx.needle.m3e.kit.ToolSheet
import fyi.nnx.needle.m3e.kit.ToolSheetHost
import fyi.nnx.needle.ui.Controls
import fyi.nnx.needle.ui.PcPrefix
import fyi.nnx.needle.ui.TranslateLyrics
import fyi.nnx.needle.ui.Translated
import fyi.nnx.needle.ui.forItem
import fyi.nnx.needle.ui.heardPlace
import fyi.nnx.needle.ui.lineLead
import fyi.nnx.needle.ui.onComputer
import fyi.nnx.needle.ui.rememberLoaded
import fyi.nnx.needle.ui.rememberTranslation
import fyi.nnx.needle.ui.shareLyricCard
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.shownCover
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** A tap on a lyric line: to that line's time on the lyrics' clock (the core moves it back by the shift). */
private fun seekToLine(song: Song, time: Double) {
    if (song.onComputer()) Controls.seek(time) else runCatching { NeedleApp.instance.core.seekLyrics(time) }
}

/**
 * The Lyrics look (calm2 "Lyrics look"): the song's words in the picture's place, lit as sung
 * (word by word where timed, on the lyrics' clock with the core's shift; plain while that clock
 * is not known). A tap on a line plays from it; scrolled by hand the words stay 3 s, then follow
 * again; held long, a line opens its card (share as a picture). Translate (kept on the phone)
 * shows each line's translation under it. With no lyrics: "Instrumental" or "No lyrics for this
 * song", Also look on NetEase, Add and time them, Turn on online lookups.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun LyricsLook(song: Song, modifier: Modifier = Modifier, compact: Boolean = false) {
    val ui = LocalPlayerUi.current
    val open = rememberOpenFromPlayer()
    val time = { open(fyi.nnx.needle.ui.Route.Timing(song.id)) }
    var retry by remember(song.id) { mutableIntStateOf(0) }
    var askingNetEase by remember(song.id) { mutableStateOf(false) }
    val load = rememberLoaded(song.id, retry) {
        if (song.onComputer()) {
            pcLyrics(fyi.nnx.needle.core.PcSong(song.id.removePrefix(PcPrefix), song.title, song.artist, song.album, song.duration, song.format, song.shownCover))
        } else lyrics(song.id)?.forItem(song.id)
    }
    val lyrics by load
    val lines = lyrics?.lines.orEmpty()
    val app by NeedleApp.instance.app.collectAsState()
    KeepOn(app.keepScreenOnLyrics)
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    Box(modifier.fillMaxSize()) {
        when {
            load.loading -> Text("Loading lyrics…", color = dim, modifier = Modifier.align(Alignment.Center))
            load.failed -> Unit
            lyrics == null || (lines.isEmpty() && lyrics?.plain.isNullOrBlank()) -> Column(
                Modifier.align(Alignment.Center).verticalScroll(rememberScrollState()),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text(
                    if (lyrics?.instrumental == true) "Instrumental" else "No lyrics for this song",
                    style = MaterialTheme.typography.titleLarge,
                    color = dim,
                )
                if (lyrics?.instrumental != true) {
                    Spacer(Modifier.height(8.dp))
                    TextButton(
                        enabled = !askingNetEase,
                        onClick = {
                            askingNetEase = true
                            NeedleApp.instance.scope.launch {
                                withContext(Dispatchers.IO) { runCatching { NeedleApp.instance.core.addNetease(song.id.removePrefix(PcPrefix)) } }
                                showMessage("Looking on NetEase…")
                                kotlinx.coroutines.delay(1500)
                                retry++
                                askingNetEase = false
                            }
                        },
                    ) { Text(if (askingNetEase) "Looking…" else "Also look on NetEase") }
                    if (!song.onComputer()) TextButton(onClick = time) { Text("Add and time them") }
                    val lookupsOff by produceState(false, song.id, retry) {
                        value = withContext(Dispatchers.IO) { runCatching { !NeedleApp.instance.core.playbackSettings().onlineMedia }.getOrDefault(false) }
                    }
                    if (lookupsOff && !song.onComputer()) TextButton(onClick = {
                        NeedleApp.instance.scope.launch {
                            withContext(Dispatchers.IO) {
                                runCatching { NeedleApp.instance.core.setPlaybackSettings(NeedleApp.instance.core.playbackSettings().copy(onlineMedia = true)) }
                            }
                            NeedleApp.instance.artistPicturesAllowed()
                            showMessage("Online lookups are on. Looking for lyrics on LRCLIB…")
                            retry++
                        }
                    }) { Text("Turn on online lookups") }
                }
            }
            lines.isEmpty() -> LazyColumn(Modifier.fillMaxSize().fadeEdges(), contentPadding = PaddingValues(vertical = 16.dp)) {
                item {
                    Text(
                        lyrics!!.plain,
                        style = if (compact) MaterialTheme.typography.titleMedium else MaterialTheme.typography.titleLarge,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
                if (!song.onComputer()) item { TimeTheseButton(time) }
            }
            else -> TimedLines(song, lines, compact, onCard = { ui.card = it }, time = time)
        }
    }
}

@Composable
private fun TimeTheseButton(time: () -> Unit) {
    TextButton(onClick = time, modifier = Modifier.padding(top = 12.dp)) {
        Icon(Icons.Rounded.AvTimer, null, Modifier.size(18.dp))
        Spacer(Modifier.width(6.dp))
        Text("Time these lyrics")
    }
}

/** The list's top and foot fade out, so lines never end at a hard edge. */
private fun Modifier.fadeEdges(): Modifier = this
    .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
    .drawWithContent {
        drawContent()
        drawRect(
            Brush.verticalGradient(0f to Color.Transparent, 0.08f to Color.Black, 0.85f to Color.Black, 1f to Color.Transparent),
            blendMode = BlendMode.DstIn,
        )
    }

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun TimedLines(song: Song, lines: List<fyi.nnx.needle.core.LyricLine>, compact: Boolean, onCard: (String) -> Unit, time: () -> Unit) {
    val state = rememberLazyListState()
    val playback = NeedleApp.instance.playback.collectAsState()
    val clock: () -> Double? = { playback.value?.let { p -> if (p.lyricsTimed) p.heardPlace() + p.lyricsShift else null } }
    val timed by remember { derivedStateOf { playback.value?.lyricsTimed != false } }
    val now by remember(lines) { derivedStateOf { clock()?.let { at -> lines.indexOfLast { it.time <= at + lineLead() } } ?: -1 } }
    val app by NeedleApp.instance.app.collectAsState()
    val live = app.liveLyrics && timed
    val dragged by state.interactionSource.collectIsDraggedAsState()
    var reading by remember { mutableStateOf(false) }
    LaunchedEffect(dragged) {
        if (dragged) reading = true
        else if (reading) {
            kotlinx.coroutines.delay(3000)
            reading = false
        }
    }
    LaunchedEffect(now, live, reading) {
        if (live && now >= 0 && !reading) state.animateScrollToItem((now - 1).coerceAtLeast(0))
    }
    val reduce = LocalReduceMotion.current
    val translate by TranslateLyrics.on.collectAsState()
    val translated = rememberTranslation(song, lines.map { it.text }, translate)
    val under = (translated as? Translated.Lines)?.lines
    val ink = MaterialTheme.colorScheme.onSurface
    val style = if (compact) MaterialTheme.typography.titleLarge else MaterialTheme.typography.headlineMedium
    Column(Modifier.fillMaxSize()) {
        // Translate, as a chip (rule 8 polish: "Translation is a chip with the language").
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilterChip(
                selected = translate,
                onClick = { TranslateLyrics.set(!translate) },
                label = { Text(if (translate) "Translated · " + java.util.Locale.getDefault().language.uppercase() else "Translate") },
                leadingIcon = { Icon(Icons.Rounded.Translate, null, Modifier.size(FilterChipDefaults.IconSize)) },
            )
            when (val t = translated) {
                Translated.Working -> Text("Translating…", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                is Translated.Failed -> Text(t.why, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 2)
                else -> {}
            }
        }
        LazyColumn(Modifier.weight(1f).fillMaxWidth().fadeEdges(), state = state, contentPadding = PaddingValues(vertical = 24.dp)) {
            itemsIndexed(lines) { i, line ->
                val lit = !live || i == now
                val alpha by animateFloatAsState(if (lit) 1f else if (i < now) 0.43f else if (i == now + 1) 0.72f else 0.54f, tween(300), label = "line")
                val grow by animateFloatAsState(if (i == now && live) 1f else 0.96f, if (reduce) snap() else spring(dampingRatio = 0.8f, stiffness = 300f), label = "line size")
                val sung = if (i == now && line.words.isNotEmpty() && live) {
                    val at = clock() ?: (playback.value?.position ?: 0.0)
                    buildAnnotatedString {
                        line.words.forEach { word ->
                            withStyle(SpanStyle(color = if (word.time <= at) ink else ink.copy(alpha = 0.62f))) { append(word.text) }
                        }
                    }
                } else null
                Text(
                    sung ?: AnnotatedString(line.text.ifBlank { "♪" }),
                    style = style,
                    fontWeight = FontWeight.Bold,
                    color = ink.copy(alpha = alpha),
                    modifier = Modifier
                        .fillMaxWidth()
                        .graphicsLayer { scaleX = grow; scaleY = grow; transformOrigin = TransformOrigin(0f, 0.5f) }
                        .clip(M3Corners.Thumb)
                        .combinedClickable(
                            onClickLabel = "Play from this line",
                            onLongClickLabel = "Share as a lyric card",
                            onLongClick = { if (line.text.isNotBlank()) onCard(line.text) },
                        ) { seekToLine(song, line.time) }
                        .semantics { if (i == now) stateDescription = "Sung now" }
                        .padding(horizontal = 4.dp)
                        .padding(top = 10.dp, bottom = if (under?.getOrNull(i).isNullOrBlank()) 10.dp else 2.dp),
                )
                under?.getOrNull(i)?.takeIf { it.isNotBlank() }?.let { t ->
                    Text(
                        t,
                        style = if (compact) MaterialTheme.typography.bodyLarge else MaterialTheme.typography.titleMedium,
                        color = ink.copy(alpha = alpha * 0.7f),
                        modifier = Modifier.fillMaxWidth().padding(horizontal = 4.dp).padding(bottom = 10.dp),
                    )
                }
            }
            if (!song.onComputer()) item { TimeTheseButton(time) }
        }
    }
}

/**
 * A lyric line held long (calm2 rules): the line in large quotes and "Share as a lyric card", a
 * picture in the cover's colours, through Android's share sheet.
 */
@Composable
fun LyricCardSheet(song: Song) {
    val ui = LocalPlayerUi.current
    val text = ui.card ?: return
    val context = LocalContext.current
    val scheme = MaterialTheme.colorScheme
    ToolSheetHost(onDismiss = { ui.card = null }) {
        ToolSheet("Lyric card", "") {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                CookieCover(song.shownCover, Modifier.size(48.dp))
                Column(Modifier.weight(1f)) {
                    Text(song.title, style = MaterialTheme.typography.titleMedium, maxLines = 1)
                    Text(song.artist, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
                }
            }
            Text("“$text”", style = MaterialTheme.typography.headlineSmall, textAlign = TextAlign.Start)
            FilledTonalButton(
                onClick = {
                    ui.card = null
                    shareLyricCard(
                        context,
                        song,
                        text,
                        androidx.compose.ui.graphics.lerp(scheme.primary, Color.Black, 0.35f) to androidx.compose.ui.graphics.lerp(scheme.primary, Color.Black, 0.88f),
                        Color.White,
                    )
                },
                modifier = Modifier.fillMaxWidth().height(52.dp),
            ) {
                Icon(Icons.Rounded.IosShare, null, Modifier.size(18.dp))
                Spacer(Modifier.width(8.dp))
                Text("Share as a lyric card")
            }
        }
    }
}
