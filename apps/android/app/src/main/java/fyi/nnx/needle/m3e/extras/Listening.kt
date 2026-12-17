package fyi.nnx.needle.m3e.extras

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.pager.VerticalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SuggestionChip
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.layout
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.kit.ConnectedGroup
import fyi.nnx.needle.m3e.kit.LocalBarRoom
import fyi.nnx.needle.m3e.kit.M3Page
import fyi.nnx.needle.m3e.library.AlbumShelf
import fyi.nnx.needle.m3e.library.Cover
import fyi.nnx.needle.m3e.library.Margin
import fyi.nnx.needle.m3e.library.QuietLine
import fyi.nnx.needle.m3e.library.SectionTitle
import fyi.nnx.needle.m3e.library.seedHue
import fyi.nnx.needle.m3e.tabular
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.playSongs
import fyi.nnx.needle.ui.rememberLoaded
import fyi.nnx.needle.ui.showMessage
import kotlinx.coroutines.launch

/* Your listening and your library: the numbers, the genre map, the record crate. */

// ---------- Your library in numbers

/**
 * What the library is made of: how much there is, its quality, formats, decades, genres and
 * artists, and the albums to fix (no cover, low quality). Big numbers in tonal boxes, bars in
 * the accent.
 */
@Composable
fun NumbersScreen() {
    val nav = LocalNav.current
    val numbersLoad = rememberLoaded { libraryNumbers() }
    val n by numbersLoad
    M3Page("In numbers") { padding ->
        LazyColumn(Modifier.fillMaxSize(), contentPadding = padding) {
            val numbers = n ?: return@LazyColumn
            item(key = "big") {
                Column(Modifier.padding(horizontal = Margin, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        BigNumber(numbers.songs.toInt(), "songs", Modifier.weight(1f))
                        BigNumber(numbers.albums.toInt(), "albums", Modifier.weight(1f))
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        BigNumber(numbers.artists.toInt(), "artists", Modifier.weight(1f))
                        BigNumber((numbers.duration / 3600).toInt(), "hours", Modifier.weight(1f))
                    }
                }
            }
            item(key = "where") {
                val parts = listOfNotNull(
                    numbers.size.takeIf { it > 0 }?.let { android.text.format.Formatter.formatShortFileSize(NeedleApp.instance, it) + " on this phone" },
                    numbers.serverSongs.takeIf { it > 0u }?.let { count(it.toInt(), "song") + " from your music server" },
                )
                if (parts.isNotEmpty()) QuietLine(parts.joinToString(" · "))
            }
            val songs = numbers.songs.toInt().coerceAtLeast(1)
            item(key = "quality-title") { SectionTitle("Quality", detail = "How the songs are kept") }
            item(key = "quality") {
                Column(Modifier.padding(horizontal = Margin + 4.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    // Lossless and lossy make up the whole library; hi-res and low quality are parts.
                    CountBar("Lossless", numbers.lossless.toInt(), songs, percent = true)
                    CountBar("Hi-res", numbers.hires.toInt(), songs, percent = true)
                    CountBar("Lossy", numbers.lossy.toInt(), songs, percent = true)
                    CountBar("Low quality (under 192 kbit/s)", numbers.lowQualitySongs.toInt(), songs, percent = true)
                }
            }
            countSection("Formats", "Songs in each", numbers.formats)
            countSection("Decades", "When the songs came out", numbers.decades)
            countSection("Genres", "The ten with the most songs", numbers.genres) { nav.open(Route.Genre(it)) }
            countSection("Artists", "The ten with the most songs", numbers.artistsBySongs) { nav.open(Route.Artist(it)) }
            if (numbers.albumsWithoutCover > 0u) {
                item(key = "nocover-title") { SectionTitle("Without a cover", detail = count(numbers.albumsWithoutCover.toInt(), "album")) }
                item(key = "nocover") { AlbumShelf(numbers.withoutCover) }
            }
            if (numbers.lowQualityAlbums > 0u) {
                item(key = "low-title") { SectionTitle("Low quality", detail = "${count(numbers.lowQualityAlbums.toInt(), "album")} under 192 kbit/s") }
                item(key = "low") { AlbumShelf(numbers.lowQuality) }
            }
        }
    }
}

/** A large number and what it counts, in a tonal box. */
@Composable
private fun BigNumber(value: Int, label: String, modifier: Modifier) {
    Column(modifier.clip(M3Corners.Cover).background(MaterialTheme.colorScheme.surfaceContainerHigh).padding(16.dp)) {
        Text("%,d".format(value), style = MaterialTheme.typography.headlineMedium.tabular, color = MaterialTheme.colorScheme.primary, maxLines = 1)
        Text(label, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

private fun LazyListScope.countSection(title: String, detail: String, counts: List<fyi.nnx.needle.core.Count>, onClick: ((String) -> Unit)? = null) {
    if (counts.isEmpty()) return
    item(key = "$title-title") { SectionTitle(title, detail = detail) }
    item(key = title) {
        val most = counts.maxOf { it.count.toInt() }.coerceAtLeast(1)
        Column(Modifier.padding(horizontal = Margin + 4.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            counts.forEach { c -> CountBar(c.name.ifBlank { "Unknown" }, c.count.toInt(), most, onClick = onClick?.takeIf { c.name.isNotBlank() }?.let { { it(c.name) } }) }
        }
    }
}

/** A name, a thick rounded bar as long as its share of `of`, and the count (or its percent). */
@Composable
private fun CountBar(name: String, value: Int, of: Int, percent: Boolean = false, onClick: (() -> Unit)? = null) {
    val share = (value.toFloat() / of).coerceIn(0f, 1f)
    Column(Modifier.fillMaxWidth().then(if (onClick != null) Modifier.clip(M3Corners.Thumb).clickable(onClick = onClick) else Modifier)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(name, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            Text(if (percent) "${(share * 100).toInt()} %" else "%,d".format(value), style = MaterialTheme.typography.bodyMedium.tabular, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Box(Modifier.padding(top = 6.dp).fillMaxWidth().height(8.dp).clip(CircleShape).background(MaterialTheme.colorScheme.secondaryContainer)) {
            Box(Modifier.fillMaxWidth(share).height(8.dp).clip(CircleShape).background(MaterialTheme.colorScheme.primary))
        }
    }
}

// ---------- The genre map

/** How many genres the map shows as bubbles; the rest are chips under it. */
private const val MapBubbles = 40

/** The map's views, by their kept keys. */
private val MapViews = listOf("map" to "Map", "cloud" to "Cloud", "bubbles" to "Bubbles")

/**
 * The genre map: a bubble for each of the first 40 genres that has a place, as big as its number
 * of songs, where its songs sound; a tap plays the genre shuffled. Cloud and Bubbles (by family)
 * are the core's own layouts. The others are chips under "More genres".
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun MoodMapScreen() {
    val spotsLoad = rememberLoaded { genreMap() }
    val spots by spotsLoad
    val all = spots.orEmpty()
    val shown = all.filterIndexed { i, g -> i < MapBubbles && g.placed }
    val chips = all.filter { it !in shown }
    fun playGenre(name: String) {
        NeedleApp.instance.scope.launch(kotlinx.coroutines.Dispatchers.IO) {
            val songs = runCatching { NeedleApp.instance.core.genreSongs(name) }.getOrDefault(emptyList())
            if (songs.isEmpty()) showMessage("No songs in $name") else {
                playSongs(songs.shuffled().map { it.id })
                showMessage("Playing $name")
            }
        }
    }
    fun playSpellings(name: String, spellings: List<String>) {
        NeedleApp.instance.scope.launch(kotlinx.coroutines.Dispatchers.IO) {
            val songs = runCatching { NeedleApp.instance.core.genresSongs(spellings) }.getOrDefault(emptyList())
            if (songs.isEmpty()) showMessage("No songs in $name") else {
                playSongs(songs.map { it.id })
                showMessage("Playing $name")
            }
        }
    }
    var view by rememberSaveable { mutableStateOf("map") }
    var byPlays by rememberSaveable { mutableStateOf(false) }
    val artLoad = rememberLoaded(view, byPlays) { if (view == "map") null else org.json.JSONObject(genreArtJson(view, byPlays, 0.8f)) }
    val art by artLoad
    M3Page("Genre map") { padding ->
        LazyColumn(Modifier.fillMaxSize(), contentPadding = padding) {
            item(key = "views") {
                Column(Modifier.padding(horizontal = Margin, vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    ConnectedGroup(MapViews.map { it.second }, MapViews.indexOfFirst { it.first == view }.coerceAtLeast(0), { view = MapViews[it].first })
                    if (view != "map") ConnectedGroup(listOf("By songs", "By plays"), if (byPlays) 1 else 0, { byPlays = it == 1 }, fill = false)
                }
            }
            if (view != "map") {
                val picture = art
                val items = picture?.optJSONArray("items")
                item(key = "art-line") {
                    QuietLine(
                        when {
                            picture == null -> if (artLoad.failed) "Could not lay it out." else "Laying it out…"
                            items == null || items.length() == 0 -> if (byPlays) "Nothing played yet." else "Your songs have no genres in their tags yet."
                            else -> "${count(items.length(), "genre")}. ${if (view == "cloud") "As big as" else "Grouped by family, as big as"} ${if (byPlays) "their plays" else "their songs"}. Tap one to play it."
                        },
                    )
                }
                if (picture != null && items != null && items.length() > 0) item(key = "art") { GenreArt(picture, cloud = view == "cloud", play = ::playSpellings) }
                return@LazyColumn
            }
            if (spots != null) item(key = "line") {
                QuietLine(
                    when {
                        all.isEmpty() -> "Your songs have no genres in their tags yet."
                        shown.isEmpty() -> "Needle measures each song's sound in the background (Settings › Playback › Radio › Measure songs for radio). Genres take their place as their songs are measured."
                        else -> "${count(all.size, "genre")}, each where its songs sound. Tap one to play it."
                    },
                )
            }
            if (shown.isNotEmpty()) item(key = "map") { GenreBubbles(shown, all.first().songs.toFloat().coerceAtLeast(1f), ::playGenre) }
            if (chips.isNotEmpty()) {
                item(key = "more-title") { SectionTitle("More genres") }
                item(key = "more") {
                    FlowRow(Modifier.fillMaxWidth().padding(horizontal = Margin), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        chips.forEach { g ->
                            SuggestionChip(onClick = { playGenre(g.genre) }, label = { Text(g.genre); Text("  ${g.songs}", color = MaterialTheme.colorScheme.onSurfaceVariant) })
                        }
                    }
                }
            }
        }
    }
}

/** A bubble on the map: its genre, songs, middle (x, y), and size, in dp. */
private class Bubble(val genre: String, val songs: UInt, var x: Float, var y: Float, val size: Float)

/**
 * The bubbles on a map `w` × `h` (dp), as on the computers: each at its genre's place, then 200
 * passes nudging each overlapping pair apart to a 4 dp gap, kept inside the map, clear of the
 * corner words.
 */
private fun layOut(spots: List<fyi.nnx.needle.core.GenreSpot>, biggest: Float, w: Float, h: Float, scale: Float): List<Bubble> {
    val b = spots.map { g ->
        Bubble(g.genre, g.songs, w * (0.06f + g.x * 0.88f), h * (0.94f - g.y * 0.88f), scale * (40f + 120f * kotlin.math.sqrt(g.songs.toFloat() / biggest)))
    }
    repeat(200) {
        for (a in b.indices) for (c in a + 1 until b.size) {
            var dx = b[c].x - b[a].x
            var dy = b[c].y - b[a].y
            if (kotlin.math.abs(dy) < 1f) dy = if ((a + c) % 2 == 0) 6f else -6f
            if (kotlin.math.abs(dx) < 1f) dx = if (c % 2 == 0) 6f else -6f
            val gap = (b[a].size + b[c].size) / 2 + 4f
            val far = kotlin.math.sqrt(dx * dx + dy * dy)
            if (far < gap) {
                val ux = if (far > 0.01f) dx / far else 1f
                val uy = if (far > 0.01f) dy / far else 0f
                val push = (gap - far) / 2
                b[a].x -= ux * push; b[a].y -= uy * push
                b[c].x += ux * push; b[c].y += uy * push
            }
        }
        for (one in b) {
            val r = one.size / 2
            one.x = one.x.coerceIn(r + 4f, maxOf(r + 4f, w - r - 4f))
            one.y = one.y.coerceIn(r + 28f, maxOf(r + 28f, h - r - 28f))
        }
    }
    return b
}

/** A genre's colour, from its name as on the computers. */
private fun genreTone(genre: String, dark: Boolean): Color = Color.hsl(seedHue(genre.lowercase()), 0.55f, if (dark) 0.6f else 0.42f)

/** The map: taller than wide on a phone, as wide as a computer's on a tablet; a 28 dp card. */
@Composable
private fun GenreBubbles(spots: List<fyi.nnx.needle.core.GenreSpot>, biggest: Float, play: (String) -> Unit) {
    val dark = MaterialTheme.colorScheme.background.luminance() < 0.5f
    val ink = MaterialTheme.colorScheme.onSurface
    val faint = MaterialTheme.colorScheme.onSurfaceVariant
    val measurer = androidx.compose.ui.text.rememberTextMeasurer()
    val density = androidx.compose.ui.platform.LocalDensity.current
    BoxWithConstraints(Modifier.fillMaxWidth().padding(horizontal = Margin, vertical = 12.dp)) {
        val w = minOf(maxWidth, 980.dp).value
        val h = if (w >= 600f) (w * 0.62f).coerceIn(280f, 600f) else (w * 1.6f).coerceIn(300f, 760f)
        val scale = kotlin.math.sqrt(w * h / (980f * 600f)).coerceIn(0.6f, 1f)
        val bubbles = remember(spots, w, h) { layOut(spots, biggest, w, h, scale).sortedByDescending { it.size } }
        Box(
            Modifier
                .align(Alignment.Center)
                .width(w.dp)
                .height(h.dp)
                .clip(M3Corners.Card)
                .background(MaterialTheme.colorScheme.surfaceContainerLow)
                .semantics { contentDescription = "Genre map of ${count(spots.size, "genre")}" },
        ) {
            val corner = MaterialTheme.typography.labelSmall
            Text("Lively", style = corner, color = faint, modifier = Modifier.align(Alignment.TopStart).padding(start = 14.dp, top = 10.dp))
            Text("Calm", style = corner, color = faint, modifier = Modifier.align(Alignment.BottomStart).padding(start = 14.dp, bottom = 10.dp))
            Text("Dark", style = corner, color = faint, modifier = Modifier.align(Alignment.BottomStart).padding(start = 62.dp, bottom = 10.dp))
            Text("Bright", style = corner, color = faint, modifier = Modifier.align(Alignment.BottomEnd).padding(end = 14.dp, bottom = 10.dp))
            bubbles.forEach { one ->
                val d = one.size
                val tone = genreTone(one.genre, dark)
                // A seventh of the bubble (11 to 17), or smaller so the longest word fits on one line.
                val label = remember(one.genre, d) {
                    val words = one.genre.replace("-", "- ").split(' ').filter { it.isNotEmpty() }
                    var sp = (d / 7f).coerceIn(11f, 17f)
                    while (sp > 8f) {
                        val widest = words.maxOf { word ->
                            with(density) { measurer.measure(word, androidx.compose.ui.text.TextStyle(fontSize = sp.sp, fontWeight = FontWeight.SemiBold)).size.width.toDp().value }
                        }
                        if (widest <= d - 12f) break
                        sp -= 0.5f
                    }
                    sp
                }
                val many = one.genre.contains(' ') || one.genre.contains('-')
                Column(
                    Modifier
                        .offset(x = (one.x - d / 2).dp, y = (one.y - d / 2).dp)
                        .size(d.dp)
                        .clip(CircleShape)
                        .background(tone.copy(alpha = 0.22f))
                        .border(1.dp, tone.copy(alpha = 0.65f), CircleShape)
                        .clickable(onClickLabel = "Play ${one.genre}") { play(one.genre) }
                        .semantics(mergeDescendants = true) { contentDescription = "${one.genre}, ${count(one.songs.toInt(), "song")}" }
                        .padding(horizontal = 4.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.Center,
                ) {
                    Text(one.genre, fontSize = label.sp, lineHeight = (label * 1.15f).sp, fontWeight = FontWeight.SemiBold, color = ink, textAlign = TextAlign.Center, maxLines = if (many) 2 else 1, overflow = TextOverflow.Clip)
                    if (d > 74f) Text(count(one.songs.toInt(), "song"), style = MaterialTheme.typography.labelSmall, color = faint, maxLines = 1)
                }
            }
        }
    }
}

/** The genre cloud (words) or bubbles (circles by family), drawn where the core placed them. A tap plays a genre. */
@Composable
private fun GenreArt(art: org.json.JSONObject, cloud: Boolean, play: (String, List<String>) -> Unit) {
    val items = art.optJSONArray("items") ?: return
    val height = art.optDouble("height", 1.0).toFloat()
    val dark = MaterialTheme.colorScheme.background.luminance() < 0.5f
    BoxWithConstraints(Modifier.fillMaxWidth().padding(horizontal = Margin, vertical = 8.dp)) {
        val scale = maxWidth.value
        Box(Modifier.fillMaxWidth().height((height * scale).dp)) {
            for (i in 0 until items.length()) {
                val item = items.getJSONObject(i)
                val genre = item.optString("genre")
                val spellings = item.optJSONArray("spellings")?.let { a -> List(a.length()) { a.optString(it) } } ?: listOf(genre)
                val hue = item.optDouble("hue").toFloat()
                val tone = Color.hsv(hue, if (dark) 0.5f else 0.65f, if (dark) 0.85f else 0.55f)
                val x = item.optDouble("x").toFloat() * scale
                val y = item.optDouble("y").toFloat() * scale
                val size = item.optDouble("size").toFloat() * scale
                if (cloud) {
                    val font = size.coerceAtLeast(6f)
                    Box(
                        Modifier
                            .layout { measurable, constraints ->
                                val p = measurable.measure(constraints.copy(minWidth = 0, maxWidth = Int.MAX_VALUE))
                                layout(p.width, p.height) { p.place((x.dp.roundToPx() - p.width / 2), (y.dp.roundToPx() - p.height / 2)) }
                            }
                            .clickable(onClickLabel = "Play shuffled") { play(genre, spellings) },
                    ) {
                        Text(genre, color = tone, fontSize = font.sp, fontWeight = FontWeight.Bold, maxLines = 1, softWrap = false, lineHeight = font.sp)
                    }
                } else {
                    Box(
                        Modifier
                            .offset((x - size).dp, (y - size).dp)
                            .size((size * 2).dp)
                            .clip(CircleShape)
                            .background(tone.copy(alpha = 0.9f))
                            .semantics { contentDescription = genre }
                            .clickable(onClickLabel = "Play shuffled") { play(genre, spellings) },
                        contentAlignment = Alignment.Center,
                    ) {
                        val font = minOf((size * 0.32f).coerceIn(8f, 20f), size * item.optDouble("fit", 0.3).toFloat())
                        if (font >= 7f) Text(
                            genre,
                            color = if (dark) Color.Black.copy(alpha = 0.8f) else Color.White,
                            fontSize = font.sp,
                            fontWeight = FontWeight.SemiBold,
                            textAlign = TextAlign.Center,
                            maxLines = 2,
                            lineHeight = (font * 1.1f).sp,
                            modifier = Modifier.width((size * 1.6f).dp),
                        )
                    }
                }
            }
        }
    }
}

// ---------- The record crate

/**
 * Flip through the albums like records in a box: one at the front, the ones behind leaning back;
 * a swipe flips to the next. In a new order each time. Under it the front record's name and Play.
 */
@Composable
fun CrateScreen() {
    val nav = LocalNav.current
    val albumsLoad = rememberLoaded { albums().shuffled() }
    val albums by albumsLoad
    val list = albums.orEmpty()
    M3Page("Record crate") { padding ->
        Column(Modifier.fillMaxSize().padding(top = padding.calculateTopPadding())) {
            if (albums != null && list.isEmpty()) QuietLine("No albums yet.")
            if (list.isEmpty()) return@Column
            val pager = rememberPagerState { list.size }
            val scope = rememberCoroutineScope()
            // The crate in its own space, clipped to it: the records behind never reach the words.
            BoxWithConstraints(Modifier.weight(1f).fillMaxWidth().clipToBounds()) {
                val side = minOf(maxWidth * 0.78f, maxHeight * 0.55f, 420.dp)
                VerticalPager(
                    state = pager,
                    contentPadding = PaddingValues(
                        top = minOf(24.dp, maxHeight - side),
                        bottom = (maxHeight - side - 24.dp).coerceAtLeast(0.dp),
                    ),
                    pageSpacing = -(side * 0.82f),
                    beyondViewportPageCount = 4,
                    modifier = Modifier.fillMaxSize(),
                ) { page ->
                    val album = list[page]
                    Box(
                        Modifier
                            .fillMaxWidth()
                            .graphicsLayer {
                                // Behind the front record, each leans back and sinks a little; the
                                // ones flipped past fall forward and fade.
                                val offset = (pager.currentPage - page) + pager.currentPageOffsetFraction
                                val behind = (-offset).coerceAtLeast(0f)
                                val past = offset.coerceAtLeast(0f)
                                rotationX = -12f * behind.coerceAtMost(4f) + 60f * past.coerceAtMost(1f)
                                cameraDistance = 14f * density
                                transformOrigin = androidx.compose.ui.graphics.TransformOrigin(0.5f, 1f)
                                scaleX = 1f - 0.04f * behind.coerceAtMost(4f)
                                scaleY = scaleX
                                alpha = 1f - past.coerceAtMost(1f)
                            }
                            .zIndex(-page.toFloat()),
                        contentAlignment = Alignment.TopCenter,
                    ) {
                        Cover(
                            album.artwork,
                            album.title + album.artist,
                            Modifier
                                .size(side)
                                .shadow(18.dp, M3Corners.BigCover)
                                .clickable(onClickLabel = "Open ${album.title}") {
                                    if (page == pager.currentPage) nav.open(Route.AlbumPage(album)) else scope.launch { pager.animateScrollToPage(page) }
                                },
                            M3Corners.BigCover,
                        )
                    }
                }
            }
            val front = list.getOrNull(pager.currentPage)
            if (front != null) Column(
                Modifier
                    .fillMaxWidth()
                    .padding(horizontal = Margin)
                    .padding(top = 12.dp, bottom = 16.dp + LocalBarRoom.current),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text(front.title.ifBlank { "Unknown album" }, style = MaterialTheme.typography.titleLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(front.artist, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.primary, maxLines = 1)
                Spacer(Modifier.height(12.dp))
                Button(onClick = {
                    NeedleApp.instance.scope.launch(kotlinx.coroutines.Dispatchers.IO) {
                        runCatching { NeedleApp.instance.core.albumSongs(front.key).map { it.id } }.getOrNull()?.let { playSongs(it) }
                    }
                }, modifier = Modifier.widthIn(min = 140.dp).height(52.dp)) {
                    Icon(Icons.Rounded.PlayArrow, null); Spacer(Modifier.width(8.dp)); Text("Play")
                }
                Text("${pager.currentPage + 1} of ${list.size}", style = MaterialTheme.typography.labelMedium.tabular, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 8.dp))
            }
        }
    }
}
