package fyi.nnx.needle.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.ui.graphics.Color
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Sort
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.automirrored.rounded.CallSplit
import androidx.compose.material.icons.rounded.Collections
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.Restore
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.foundation.layout.offset
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Artist
import kotlinx.coroutines.launch

/** The orders the Artists list can take (the core's `artist_order`), as people see them. */
// The Mac's words (Pages.swift), the same in every app.
val ArtistOrders = listOf("name" to "A–Z", "most_played" to "Most played", "most_songs" to "Most songs", "recently_added" to "Newest")

/**
 * Sort and Only album artists for the Artists list: a menu from the sort button, as the other
 * lists' sorts. The choice is the core's, the same as the computer's.
 */
@Composable
fun ArtistSortButton() {
    val more by NeedleApp.instance.more.collectAsState()
    var open by remember { mutableStateOf(false) }
    Box {
        IconButton(onClick = { open = true }) { Icon(Icons.AutoMirrored.Rounded.Sort, contentDescription = "Sort: ${artistOrderLabel(more.artistOrder)}") }
        GlassMenu(expanded = open, onDismissRequest = { open = false }) {
            ArtistMenuItems { open = false }
            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
            val asList by LibraryView.artistsAsList.collectAsState()
            ViewChoices(asList, { open = false }, LibraryView::setArtists)
        }
    }
}

/** The words for an artist order, as the menu shows them. */
fun artistOrderLabel(id: String): String = (ArtistOrders.firstOrNull { it.first == id } ?: ArtistOrders.first()).second

/**
 * The artists' orders, Only album artists, and Hide Various Artists-only: the Artists page's sort
 * menu and the Library's order words both show these.
 */
@Composable
fun ArtistMenuItems(close: () -> Unit) {
    val more by NeedleApp.instance.more.collectAsState()
    ArtistOrders.forEach { (id, label) ->
        DropdownMenuItem(
            text = { Text(label) },
            trailingIcon = { if (id == more.artistOrder) Icon(Icons.Rounded.Check, null, tint = MaterialTheme.colorScheme.primary) },
            onClick = { close(); NeedleApp.instance.updateMore { it.copy(artistOrder = id) } },
        )
    }
    HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
    DropdownMenuItem(
        text = { Text("Only album artists") },
        trailingIcon = { if (more.albumArtistsOnly) Icon(Icons.Rounded.Check, null, tint = MaterialTheme.colorScheme.primary) },
        onClick = { close(); NeedleApp.instance.updateMore { it.copy(albumArtistsOnly = !it.albumArtistsOnly) } },
    )
    // The core leaves them out (artists_by reads the choice itself), as on the computer.
    DropdownMenuItem(
        text = { Text("Hide Various Artists-only") },
        trailingIcon = { if (more.hideCompilationArtists) Icon(Icons.Rounded.Check, null, tint = MaterialTheme.colorScheme.primary) },
        onClick = { close(); NeedleApp.instance.updateMore { it.copy(hideCompilationArtists = !it.hideCompilationArtists) } },
    )
}

/**
 * Every artist, in the order chosen: circles as many across as fit, or rows (Grid or List in the
 * sort menu). Ordered by name, an A–Z bar at the right edge jumps to a letter, tapped or slid
 * along; in another order, a quick scroll there jumps through the list. `above` sits over the
 * list (the Library's line with the count), given how many artists there are once known.
 */
@Composable
fun ArtistGrid(
    open: (Route) -> Unit,
    modifier: Modifier = Modifier,
    top: androidx.compose.ui.unit.Dp = 8.dp,
    above: (@Composable (count: Int?) -> Unit)? = null,
) {
    val more by NeedleApp.instance.more.collectAsState()
    val listLoad = rememberLoaded(more.artistOrder, more.albumArtistsOnly, more.hideCompilationArtists) { artistsBy("", more.artistOrder, more.albumArtistsOnly) }
    val loaded by listLoad
    val list = loaded.orEmpty()
    val state = rememberLazyGridState()
    val scope = rememberCoroutineScope()
    // The letters there are, each with the first artist filed under it.
    val letters = remember(list) {
        val firsts = LinkedHashMap<String, Int>()
        list.forEachIndexed { i, a -> firsts.putIfAbsent(a.letter, i) }
        firsts
    }
    val alphabetical = more.artistOrder == "name" && letters.size > 3
    val asList by LibraryView.artistsAsList.collectAsState()
    val rowsState = androidx.compose.foundation.lazy.rememberLazyListState()
    Column(modifier.fillMaxSize()) {
        above?.invoke(loaded?.size)
        Box(Modifier.weight(1f).fillMaxWidth()) {
            if (asList) {
                androidx.compose.foundation.lazy.LazyColumn(
                    Modifier.fillMaxSize(),
                    state = rowsState,
                    contentPadding = PaddingValues(end = if (alphabetical) 28.dp else 0.dp, top = top, bottom = 32.dp + LocalBottomInset.current),
                ) {
                    items(list.size, key = { list[it].name }) { i -> ArtistRow(list[i], Place(i, list.size), open) }
                }
            } else {
                LazyVerticalGrid(
                    columns = GridCells.Adaptive(104.dp),
                    state = state,
                    contentPadding = PaddingValues(start = 16.dp, end = if (alphabetical) 36.dp else 16.dp, top = top, bottom = 32.dp + LocalBottomInset.current),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalArrangement = Arrangement.spacedBy(LocalRows.current.grid),
                    modifier = Modifier.fillMaxSize(),
                ) {
                    items(list.size, key = { list[it].name }) { i -> ArtistTile(list[i], Modifier, open) }
                }
            }
            if (alphabetical) {
                AlphabetBar(
                    letters.keys.toList(),
                    Modifier.align(Alignment.CenterEnd).padding(end = 4.dp, bottom = LocalBottomInset.current),
                ) { letter ->
                    letters[letter]?.let { scope.launch { if (asList) rowsState.scrollToItem(it) else state.scrollToItem(it) } }
                }
            } else {
                val edge = Modifier.align(Alignment.TopEnd).padding(top = top, bottom = LocalBottomInset.current)
                if (asList) QuickScroll(rowsState, list.size, edge) else QuickScroll(state, list.size, edge)
            }
        }
    }
}

/**
 * The letters down the right edge: a tap jumps to one; sliding a finger along them jumps as it
 * goes, as a phone's contacts do. Each letter is its own button to TalkBack.
 */
@Composable
internal fun AlphabetBar(letters: List<String>, modifier: Modifier, onLetter: (String) -> Unit) {
    var height by remember { mutableIntStateOf(1) }
    var last by remember { mutableStateOf<String?>(null) }
    // Where the finger is, for the bubble beside the bar (as the quick scroll's).
    var finger by remember { androidx.compose.runtime.mutableFloatStateOf(0f) }
    fun at(y: Float) = letters[((y / height) * letters.size).toInt().coerceIn(0, letters.size - 1)]
    androidx.compose.foundation.layout.BoxWithConstraints(modifier) {
    // More letters than fit (A–Z with Korean consonants, kana rows, and 漢): every second or
    // third shows, the first and last always; sliding still reaches each one.
    val each = with(androidx.compose.ui.platform.LocalDensity.current) { MaterialTheme.typography.labelSmall.lineHeight.toDp() } + 2.dp
    val fit = ((maxHeight - 8.dp) / each).toInt().coerceAtLeast(2)
    val step = (letters.size + fit - 1) / fit
    val shown = if (step <= 1) letters else letters.filterIndexed { i, _ -> i % step == 0 || i == letters.size - 1 }
    last?.let { letter ->
        ScrollBubble(
            letter,
            Modifier
                .align(Alignment.TopEnd)
                .offset { androidx.compose.ui.unit.IntOffset(-(36.dp.roundToPx()), (finger - 50.dp.toPx()).toInt()) }
                .clearAndSetSemantics {},
        )
    }
    Column(
        Modifier
            .width(28.dp)
            .clip(RoundedCornerShape(14.dp))
            .onSizeChanged { height = it.height.coerceAtLeast(1) }
            .pointerInput(letters) {
                detectVerticalDragGestures(
                    onDragStart = { o -> finger = o.y; at(o.y).let { last = it; onLetter(it) } },
                    onDragEnd = { last = null },
                    onDragCancel = { last = null },
                ) { change, _ ->
                    finger = change.position.y
                    val l = at(change.position.y)
                    if (l != last) { last = l; onLetter(l) }
                }
            }
            .padding(vertical = 4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        shown.forEach { letter ->
            Text(
                letter,
                style = MaterialTheme.typography.labelSmall,
                fontWeight = if (letter == last) FontWeight.Bold else FontWeight.SemiBold,
                color = if (letter == last) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier
                    .clickable { onLetter(letter) }
                    .semantics { contentDescription = "Jump to $letter" }
                    .padding(vertical = 1.dp),
            )
        }
    }
    }
}

/** A name that joins several artists (the core decides; this only says when to offer the choice). */
private val JoinedName = Regex(""",|&|\+|/| x | and | feat\.? | ft\. | with | vs\.? """, RegexOption.IGNORE_CASE)

/** An artist's three pictures, as their page's menu names them. */
private val PictureKinds = listOf("photo" to "Photo", "banner" to "Wide picture", "logo" to "Logo")

/**
 * An artist's pictures, from the More button on their page: for the photo, the wide picture,
 * and the logo, Choose picture… (a file), Pick from fanart.tv (all of fanart.tv's choices), and
 * Reset (the automatic one again). A chosen picture is kept and never replaced.
 */
@Composable
fun ArtistPictures(name: String, shown: Boolean, onShown: (Boolean) -> Unit, onChanged: () -> Unit) {
    val refresh = { invalidateFileStamps(); onChanged() }
    // Kept on the artist's page, not in the sheet: the file picker answers after the sheet has gone.
    val context = androidx.compose.ui.platform.LocalContext.current
    var choosing by remember { mutableStateOf<String?>(null) }
    var fanart by remember { mutableStateOf<String?>(null) }
    // Which kinds have a picture of their own now (Reset only for those).
    val ownLoad = rememberLoaded(name, shown, cache = false) { PictureKinds.map { it.first }.filter { runCatching { ownArtistPicture(name, it) }.getOrNull() != null } }
    val own by ownLoad
    val pick = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.OpenDocument()) { uri ->
        val kind = choosing ?: return@rememberLauncherForActivityResult
        pickedFile(context, uri, { core.setArtistPicture(name, kind, it) }) { refresh(); showMessage("Picture kept for $name") }
    }
    // A joined artist name ("Simon & Garfunkel", "A, B & C"): the listener's choice (A10).
    val creditLoad = rememberLoaded(name, shown, cache = false) {
        val choice = runCatching { artistCreditChoice(name) }.getOrDefault("")
        val parts = runCatching { artistNames(name) }.getOrDefault(emptyList())
        choice to (parts.size >= 2 || choice.isNotEmpty() || JoinedName.containsMatchIn(name))
    }
    val credit by creditLoad
    if (shown) ActionSheet(null, name, "Pictures", { onShown(false) }) { act ->
        credit?.takeIf { it.second }?.let { (choice, _) ->
            Text("Artists", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(start = 16.dp, top = 8.dp))
            MenuGroup {
                val chosen = MaterialTheme.colorScheme.primary
                val plain = MaterialTheme.colorScheme.onSurface
                fun choose(next: String, said: String) = act {
                    NeedleApp.instance.scope.launch(kotlinx.coroutines.Dispatchers.IO) {
                        val done = runCatching { core.setArtistCreditChoice(name, next) }
                        kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Main) {
                            // The artist list is read again after it.
                            NeedleApp.instance.libraryChanged()
                            showMessage(done.fold({ said }, { it.message ?: "Could not change it" }))
                        }
                    }
                }
                MenuRow(Icons.AutoMirrored.Rounded.CallSplit, "Split into separate artists", if (choice == "separate") chosen else plain) { choose("separate", "Split into separate artists") }
                MenuRow(Icons.Rounded.Person, "This is one artist: $name", if (choice == "one") chosen else plain) { choose("one", "Kept as one artist") }
                MenuRow(Icons.Rounded.AutoAwesome, "Let Needle decide", if (choice.isEmpty()) chosen else plain) { choose("", "Needle decides") }
            }
        }
        PictureKinds.forEach { (kind, label) ->
            Text(label, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(start = 16.dp, top = 8.dp))
            MenuGroup {
                MenuRow(Icons.Rounded.Image, "Choose picture…") {
                    choosing = kind
                    act.after { tryOpen("file picker") { pick.launch(arrayOf("image/*")) } }
                }
                MenuRow(Icons.Rounded.Collections, "Pick from fanart.tv") { act.after { fanart = kind } }
                if (own.orEmpty().contains(kind)) {
                    MenuRow(Icons.Rounded.Restore, "Reset") {
                        act { offMain({ runCatching { core.resetArtistPicture(name, kind) } }, refresh) }
                    }
                }
            }
        }
    }
    fanart?.let { kind -> FanartPicker(name, kind, refresh) { fanart = null } }
}

/** All of fanart.tv's pictures of one kind for an artist, best first: a tap keeps one. */
@Composable
private fun FanartPicker(name: String, kind: String, onChanged: () -> Unit, onDismiss: () -> Unit) {
    val choicesLoad = rememberLoaded(name, kind, cache = false) { fanartChoices(name, kind) }
    val choices by choicesLoad
    var saving by remember { mutableStateOf(false) }
    GlassAlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(PictureKinds.firstOrNull { it.first == kind }?.second ?: "Picture") },
        text = {
            when {
                choicesLoad.loading -> Text("Looking on fanart.tv…")
                choices.isNullOrEmpty() -> Text("fanart.tv has no pictures of this kind for $name. Online lookups must be on.")
                else -> Column {
                androidx.compose.foundation.lazy.grid.LazyVerticalGrid(
                    columns = GridCells.Fixed(if (kind == "photo") 3 else 2),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                    modifier = Modifier.heightIn(max = 420.dp),
                ) {
                    val list = choices.orEmpty()
                    items(list.size) { i ->
                        val c = list[i]
                        coil3.compose.AsyncImage(
                            model = c.preview,
                            contentDescription = "Picture ${i + 1}",
                            contentScale = if (kind == "logo") androidx.compose.ui.layout.ContentScale.Fit else androidx.compose.ui.layout.ContentScale.Crop,
                            modifier = Modifier
                                .fillMaxWidth()
                                .aspectRatio(if (kind == "photo") 1f else if (kind == "logo") 2.6f else 1.78f)
                                .clip(RoundedCornerShape(8.dp))
                                // Grey behind logos (as on the computers): fanart.tv has white ones and black ones.
                                .background(if (kind == "logo") Color.hsl(0f, 0f, 0.42f) else MaterialTheme.colorScheme.surfaceContainerHighest)
                                .clickable(enabled = !saving) {
                                    saving = true
                                    var kept: Result<String>? = null
                                    offMain({ kept = runCatching { core.pickFanart(name, kind, c.url) } }) {
                                        kept?.onSuccess { showMessage("Picture kept for $name"); onChanged() }
                                            ?.onFailure { showMessage(it.message ?: "Could not keep that picture") }
                                        onDismiss()
                                    }
                                },
                        )
                    }
                }
                // The one shown may be the one in use: picking it again changes nothing.
                if (choices.orEmpty().size == 1) {
                    Text(
                        "This is the only one fanart.tv has of this artist. Choose picture… to use another.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(top = 10.dp),
                    )
                }
                }
            }
        },
        confirmButton = { androidx.compose.material3.TextButton(onClick = onDismiss) { Text("Close") } },
    )
}

/** Work off the main thread, then `then` on it. */
private fun offMain(work: () -> Unit, then: () -> Unit = {}) {
    NeedleApp.instance.scope.launch(kotlinx.coroutines.Dispatchers.Main) {
        kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { work() }
        then()
    }
}
