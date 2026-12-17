package fyi.nnx.needle.m3e.search

import fyi.nnx.needle.m3e.library.MusicShelf
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SuggestionChip
import androidx.compose.material3.Text
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.CatalogueGroup
import fyi.nnx.needle.core.CatalogueSource
import fyi.nnx.needle.core.LyricHit
import fyi.nnx.needle.core.RecentSearch
import fyi.nnx.needle.core.SearchBest
import fyi.nnx.needle.core.SearchFound
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.m3e.CoverTheme
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.LocalReduceMotion
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.kit.FadingChipRow
import fyi.nnx.needle.m3e.kit.LocalBarRoom
import fyi.nnx.needle.m3e.kit.M3FilterChip
import fyi.nnx.needle.m3e.kit.M3Page
import fyi.nnx.needle.m3e.library.AlbumTile
import fyi.nnx.needle.m3e.library.ArtistTile
import fyi.nnx.needle.m3e.library.Cover
import fyi.nnx.needle.m3e.library.BrowseTile
import fyi.nnx.needle.m3e.library.Margin
import fyi.nnx.needle.m3e.library.RowPlaceholder
import fyi.nnx.needle.m3e.library.SectionTitle
import fyi.nnx.needle.m3e.library.SongRow
import fyi.nnx.needle.m3e.library.rememberPlayingId
import fyi.nnx.needle.m3e.pages.SourceAlbumShelf
import fyi.nnx.needle.m3e.pages.SourceArtistTile
import fyi.nnx.needle.m3e.pages.SourcePlaylistTile
import fyi.nnx.needle.m3e.pages.SourceVideoShelf
import fyi.nnx.needle.ui.BrowseBy
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.SearchAnswer
import fyi.nnx.needle.ui.SearchKind
import fyi.nnx.needle.ui.SourceAnswers
import fyi.nnx.needle.ui.Sources
import fyi.nnx.needle.ui.accountsKey
import fyi.nnx.needle.ui.asSong
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.countOf
import fyi.nnx.needle.ui.hasAny
import fyi.nnx.needle.ui.isPlayingAs
import fyi.nnx.needle.ui.keepSearch
import fyi.nnx.needle.ui.litText
import fyi.nnx.needle.ui.looksLikeRule
import fyi.nnx.needle.ui.nothing
import fyi.nnx.needle.ui.number
import fyi.nnx.needle.ui.plainSourceError
import fyi.nnx.needle.ui.playSongs
import fyi.nnx.needle.ui.playSourceSongs
import fyi.nnx.needle.ui.recentVersion
import fyi.nnx.needle.ui.rememberLoaded
import fyi.nnx.needle.ui.shownCover
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/*
 * The Search tab (drawing pages-real "Search"): a big rounded field, the kinds as a chip row that
 * fades at its edge, covers first (the top result, albums, artists), then songs and lyric hits
 * with the words lit. Empty: Recent, Rules, Browse by genre or decade. Then each source's group.
 */

/** The last search and what it found: back on the page, it shows at once. */
private var lastSearch: SearchAnswer? = null

/** A source group's parts opened with "All N" (source id + part). */
private class SourceParts { val expanded = mutableStateListOf<String>() }

/** Route.Search. */
@Composable
fun SearchScreen() {
    val nav = LocalNav.current
    var query by rememberSaveable { mutableStateOf("") }
    val keyboard = androidx.compose.ui.platform.LocalSoftwareKeyboardController.current
    val last = lastSearch?.takeIf { it.query == query }
    var answer by remember { mutableStateOf(last) }
    var kind by rememberSaveable { mutableStateOf(SearchKind.All) }
    var server by remember { mutableStateOf<Pair<ULong, List<Song>>?>(null) }
    // Search's rule chips (name, rule, name, rule…).
    val rules by rememberLoaded { ruleExamples().chunked(2).filter { it.size == 2 }.map { it[0] to it[1] } }
    val genres by rememberLoaded { genres() }
    val decadesLoad = rememberLoaded { decades() }
    val decades by decadesLoad
    val browseBy by BrowseBy.chosen.collectAsState()
    // Recent searches, read again after each change.
    val version = recentVersion.intValue
    val recent by produceState(emptyList<RecentSearch>(), version) {
        value = withContext(Dispatchers.IO) { runCatching { core.recentSearches(8u) }.getOrDefault(emptyList()) }
    }
    val playing = rememberPlayingId()
    LaunchedEffect(query) {
        delay(200)
        // The old results stay until the new ones are ready: no empty flash, no jump.
        answer = if (query.isBlank()) null else withContext(Dispatchers.IO) {
            runCatching { SearchAnswer(query, core.find(query, 50u), runCatching { core.search(query) }.getOrDefault(emptyList()), null) }
                .getOrElse { SearchAnswer(query, null, emptyList(), it.message ?: "This rule is not right.") }
        }
        lastSearch = answer
        // A kind with nothing in it now cannot stay chosen.
        answer?.found?.let { f -> if (f.countOf(kind) == 0) kind = SearchKind.All }
        // Music servers that search answer a moment later.
        server = null
        if (query.isNotBlank()) {
            val asked = withContext(Dispatchers.IO) { core.searchServers(query) }
            repeat(8) {
                delay(500)
                val found = withContext(Dispatchers.IO) { core.serverResults(asked) }
                if (found.isNotEmpty()) { server = asked to found; return@LaunchedEffect }
            }
        }
    }
    // The catalogue sources (Apple Music when signed in, plugins): one group each, once typing pauses.
    val answers = remember { SourceAnswers() }
    val parts = remember { SourceParts() }
    var sourceTick by remember { mutableIntStateOf(0) }
    val accounts = accountsKey()
    LaunchedEffect(query, accounts) {
        parts.expanded.clear()
        if (query.isBlank()) {
            answers.clear()
            sourceTick++
            return@LaunchedEffect
        }
        delay(350)
        val asked = Sources.searching(withContext(Dispatchers.IO) { runCatching { Sources.api.sources() }.getOrNull() } ?: Sources.list.value)
        val generation = answers.begin(asked, android.os.SystemClock.uptimeMillis())
        sourceTick++
        if (asked.isEmpty()) return@LaunchedEffect
        launch { delay(SourceAnswers.PLACE_AFTER_MS); sourceTick++ }
        val words = query
        asked.map { source ->
            launch {
                val group = withContext(Dispatchers.IO) { runCatching { Sources.api.searchSource(source.id, words) }.getOrNull() }
                if (group != null && answers.arrive(generation, group)) sourceTick++
                else if (group == null && answers.waiting.removeAll { it.id == source.id }) sourceTick++
            }
        }.forEach { it.join() }
    }
    val sourcesShown = remember(sourceTick) { answers.shown.toList() }
    val sourcesOut = remember(sourceTick) { answers.placeholders(android.os.SystemClock.uptimeMillis()) }
    val sourcesHave = sourcesShown.any { it.hasAny() } || sourcesOut.isNotEmpty() || answers.waiting.isNotEmpty()
    // Typing a smart rule (rating >= 4): what can come next, with the library's own names.
    val hints by produceState(emptyList<fyi.nnx.needle.core.Suggestion>(), query) {
        value = if (query.isBlank()) emptyList() else withContext(Dispatchers.IO) { runCatching { core.suggest(query, query.length.toUInt()) }.getOrDefault(emptyList()) }
    }
    val shown = answer.takeIf { query.isNotBlank() }
    val found = shown?.found
    val kinds = query.isNotBlank() && shown?.error == null && found?.nothing() != true
    val rule = shown?.let { looksLikeRule(it.query, hints.isNotEmpty()) } ?: false
    val state = rememberLazyListState()
    val compact = fyi.nnx.needle.ui.compactSearchInput()
    M3Page("Search", Modifier.imePadding(), hideHeading = compact) { padding ->
        Column(Modifier.fillMaxSize().padding(top = padding.calculateTopPadding())) {
            // The field and the kinds stay at the top while the results scroll.
            TextField(
                value = query,
                onValueChange = { query = it },
                placeholder = { Text("Songs, albums, artists, lyrics") },
                leadingIcon = { Icon(Icons.Rounded.Search, contentDescription = null) },
                trailingIcon = { if (query.isNotEmpty()) IconButton(onClick = { query = "" }) { Icon(Icons.Rounded.Close, contentDescription = "Clear") } },
                singleLine = true,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                // The results come as it is typed; the keyboard's Search keeps the words in Recent.
                keyboardActions = KeyboardActions(onSearch = {
                    if (query.isNotBlank()) keepSearch("words", query.trim())
                    keyboard?.hide()
                }),
                shape = RoundedCornerShape(28.dp),
                colors = TextFieldDefaults.colors(
                    focusedIndicatorColor = Color.Transparent,
                    unfocusedIndicatorColor = Color.Transparent,
                    focusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                    unfocusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                ),
                modifier = Modifier.fillMaxWidth().padding(horizontal = Margin).heightIn(min = 56.dp),
            )
            if (!compact && hints.isNotEmpty()) FadingChipRow(Modifier.padding(top = 8.dp)) {
                hints.forEach { h ->
                    SuggestionChip(
                        onClick = { query = query.substring(0, h.start.toInt()) + h.insert + query.substring(h.end.toInt().coerceAtMost(query.length)) },
                        label = { Text(h.label) },
                    )
                }
            }
            if (!compact && kinds) FadingChipRow(Modifier.padding(top = 8.dp)) {
                SearchKind.entries.forEach { k ->
                    val n = found?.countOf(k)
                    if (n == null || n > 0) M3FilterChip(if (n != null) "${k.label} ${number(n.toLong())}" else k.label, kind == k, { kind = k })
                }
            }
            LazyColumn(
                Modifier.weight(1f).fillMaxWidth(),
                state = state,
                contentPadding = PaddingValues(top = 8.dp, bottom = padding.calculateBottomPadding() + 16.dp),
            ) {
                if (query.isBlank()) {
                    recentPart(recent) { query = it }
                    rulesPart(rules.orEmpty()) { query = it }
                    browsePart(genres.orEmpty(), decades.orEmpty(), browseBy, decadesLoad.loading) { query = it }
                } else {
                    shown?.let { a -> results(a, kind, { kind = it }, rules.orEmpty(), { query = it }, recent, rule, playing, serverHas = server != null || sourcesHave) }
                    // Also when the library itself has nothing: the server's songs are the answer then.
                    if (kind == SearchKind.All || kind == SearchKind.Songs) server?.let { (asked, list) ->
                        item(key = "server-title") { SectionTitle("On your server") }
                        items(list.size, key = { "server-$it-" + list[it].id }) { i ->
                            SongRow(list[i], playing = playing == list[i].id) {
                                core.playServerSongs(asked, i.toUInt())
                                NeedleApp.instance.openPlayer.tryEmit(Unit)
                            }
                        }
                    }
                    // One group per catalogue source, under the library's own results.
                    if (kind == SearchKind.All) sourceGroups(sourcesShown, sourcesOut, parts, shown?.query?.takeUnless { rule })
                }
            }
        }
    }
}

/** A result opened or played from Search is kept in Recent. */
private fun openKept(nav: fyi.nnx.needle.m3e.M3Nav, route: Route) {
    when (route) {
        is Route.Artist -> keepSearch("artist", route.name)
        is Route.AlbumPage -> keepSearch("album", route.album.key)
        else -> Unit
    }
    nav.open(route)
}

private fun changeRecent(work: fyi.nnx.needle.core.Needle.() -> Unit) {
    NeedleApp.instance.scope.launch(Dispatchers.IO) {
        runCatching { core.work() }
        withContext(Dispatchers.Main) { recentVersion.intValue++ }
    }
}

/** A song from Search: kept, then played with the songs around it. */
private fun playFound(songs: List<Song>, i: Int) {
    keepSearch("song", songs[i].id)
    playSongs(songs.map { it.id }, i)
}

// ---------- Before typing: Recent, Rules, Browse

/** Recent: words searched for and results opened from Search, newest first, each with a ×. */
private fun LazyListScope.recentPart(recent: List<RecentSearch>, onWords: (String) -> Unit) {
    if (recent.isEmpty()) return
    item(key = "recent-title") { SectionTitle("Recent", action = { TextButton(onClick = { changeRecent { clearSearches() } }) { Text("Clear") } }) }
    items(recent.take(8), key = { "recent-" + it.kind + it.key }) { r -> RecentRow(r, onWords) }
}

@Composable
private fun RecentRow(r: RecentSearch, onWords: (String) -> Unit) {
    val nav = LocalNav.current
    val song = r.song
    val album = r.album
    val artist = r.artist
    val photo by rememberLoaded(artist?.name, cache = false) { artist?.let { artistPhoto(it.name) } }
    val (name, line) = when {
        song != null -> song.title to "Song · ${song.artist}"
        album != null -> album.title.ifBlank { "Unknown album" } to "Album · ${album.artist}"
        artist != null -> artist.name.ifBlank { "Unknown artist" } to "Artist"
        else -> r.key to "You searched for this"
    }
    Row(
        Modifier
            .fillMaxWidth()
            .clickable {
                when {
                    r.kind == "words" -> onWords(r.key)
                    song != null -> { keepSearch("song", song.id); playSongs(listOf(song.id)) }
                    album != null -> openKept(nav, Route.AlbumPage(album))
                    artist != null -> openKept(nav, Route.Artist(artist.name))
                }
            }
            .heightIn(min = 64.dp)
            .padding(start = Margin, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        when {
            song != null -> Cover(song.shownCover, song.album + song.artist, Modifier.size(48.dp), M3Corners.Thumb)
            album != null -> Cover(album.artwork, album.title + album.artist, Modifier.size(48.dp), M3Corners.Thumb)
            artist != null -> Cover(photo ?: artist.artwork, artist.name, Modifier.size(48.dp), CircleShape)
            else -> Box(Modifier.size(48.dp).clip(CircleShape).background(MaterialTheme.colorScheme.surfaceContainerHigh), contentAlignment = Alignment.Center) {
                Icon(Icons.Rounded.History, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        Column(Modifier.weight(1f)) {
            Text(name, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(line, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        IconButton(onClick = { changeRecent { forgetSearch(r.kind, r.key) } }) {
            Icon(Icons.Rounded.Close, contentDescription = "Remove from Recent", tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(20.dp))
        }
    }
}

/** Rules: each chip puts its rule in the field. One line that scrolls sideways. */
private fun LazyListScope.rulesPart(rules: List<Pair<String, String>>, onRule: (String) -> Unit) {
    if (rules.isEmpty()) return
    item(key = "rules-title") { SectionTitle("Rules") }
    item(key = "rules") {
        FadingChipRow { rules.forEach { (name, rule) -> SuggestionChip(onClick = { onRule(rule) }, label = { Text(name) }) } }
    }
}

/**
 * Browse: the genres with the most songs (6), or the decades (8, newest first), as tiles in
 * their cover's colours, two across. Genres | Decades at the end of the title.
 */
private fun LazyListScope.browsePart(
    genres: List<fyi.nnx.needle.core.Genre>,
    decades: List<fyi.nnx.needle.core.Decade>,
    by: BrowseBy,
    decadesLoading: Boolean,
    onRule: (String) -> Unit,
) {
    val list = genres.sortedByDescending { it.songs }.take(6)
    val years = decades.take(8)
    val byDecade = when {
        list.isEmpty() -> true
        years.isEmpty() -> false
        else -> by == BrowseBy.Decades
    }
    if (by == BrowseBy.Decades && decadesLoading) return
    if (list.isEmpty() && years.isEmpty()) return
    item(key = "browse-title") {
        val nav = LocalNav.current
        SectionTitle("Browse", action = {
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (list.isNotEmpty() && years.isNotEmpty()) fyi.nnx.needle.m3e.kit.ConnectedGroup(
                    BrowseBy.entries.map { it.label },
                    if (byDecade) 1 else 0,
                    { BrowseBy.choose(BrowseBy.entries[it]) },
                    fill = false,
                )
                if (!byDecade && genres.size > list.size) TextButton(onClick = { nav.open(Route.Genres) }) { Text("All") }
            }
        })
    }
    val tiles: List<Triple<String, String?, () -> Unit>> = if (byDecade) years.map { d -> Triple(d.label, d.artwork, { onRule(d.rule) }) }
    else list.map { g -> Triple(g.name.ifBlank { "No genre" }, g.artwork, {}) }
    tiles.chunked(2).forEachIndexed { row, pair ->
        item(key = "browse-$byDecade-$row") {
            val nav = LocalNav.current
            Row(Modifier.fillMaxWidth().padding(horizontal = Margin, vertical = 6.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                pair.forEachIndexed { i, (name, art, go) ->
                    val genre = if (byDecade) null else list[row * 2 + i].name
                    BrowseTile(name, art, Modifier.weight(1f)) { if (genre != null) nav.open(Route.Genre(genre)) else go() }
                }
                if (pair.size == 1) Spacer(Modifier.weight(1f))
            }
        }
    }
}

/** A genre or decade: its name on its cover's colour, the cover small at the corner. */
// ---------- The results

/**
 * All: the top result, Albums and Artists (covers first), Songs (5), In the lyrics (3); a part
 * with nothing is left out. Each other kind shows all of its kind. Nothing: a note, then Rules
 * and Recent; a rule with an error: its error, then Rules.
 */
private fun LazyListScope.results(
    answer: SearchAnswer,
    kind: SearchKind,
    onKind: (SearchKind) -> Unit,
    rules: List<Pair<String, String>>,
    onRule: (String) -> Unit,
    recent: List<RecentSearch>,
    rule: Boolean,
    playing: String?,
    serverHas: Boolean,
) {
    answer.error?.let { error ->
        item(key = "error") { Text(error, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(horizontal = Margin + 4.dp, vertical = 12.dp)) }
        rulesPart(rules, onRule)
        return
    }
    val found = answer.found ?: run { items(5) { RowPlaceholder() }; return }
    if (found.nothing()) {
        if (serverHas) return
        item(key = "nothing") { NothingFor(answer.query) }
        rulesPart(rules, onRule)
        recentPart(recent, onRule)
        return
    }
    // A rule's words are not lit: they are not in the names.
    val lit = answer.query.takeUnless { rule }
    val songs = answer.songs
    when (kind) {
        SearchKind.All -> allResults(found, lit, onKind, playing, answer.query)
        SearchKind.Songs -> {
            item(key = "songs-line") {
                Row(Modifier.fillMaxWidth().padding(start = Margin + 4.dp, end = Margin, top = 4.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(count(found.songCount.toInt().coerceAtLeast(songs.size), "song"), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
                    FilledTonalButton(onClick = { playSongs(songs.map { it.id }.shuffled()) }, enabled = songs.isNotEmpty()) {
                        Icon(Icons.Rounded.Shuffle, null, Modifier.size(18.dp)); Spacer(Modifier.width(6.dp)); Text("Shuffle")
                    }
                }
            }
            items(songs.size, key = { "song-$it-" + songs[it].id }) { i -> SongRow(songs[i], playing = playing == songs[i].id, lit = lit) { playFound(songs, i) } }
        }
        SearchKind.Albums -> {
            found.albums.chunked(2).forEachIndexed { row, pair ->
                item(key = "albums-$row") {
                    val nav = LocalNav.current
                    Row(Modifier.fillMaxWidth().padding(horizontal = Margin, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        pair.forEach { a -> AlbumTile(a, Modifier.weight(1f), M3Corners.Card) { openKept(nav, Route.AlbumPage(a)) } }
                        if (pair.size == 1) Spacer(Modifier.weight(1f))
                    }
                }
            }
        }
        SearchKind.Artists -> {
            found.artists.chunked(3).forEachIndexed { row, three ->
                item(key = "artists-$row") {
                    val nav = LocalNav.current
                    Row(Modifier.fillMaxWidth().padding(horizontal = Margin, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        three.forEach { a -> ArtistTile(a, Modifier.weight(1f)) { openKept(nav, Route.Artist(a.name)) } }
                        repeat(3 - three.size) { Spacer(Modifier.weight(1f)) }
                    }
                }
            }
        }
        SearchKind.Lyrics -> items(found.lyrics.size, key = { "lyric-$it-" + found.lyrics[it].song.id }) { i ->
            LyricHitRow(found.lyrics[i], answer.query, playing == found.lyrics[i].song.id)
        }
    }
}

private fun LazyListScope.allResults(found: SearchFound, lit: String?, onKind: (SearchKind) -> Unit, playing: String?, query: String) {
    val best = found.best
    if (best != null) item(key = "best-" + (best.album?.key ?: best.artist?.name ?: best.song?.id)) { TopResult(best, lit) }
    if (found.albums.isNotEmpty()) {
        item(key = "albums-title") { SectionTitle("Albums", onMore = { onKind(SearchKind.Albums) }, moreLabel = "All ${number(found.albumCount.toLong())}") }
        item(key = "albums") {
            val nav = LocalNav.current
            LazyRow(contentPadding = PaddingValues(horizontal = Margin), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                items(found.albums, key = { it.key }) { a -> AlbumTile(a, Modifier.width(148.dp)) { openKept(nav, Route.AlbumPage(a)) } }
            }
        }
    }
    if (found.artists.isNotEmpty()) {
        item(key = "artists-title") { SectionTitle("Artists") }
        item(key = "artists") {
            val nav = LocalNav.current
            LazyRow(contentPadding = PaddingValues(horizontal = Margin), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                items(found.artists, key = { it.name }) { a -> ArtistTile(a, Modifier.width(104.dp)) { openKept(nav, Route.Artist(a.name)) } }
            }
        }
    }
    val five = found.songs.take(5)
    if (five.isNotEmpty()) {
        item(key = "songs-title") { SectionTitle("Songs", onMore = { onKind(SearchKind.Songs) }, moreLabel = "All ${number(found.songCount.toLong())}") }
        items(five.size, key = { "song-" + five[it].id }) { i -> SongRow(five[i], playing = playing == five[i].id, lit = lit) { playFound(five, i) } }
    }
    val lyrics = found.lyrics.take(3)
    if (lyrics.isNotEmpty()) {
        item(key = "lyrics-title") { SectionTitle("In the lyrics", onMore = { onKind(SearchKind.Lyrics) }, moreLabel = "All ${number(found.lyricCount.toLong())}") }
        items(lyrics.size, key = { "lyric-" + lyrics[it].song.id }) { i -> LyricHitRow(lyrics[i], query, playing == lyrics[i].song.id) }
    }
}

/**
 * The best match, as a card in the accent's container (the cover first): its cover (a circle for
 * an artist), what it is, its name with the words lit, its line, Play and Shuffle.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun TopResult(best: SearchBest, lit: String?) {
    val nav = LocalNav.current
    val scope = rememberCoroutineScope()
    val song = best.song
    val album = best.album
    val artist = best.artist
    val photo by rememberLoaded(artist?.name, cache = false) { artist?.let { artistPhoto(it.name) } }
    val art = when {
        album != null -> album.artwork
        artist != null -> photo ?: artist.artwork
        else -> song?.shownCover
    }
    val kind = when {
        album != null -> "Album"
        artist != null -> "Artist"
        else -> "Song"
    }
    val name = when {
        album != null -> album.title.ifBlank { "Unknown album" }
        artist != null -> artist.name.ifBlank { "Unknown artist" }
        else -> song?.title.orEmpty()
    }
    val detail = when {
        album != null -> listOfNotNull(album.artist.ifBlank { null }, album.year.takeIf { it > 0 }?.toString(), album.songs.takeIf { it > 0u }?.let { count(it.toInt(), "song") })
        artist != null -> listOfNotNull(artist.songs.takeIf { it > 0u }?.let { count(it.toInt(), "song") }, artist.albums.takeIf { it > 0u }?.let { count(it.toInt(), "album") })
        else -> listOfNotNull(song?.artist?.ifBlank { null }, song?.album?.ifBlank { null })
    }.joinToString(" · ")
    val go: () -> Unit = {
        when {
            album != null -> openKept(nav, Route.AlbumPage(album))
            artist != null -> openKept(nav, Route.Artist(artist.name))
            song != null -> { keepSearch("song", song.id); playSongs(listOf(song.id)) }
        }
    }
    val play: (Boolean) -> Unit = { shuffled ->
        when {
            album != null -> keepSearch("album", album.key)
            artist != null -> keepSearch("artist", artist.name)
            song != null -> keepSearch("song", song.id)
        }
        scope.launch {
            val ids = withContext(Dispatchers.IO) {
                runCatching {
                    when {
                        album != null -> core.albumSongs(album.key).map { it.id }
                        artist != null -> core.artistSongs(artist.name).map { it.id }
                        else -> listOfNotNull(song?.id)
                    }
                }.getOrDefault(emptyList())
            }
            if (ids.isNotEmpty()) playSongs(if (shuffled) ids.shuffled() else ids)
        }
    }
    CoverTheme(art) {
        val scheme = MaterialTheme.colorScheme
        Row(
            Modifier
                .padding(horizontal = Margin, vertical = 8.dp)
                .widthIn(max = 720.dp)
                .fillMaxWidth()
                .clip(M3Corners.Card)
                .background(scheme.primaryContainer)
                .combinedClickable(onClick = go)
                .padding(16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Cover(art, name, Modifier.size(96.dp), if (artist != null && album == null) CircleShape else M3Corners.Cover)
            Column(Modifier.weight(1f)) {
                Text(kind.uppercase(), style = MaterialTheme.typography.labelMedium, color = scheme.onPrimaryContainer.copy(alpha = 0.75f))
                // One clear colour: the cover scheme's primary is too close to its container to read.
                Text(name, style = MaterialTheme.typography.titleLarge, color = scheme.onPrimaryContainer, maxLines = 2, overflow = TextOverflow.Ellipsis)
                if (detail.isNotEmpty()) Text(detail, style = MaterialTheme.typography.bodyMedium, color = scheme.onPrimaryContainer.copy(alpha = 0.8f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                Row(Modifier.padding(top = 10.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(onClick = { play(false) }, contentPadding = PaddingValues(horizontal = 16.dp)) { Icon(Icons.Rounded.PlayArrow, null, Modifier.size(18.dp)); Spacer(Modifier.width(4.dp)); Text("Play") }
                    if (song == null) FilledTonalButton(onClick = { play(true) }, contentPadding = PaddingValues(horizontal = 14.dp)) { Icon(Icons.Rounded.Shuffle, "Shuffle", Modifier.size(18.dp)) }
                }
            }
        }
    }
}

/** A line of a song's lyrics that holds the words, the words lit; the song under it. A tap plays it. */
@Composable
private fun LyricHitRow(hit: LyricHit, query: String, playing: Boolean) {
    val lit = MaterialTheme.colorScheme.primary
    Row(
        Modifier
            .fillMaxWidth()
            .clickable { keepSearch("song", hit.song.id); playSongs(listOf(hit.song.id)) }
            .padding(horizontal = Margin + 4.dp, vertical = 10.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(litText("“" + hit.line.trim() + "”", query, lit), style = MaterialTheme.typography.titleMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
            Row(Modifier.padding(top = 6.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Cover(hit.song.shownCover, hit.song.album + hit.song.artist, Modifier.size(20.dp), RoundedCornerShape(6.dp))
                Text("${hit.song.title} · ${hit.song.artist}", style = MaterialTheme.typography.bodyMedium, color = if (playing) lit else MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

/** Nothing found: a round sign, the words, and what to try. */
@Composable
private fun NothingFor(query: String) {
    Column(Modifier.fillMaxWidth().padding(start = 30.dp, end = 30.dp, top = 40.dp, bottom = 4.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Box(Modifier.size(72.dp).clip(CircleShape).background(MaterialTheme.colorScheme.secondaryContainer), contentAlignment = Alignment.Center) {
            Icon(Icons.Rounded.Search, contentDescription = null, tint = MaterialTheme.colorScheme.onSecondaryContainer, modifier = Modifier.size(32.dp))
        }
        Text("Nothing for “${query.trim()}”", style = MaterialTheme.typography.titleLarge, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 14.dp))
        Text("Look at the spelling. Or search with a rule.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 4.dp))
    }
}

// ---------- The sources' groups

/**
 * One group for each source that answered, after the library's results: its name, then Songs
 * (5, or all), Albums, Artists, Playlists and Videos as shelves. A source still out shows quiet
 * rows once 300 ms have passed.
 */
private fun LazyListScope.sourceGroups(shown: List<CatalogueGroup>, waiting: List<CatalogueSource>, parts: SourceParts, lit: String?) {
    shown.forEach { group ->
        val id = group.source.id
        item(key = "src-head-$id") { SectionTitle(group.source.name, detail = if (group.source.streamOnly) "Streaming" else "From your sources") }
        group.error?.let { error ->
            item(key = "src-error-$id") { Text(plainSourceError(group.source.name, error), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = Margin + 4.dp, vertical = 8.dp)) }
            return@forEach
        }
        if (!group.hasAny()) {
            item(key = "src-none-$id") { Text("Nothing on ${group.source.name} for this.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = Margin + 4.dp, vertical = 8.dp)) }
            return@forEach
        }
        if (group.songs.isNotEmpty()) {
            val all = "$id/songs" in parts.expanded
            val list = if (all) group.songs else group.songs.take(5)
            val rows = list.map { it.asSong() }
            items(list.size, key = { "src-song-$id-$it-${list[it].key}" }) { i ->
                val playingNow = NeedleApp.instance.playback.collectAsState().value?.current
                SongRow(rows[i], playing = playingNow?.isPlayingAs(list[i]) == true, lit = lit) { playSourceSongs(group.songs, i) }
            }
            if (group.songs.size > 5) item(key = "src-songs-more-$id") {
                TextButton(onClick = { if (all) parts.expanded.remove("$id/songs") else parts.expanded.add("$id/songs") }, modifier = Modifier.padding(start = Margin - 4.dp)) {
                    Text(if (all) "Fewer songs" else "All ${group.songs.size} songs")
                }
            }
        }
        if (group.albums.isNotEmpty()) {
            item(key = "src-albums-title-$id") { SectionTitle("Albums", detail = group.source.name) }
            item(key = "src-albums-$id") { SourceAlbumShelf(group.albums) }
        }
        if (group.artists.isNotEmpty()) {
            item(key = "src-artists-title-$id") { SectionTitle("Artists", detail = group.source.name) }
            item(key = "src-artists-$id") {
                MusicShelf(112.dp) { side ->
                    items(group.artists) { item -> SourceArtistTile(item, Modifier.width(side), lit) }
                }
            }
        }
        if (group.playlists.isNotEmpty()) {
            item(key = "src-playlists-title-$id") { SectionTitle("Playlists", detail = group.source.name) }
            item(key = "src-playlists-$id") {
                MusicShelf(148.dp) { side ->
                    items(group.playlists) { item -> SourcePlaylistTile(item, Modifier.width(side), lit) }
                }
            }
        }
        if (group.videos.isNotEmpty()) item(key = "src-videos-$id") { SourceVideoShelf("Videos", group.videos) }
    }
    waiting.filter { p -> shown.none { it.source.id == p.id } }.forEach { source ->
        item(key = "src-wait-${source.id}") {
            Column {
                SectionTitle(source.name)
                repeat(4) { RowPlaceholder() }
            }
        }
    }
}
