package fyi.nnx.needle.m3e.library

import androidx.compose.foundation.lazy.LazyListScope
import kotlin.math.roundToInt
import fyi.nnx.needle.ui.SourceItems
import fyi.nnx.needle.ui.albumSource
import fyi.nnx.needle.ui.artistSource
import fyi.nnx.needle.m3e.LocalAlbumOrigin
import fyi.nnx.needle.m3e.albumHero
import fyi.nnx.needle.ui.rememberTileId
import fyi.nnx.needle.ui.shimmer
import fyi.nnx.needle.m3e.kit.CoverImage
import fyi.nnx.needle.ui.LocalRows
import fyi.nnx.needle.ui.SongMark
import fyi.nnx.needle.ui.ServerSource
import fyi.nnx.needle.ui.fromServer
import androidx.compose.foundation.border
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.RemoveCircleOutline
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Album
import fyi.nnx.needle.core.Artist
import fyi.nnx.needle.core.Playlist
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.NowPlaying
import fyi.nnx.needle.m3e.clock
import fyi.nnx.needle.m3e.extras.AlbumMenu
import fyi.nnx.needle.m3e.extras.SongMenu
import fyi.nnx.needle.m3e.isDark
import fyi.nnx.needle.m3e.kit.CookieCover
import fyi.nnx.needle.m3e.kit.PlayingBadge
import fyi.nnx.needle.m3e.kit.pressSquash
import fyi.nnx.needle.m3e.tabular
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.Selection
import fyi.nnx.needle.ui.SourceSongs
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.isSourceRow
import fyi.nnx.needle.ui.litText
import fyi.nnx.needle.ui.playingSongId
import fyi.nnx.needle.ui.rememberLoaded
import fyi.nnx.needle.ui.shownCover

/*
 * The parts every browsing page is made of (M3E.md rules 1, 2, 6): song rows, album, artist and
 * playlist tiles, shelves and their titles, covers with Needle's made-up cover. The pages in
 * home/, library/, search/, radio/ and pages/ use these, so a row or a tile looks the same on
 * every page.
 */

/** The page's side margin. */
val Margin = 16.dp

/** A row's soft rounded fill (pressed, playing, chosen): inset from the page, never edge to edge. */
private val RowShape = RoundedCornerShape(20.dp)

/** The id of the song playing (null when nothing plays): changes only when the song does. */
@Composable
fun rememberPlayingId(): String? = playingSongId()

/**
 * A cover from a path or a link, rounded on the corner scale. Without a picture, Needle's made-up
 * cover: a two-colour gradient and the name's first letter, the same hash as the computers', so
 * an album looks the same everywhere. Never a cookie (that is only for what plays).
 */
@Composable
fun Cover(path: String?, seed: String, modifier: Modifier = Modifier, shape: Shape = M3Corners.Cover) {
    CoverImage(path, modifier, shape) { MadeUpCover(seed) }
}

/** A compact version of Radio’s artwork-backed card, shared by both browsing grids. */
@Composable
internal fun BrowseTile(name: String, art: String?, modifier: Modifier, detail: String? = null, onClick: () -> Unit) {
    fyi.nnx.needle.m3e.CoverTheme(art) {
        val colors = MaterialTheme.colorScheme
        val base = colors.primaryContainer
        Box(
            modifier.heightIn(min = 112.dp)
                .clip(M3Corners.Cover)
                .background(base)
                .clickable(onClickLabel = "Open", onClick = onClick),
        ) {
            Cover(art, name, Modifier.matchParentSize(), RectangleShape)
            Box(Modifier.matchParentSize().background(Brush.horizontalGradient(
                0f to base, 0.36f to base.copy(alpha = 0.94f),
                0.70f to base.copy(alpha = 0.76f), 1f to base.copy(alpha = 0.08f),
            )))
            Column(Modifier.align(Alignment.CenterStart).fillMaxWidth(0.76f).padding(start = 14.dp, top = 14.dp, bottom = 14.dp)) {
                Text(name, style = MaterialTheme.typography.titleMedium, color = colors.onPrimaryContainer,
                    maxLines = 2, overflow = TextOverflow.Ellipsis)
                if (detail != null) Text(detail, style = MaterialTheme.typography.bodySmall,
                    color = colors.onPrimaryContainer, modifier = Modifier.padding(top = 4.dp))
            }
        }
    }
}

private fun seedHash(seed: String): Long =
    seed.lowercase().toByteArray().fold(2166136261L) { h, b -> ((h xor (b.toLong() and 0xff)) * 16777619L) and 0xffffffffL }

/** The hue (0 to 360) a name gets, as on the computers. */
fun seedHue(seed: String): Float = (seedHash(seed) % 360).toFloat()

@Composable
private fun MadeUpCover(seed: String) {
    val hash = seedHash(seed)
    val h1 = (hash % 360).toFloat()
    val h2 = (h1 + 21.6f + ((hash shr 9) % 12) * 3.6f) % 360f
    val dark = MaterialTheme.colorScheme.isDark
    val (a, b) = if (dark) Color.hsl(h1, 0.42f, 0.34f) to Color.hsl(h2, 0.5f, 0.17f) else Color.hsl(h1, 0.5f, 0.8f) to Color.hsl(h2, 0.42f, 0.62f)
    val letter = seed.firstOrNull { it.isLetterOrDigit() }?.uppercase() ?: "♪"
    BoxWithConstraints(Modifier.fillMaxSize().background(Brush.linearGradient(listOf(a, b)))) {
        val size = maxWidth
        if (size >= 28.dp) Text(
            letter,
            color = (if (dark) Color.White else Color.Black).copy(alpha = if (dark) 0.2f else 0.16f),
            fontSize = (size.value * 0.78f).sp,
            lineHeight = (size.value * 0.9f).sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            softWrap = false,
            modifier = Modifier.align(Alignment.BottomStart).offset(x = size * 0.08f, y = size * 0.2f),
        )
    }
}

/** A playlist's picture: its own, four of its songs' covers two by two, or one cover. */
@Composable
fun PlaylistCover(covers: List<String>, artwork: String?, seed: String, modifier: Modifier = Modifier, shape: Shape = M3Corners.Cover) {
    if (covers.size < 4) {
        Cover(artwork ?: covers.firstOrNull(), seed, modifier, shape)
        return
    }
    Column(modifier.clip(shape)) {
        covers.take(4).chunked(2).forEach { pair ->
            Row(Modifier.weight(1f)) { pair.forEach { c -> Cover(c, seed, Modifier.weight(1f).fillMaxSize(), RectangleShape) } }
        }
    }
}

@Composable
fun PlaylistCover(playlist: Playlist, modifier: Modifier = Modifier, shape: Shape = M3Corners.Cover) =
    PlaylistCover(playlist.mosaic, playlist.artwork, playlist.name, modifier, shape)

/** A playlist's grey line: Smart playlist, or its count; Read-only first where it is. */
fun playlistLine(p: Playlist): String {
    val unknown = p.songs == 0u && p.source?.kind.let { it == "catalogue" || it == "built_in" }
    val songs = when {
        p.smart -> "Smart playlist"
        p.songsWaiting -> p.listedCount.takeIf { it > 0u }?.let { count(it.toInt(), "song") }
        unknown -> null
        else -> count(p.songs.toInt(), "song")
    }
    return listOfNotNull(if (p.readOnly) "Read-only" else null, songs).joinToString(" · ")
}

/**
 * A song row (lists stay lists, rule 6). A tap plays from it; a long press or ⋯ opens its menu.
 * While songs are chosen a tap (or a long press) adds it or takes it away. The playing row has
 * the tonal fill, its title in the accent and the bars; a chosen row the tonal fill and a check.
 *
 * [number]: a track number or a rank in place of the cover (album pages, top songs). [cookie]:
 * the playing song's cover as the cookie (History, rule 2). [time]: its length at the end.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun SongRow(
    song: Song,
    modifier: Modifier = Modifier,
    playing: Boolean = false,
    number: String? = null,
    numberWidth: Dp = 28.dp,
    subtitle: String? = listOf(song.artist, song.album).filter { it.isNotBlank() }.joinToString(" · ").ifBlank { null },
    time: Boolean = false,
    lit: String? = null,
    cookie: Boolean = false,
    menu: Boolean = true,
    remove: (() -> Unit)? = null,
    trailing: (@Composable () -> Unit)? = null,
    onPlay: () -> Unit,
) {
    val rows = LocalRows.current
    val inset = ((rows.height - 48.dp) / 2).coerceIn(0.dp, 8.dp)
    val chosenSongs by Selection.songs.collectAsState()
    val choosing = chosenSongs.isNotEmpty()
    val chosen = choosing && chosenSongs.any { it.id == song.id }
    var showMenu by remember { mutableStateOf(false) }
    val haptic = LocalHapticFeedback.current
    val playingNow = playing && NowPlaying.rememberPlaying()
    val scheme = MaterialTheme.colorScheme
    // A source's song that is not out yet: greyed, and a tap starts nothing.
    val notOut = song.isSourceRow() && SourceSongs.of(song.id)?.playable == false
    if (showMenu) SongMenu(song, remove) { showMenu = false }
    Row(
        modifier
            .fillMaxWidth()
            .padding(horizontal = 8.dp)
            .clip(RowShape)
            .then(if (playing || chosen) Modifier.background(if (chosen) scheme.primary.copy(alpha = 0.16f) else scheme.secondaryContainer) else Modifier)
            .then(if (notOut) Modifier.alpha(0.42f) else Modifier)
            .semantics {
                if (playing) stateDescription = if (playingNow) "Playing" else "Paused"
                if (choosing) selected = chosen
            }
            .combinedClickable(
                onClickLabel = if (choosing) (if (chosen) "Take it away" else "Choose it") else "Play",
                onLongClickLabel = if (menu) "More" else null,
                onClick = { if (choosing) Selection.toggle(song) else if (!notOut) onPlay() },
                onLongClick = {
                    haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                    if (choosing) Selection.toggle(song) else if (menu) showMenu = true
                },
            )
            .heightIn(min = rows.height)
            .padding(start = 12.dp, end = if (choosing || !menu) 12.dp else 4.dp, top = inset, bottom = inset),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(rows.gap),
    ) {
        when {
            chosen -> Box(Modifier.size(if (number != null) numberWidth else rows.cover), contentAlignment = Alignment.Center) {
                Icon(Icons.Rounded.CheckCircle, null, tint = scheme.primary)
            }
            number != null -> Box(Modifier.width(numberWidth), contentAlignment = Alignment.Center) {
                if (playing) Icon(Icons.Rounded.GraphicEq, null, Modifier.size(20.dp), tint = scheme.primary)
                else Text(number, style = MaterialTheme.typography.bodyLarge.tabular, color = scheme.onSurfaceVariant, maxLines = 1, softWrap = false)
            }
            playing -> Box(Modifier.size(rows.cover)) {
                if (cookie) CookieCover(song.shownCover, Modifier.size(rows.cover))
                else Cover(song.shownCover, song.album.ifBlank { song.title }, Modifier.size(rows.cover), M3Corners.Thumb)
                PlayingBadge(Modifier.align(Alignment.BottomEnd).size(22.dp))
            }
            else -> Cover(song.shownCover, song.album.ifBlank { song.title }, Modifier.size(rows.cover), M3Corners.Thumb)
        }
        Column(Modifier.weight(1f)) {
            Text(
                if (lit != null) litText(song.title, lit, scheme.primary) else AnnotatedString(song.title.ifBlank { "Unknown song" }),
                style = MaterialTheme.typography.titleMedium,
                fontWeight = if (playing) FontWeight.Bold else FontWeight.Medium,
                color = if (playing && !chosen) scheme.onSecondaryContainer else scheme.onSurface,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (subtitle != null) Text(
                subtitle,
                style = MaterialTheme.typography.bodyMedium,
                color = scheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (number == null) SongMark(song.source ?: if (song.fromServer()) ServerSource else null)
        if (time && song.duration > 0) Text(clock(song.duration), style = MaterialTheme.typography.bodyMedium.tabular, color = scheme.onSurfaceVariant, modifier = Modifier.padding(end = 10.dp))
        if (trailing != null) trailing()
        else if (remove != null && !choosing) IconButton(onClick = remove) { Icon(Icons.Rounded.RemoveCircleOutline, "Remove from this playlist", tint = scheme.onSurfaceVariant) }
        else if (menu && !time && !choosing) IconButton(onClick = { showMenu = true }) { Icon(Icons.Rounded.MoreVert, "More", tint = scheme.onSurfaceVariant) }
    }
}

/** A row's place-holder while a list is read: a soft cover and two soft lines. */
@Composable
fun RowPlaceholder() {
    val rows = LocalRows.current
    Row(Modifier.fillMaxWidth().height(rows.height).padding(horizontal = 20.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        Box(Modifier.size(rows.cover).clip(M3Corners.Thumb).shimmer())
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Box(Modifier.width(160.dp).height(12.dp).clip(CircleShape).shimmer())
            Box(Modifier.width(100.dp).height(10.dp).clip(CircleShape).shimmer())
        }
    }
}

/** A tile's place-holder: the cover's soft square and its two lines. */
@Composable
fun TilePlaceholder(modifier: Modifier = Modifier, shape: Shape = M3Corners.Cover) {
    Column(modifier, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(Modifier.fillMaxWidth().aspectRatio(1f).clip(shape).shimmer())
        Box(Modifier.fillMaxWidth(0.7f).height(12.dp).clip(CircleShape).shimmer())
        Box(Modifier.fillMaxWidth(0.5f).height(10.dp).clip(CircleShape).shimmer())
    }
}

/**
 * The album the playing song is from: its tile is marked (the bars badge on its corner). Told by
 * the song's album and artist; an album by several artists counts when its title matches.
 */
@Composable
private fun rememberPlayingAlbum(): Pair<String, String>? {
    val song = NowPlaying.rememberSong()
    return song?.let { it.album to it.artist }
}

private fun Album.holds(playing: Pair<String, String>?): Boolean =
    playing != null && playing.first.isNotBlank() && playing.first == title && (playing.second == artist || artist.contains("Various", ignoreCase = true) || playing.second.contains(artist))

/**
 * An album: its cover (no frame, no shadow), its name and artist under it. A tap opens its page,
 * a long press its menu. The album playing has the bars on its cover's corner.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun AlbumTile(
    album: Album,
    modifier: Modifier = Modifier,
    shape: Shape = M3Corners.Cover,
    subtitle: String? = album.artist.ifBlank { "Unknown artist" },
    onClick: (() -> Unit)? = null,
) {
    val nav = LocalNav.current
    val tile = rememberTileId()
    val origin = LocalAlbumOrigin.current
    var menu by remember { mutableStateOf(false) }
    val haptic = LocalHapticFeedback.current
    val playing = album.holds(rememberPlayingAlbum())
    val interaction = remember { androidx.compose.foundation.interaction.MutableInteractionSource() }
    if (menu) AlbumMenu(album) { menu = false }
    Column(
        modifier
            .pressSquash(interaction, 0.03f)
            .clip(RoundedCornerShape(20.dp))
            .combinedClickable(
                interactionSource = interaction,
                indication = androidx.compose.material3.ripple(),
                onClickLabel = "Open",
                onLongClickLabel = "More",
                onClick = onClick ?: { origin?.select(tile, album.key); nav.open(Route.AlbumPage(album)) },
                onLongClick = { haptic.performHapticFeedback(HapticFeedbackType.LongPress); menu = true },
            ),
    ) {
        Box {
            Cover(album.artwork, album.title + album.artist, Modifier.albumHero(album.key, tile).fillMaxWidth().aspectRatio(1f), shape)
            if (playing) {
                Box(Modifier.matchParentSize().border(2.dp, MaterialTheme.colorScheme.primary, shape))
                PlayingBadge(Modifier.align(Alignment.BottomEnd).padding(8.dp))
            }
        }
        Text(
            album.title.ifBlank { "Unknown album" },
            style = MaterialTheme.typography.titleSmall,
            color = if (playing) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(top = 8.dp, start = 2.dp, end = 2.dp),
        )
        if (subtitle != null) Row(Modifier.padding(horizontal = 2.dp).padding(bottom = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
            SongMark(SourceItems.album(album.key)?.source ?: albumSource(album))
            Text(subtitle, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** An artist's picture: theirs, else one of their covers; read once per name, quietly. */
@Composable
fun rememberArtistPicture(name: String, fallback: String?): String? {
    val photo by rememberLoaded(name, cache = false) { artistPhoto(name) }
    return photo ?: fallback
}

/** An artist: always a circle (rule 1), the name under it. A tap opens their page. */
@Composable
fun ArtistTile(artist: Artist, modifier: Modifier = Modifier, subtitle: String? = null, onClick: (() -> Unit)? = null) {
    val nav = LocalNav.current
    val picture = rememberArtistPicture(artist.name, artist.artwork)
    val interaction = remember { androidx.compose.foundation.interaction.MutableInteractionSource() }
    Column(
        modifier
            .pressSquash(interaction, 0.03f)
            .clip(RoundedCornerShape(20.dp))
            .combinedClickable(interactionSource = interaction, indication = androidx.compose.material3.ripple(), onClickLabel = "Open") {
                (onClick ?: { nav.open(Route.Artist(artist.name)) })()
            }
            .padding(bottom = 4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        ArtistPicture(picture, artist.name, Modifier.fillMaxWidth().aspectRatio(1f))
        Row(Modifier.padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
            SongMark(artistSource(artist.name, artist.songs.toInt()))
            Text(artist.name.ifBlank { "Unknown artist" }, style = MaterialTheme.typography.titleSmall,
                textAlign = TextAlign.Center, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (subtitle != null) Text(subtitle, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, textAlign = TextAlign.Center)
    }
}

/** An artist's round picture; without one, the made-up cover in a circle. */
@Composable
fun ArtistPicture(path: String?, name: String, modifier: Modifier = Modifier) =
    Cover(path, name.ifBlank { "?" }, modifier, CircleShape)

/** A playlist tile for shelves and grids: its picture, its name and grey line. */
@Composable
fun PlaylistTile(playlist: Playlist, modifier: Modifier = Modifier, shape: Shape = M3Corners.Cover) {
    val nav = LocalNav.current
    val interaction = remember { androidx.compose.foundation.interaction.MutableInteractionSource() }
    Column(
        modifier
            .pressSquash(interaction, 0.03f)
            .clip(RoundedCornerShape(20.dp))
            .combinedClickable(interactionSource = interaction, indication = androidx.compose.material3.ripple(), onClickLabel = "Open") {
                nav.open(Route.Playlist(playlist.id, playlist.name))
            },
    ) {
        PlaylistCover(playlist, Modifier.fillMaxWidth().aspectRatio(1f), shape)
        Text(playlist.name.ifBlank { "Playlist" }, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp, start = 2.dp))
        Text(playlistLine(playlist), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, modifier = Modifier.padding(start = 2.dp, bottom = 4.dp))
    }
}

/**
 * A shelf's or a section's title (titleLarge), with a › that opens all of it where there is a
 * page of it, or [action] at the end.
 */
@Composable
fun SectionTitle(
    title: String,
    modifier: Modifier = Modifier,
    detail: String? = null,
    onMore: (() -> Unit)? = null,
    moreLabel: String = "See all",
    action: (@Composable () -> Unit)? = null,
) {
    Row(
        modifier.fillMaxWidth().padding(start = Margin + 4.dp, end = 8.dp, top = 12.dp, bottom = 4.dp).heightIn(min = 40.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleLarge, modifier = Modifier.semantics { heading() }, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (detail != null) Text(detail, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
        }
        action?.invoke()
        if (onMore != null) {
            if (moreLabel == "See all") IconButton(onClick = onMore) { Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, moreLabel) }
            else TextButton(onClick = onMore) { Text(moreLabel) }
        }
    }
}

/** A sideways shelf of album covers, [tile] wide. */
/** Fit complete covers into the actual page, including a single leaf of a foldable. */
internal fun shelfSide(width: Dp, preferred: Dp = 148.dp): Dp {
    val available = (width - Margin * 2).coerceAtLeast(0.dp)
    val gap = 12.dp
    val columns = ((available + gap) / (preferred + gap)).roundToInt().coerceAtLeast(2)
    return ((available - gap * (columns - 1)) / columns).coerceIn(76.dp, preferred * 1.24f)
}

@Composable
internal fun MusicShelf(
    preferred: Dp = 148.dp,
    scroll: Boolean = true,
    content: LazyListScope.(Dp) -> Unit,
) {
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val side = shelfSide(maxWidth, preferred)
        LazyRow(Modifier.padding(horizontal = Margin), horizontalArrangement = Arrangement.spacedBy(12.dp),
            userScrollEnabled = scroll) { content(side) }
    }
}

@Composable
fun AlbumShelf(albums: List<Album>) {
    MusicShelf { side -> items(albums, key = { it.key }) { a -> AlbumTile(a, Modifier.width(side)) } }
}

@Composable
fun ArtistShelf(artists: List<Artist>) {
    MusicShelf(112.dp) { side -> items(artists, key = { it.name }) { a -> ArtistTile(a, Modifier.width(side)) } }
}

@Composable
fun QuietLine(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        style = MaterialTheme.typography.bodyLarge,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = modifier.fillMaxWidth().padding(horizontal = Margin + 4.dp, vertical = 16.dp),
    )
}

/** A gap at a list's foot. */
@Composable
fun FootGap(height: Dp = 8.dp) = Spacer(Modifier.height(height))

/** Minutes, as a page's head says them ("38 min", "2 h 51 min"); null while a length is not known. */
fun minutes(songs: List<Song>): String? {
    if (songs.isEmpty() || songs.any { it.duration <= 0 }) return null
    val m = Math.round(songs.sumOf { it.duration } / 60).toInt()
    return if (m >= 60) "${m / 60} h ${m % 60} min" else "$m min"
}

/** The song is in the library's Selection (for pages that start choosing from a row's menu). */
fun startChoosing(song: Song) = Selection.start(song)

/** The app's own state, for pages that read a choice (the Mark where songs are from, ...). */
@Composable
fun rememberAppState() = NeedleApp.instance.app.collectAsState().value
