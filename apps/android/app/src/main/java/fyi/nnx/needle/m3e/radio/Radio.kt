package fyi.nnx.needle.m3e.radio

import fyi.nnx.needle.m3e.library.MusicShelf
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.ui.unit.Dp
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ShowChart
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.BubbleChart
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Needle
import fyi.nnx.needle.core.Ranked
import fyi.nnx.needle.m3e.CoverTheme
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.kit.M3Page
import fyi.nnx.needle.m3e.kit.pressSquash
import fyi.nnx.needle.m3e.library.Cover
import fyi.nnx.needle.m3e.library.Margin
import fyi.nnx.needle.m3e.library.SectionTitle
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.StartStation
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.playSongs
import fyi.nnx.needle.ui.rememberLoaded
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.startedFrom
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

/** Plays a mix, shuffled; the songs are read off the main thread. */
fun playMix(ids: Needle.() -> List<String>) {
    NeedleApp.instance.scope.launch(Dispatchers.IO) {
        val list = runCatching { core.ids() }.getOrElse { showMessage(it.message ?: "Could not play these songs"); return@launch }
        if (list.isEmpty()) showMessage("Nothing to play yet") else playSongs(list.shuffled())
    }
}

/** Starts radio from a song: it first, then songs that flow from it. */
fun startStation(id: String, title: String) {
    showMessage("Starting radio from $title…")
    NeedleApp.instance.scope.launch(Dispatchers.IO) {
        runCatching { core.startRadio(id) }
            .onSuccess { startedFrom.value = null; NeedleApp.instance.openPlayer.tryEmit(Unit) }
            .onFailure { showMessage(it.message ?: "Could not start the radio") }
    }
}

/**
 * Your station (Radio's card, Home's tile): from the songs played most of late, or any song when
 * nothing has played yet; the first that can start one.
 */
fun startYourStationNow() {
    showMessage("Tuning in…")
    NeedleApp.instance.scope.launch(Dispatchers.IO) {
        val top = runCatching { core.stats(30u).topSongs.mapNotNull { it.songId } }.getOrDefault(emptyList())
        val any = runCatching { core.songs().randomOrNull()?.id }.getOrNull()
        val started = (top + listOfNotNull(any)).firstOrNull { runCatching { core.startRadio(it) }.isSuccess }
        if (started == null) showMessage("Add music first") else {
            startedFrom.value = StartStation
            NeedleApp.instance.openPlayer.tryEmit(Unit)
        }
    }
}

private class MixCover(val path: String?, val seed: String)

private class Mix(val title: String, val detail: String, val icon: ImageVector, val enabled: Boolean = true, val strong: Boolean = false, val onClick: () -> Unit)

/**
 * Route.Radio: the Radio tab (drawing pages-real "Radio"). Your station is the one big card, in
 * its seed song's colours, with Start; the quick mixes two across; then a station for each song
 * you play most.
 */
@Composable
fun RadioScreen() {
    val nav = LocalNav.current
    val seedsLoad = rememberLoaded { stats(90u).topSongs.filter { it.songId != null } }
    val seeds by seedsLoad
    val total by rememberLoaded { songCount() }
    val loved by rememberLoaded { favorites().size }
    M3Page("Radio") { padding ->
        LazyColumn(Modifier.fillMaxSize(), contentPadding = padding) {
            item { YourStation(seeds?.firstOrNull(), seedsLoad.loading) }
            item { SectionTitle("Quick mixes") }
            item {
                val lovedCount = loved ?: 0
                MixGrid(
                    listOf(
                        Mix("Shuffle all", total?.let { count(it.toInt(), "song") } ?: "", Icons.Rounded.Shuffle, strong = true) { playMix { songs().map { it.id } } },
                        Mix("Favorites", if (lovedCount > 0) "${count(lovedCount, "song")}, shuffled" else "Heart songs to fill it", Icons.Rounded.Favorite, enabled = lovedCount > 0) {
                            playMix { favorites().map { it.id } }
                        },
                        Mix("New to you", "Added lately, shuffled", Icons.Rounded.AutoAwesome) { playMix { home().added.take(12).flatMap { albumSongs(it.key) }.map { it.id } } },
                        Mix("Genre map", "Tap a genre to play it", Icons.Rounded.BubbleChart) { nav.open(Route.MoodMap) },
                        Mix("Your listening", "Top songs and artists", Icons.AutoMirrored.Rounded.ShowChart) { nav.open(Route.History) },
                    ),
                )
            }
            val list = seeds
            when {
                list == null -> item { Spacer(Modifier.height(24.dp)) }
                list.isNotEmpty() -> {
                    item { SectionTitle("Stations from your favorites", detail = "Each starts with the song, then songs that flow from it") }
                    item {
                        MusicShelf { side ->
                            items(list.take(12), key = { it.songId.orEmpty() }) { seed -> StationTile(seed, side) }
                        }
                    }
                }
                else -> item {
                    Column(Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                        Box(Modifier.size(64.dp).clip(CircleShape).background(MaterialTheme.colorScheme.primaryContainer), contentAlignment = Alignment.Center) {
                            Icon(Icons.Rounded.Radio, null, tint = MaterialTheme.colorScheme.onPrimaryContainer)
                        }
                        Text("Stations come from what you play", style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(top = 16.dp))
                        Text(
                            "Play some music, and a station for each song you play most shows here. Any song's menu can start one too: Start radio.",
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            textAlign = TextAlign.Center,
                            modifier = Modifier.padding(top = 6.dp),
                        )
                    }
                }
            }
        }
    }
}

/**
 * Your station: the one big card, in the colours of the song it starts from (rule 4), its cover
 * washing in from the right; "From <song>", the artist "and music like it", and Start.
 */
@Composable
private fun YourStation(seed: Ranked?, loading: Boolean) {
    CoverTheme(seed?.artwork) {
        val scheme = MaterialTheme.colorScheme
        val interaction = remember { androidx.compose.foundation.interaction.MutableInteractionSource() }
        Box(
            Modifier
                .padding(horizontal = Margin, vertical = 8.dp)
                .fillMaxWidth()
                .heightIn(min = 184.dp)
                .pressSquash(interaction, 0.02f)
                .clip(M3Corners.Card)
                .background(scheme.primaryContainer)
                .clickable(interaction, androidx.compose.material3.ripple(), enabled = !loading, role = Role.Button, onClickLabel = "Start your station") { startYourStationNow() }
                .semantics { contentDescription = seed?.let { "Your station, from ${it.title} by ${it.artist}" } ?: "Your station" },
        ) {
            Cover(seed?.artwork, (seed?.album.orEmpty()) + (seed?.artist ?: "Needle"), Modifier.matchParentSize(), androidx.compose.ui.graphics.RectangleShape)
            Box(Modifier.matchParentSize().background(Brush.horizontalGradient(0f to scheme.primaryContainer, 0.5f to scheme.primaryContainer.copy(alpha = 0.94f), 0.72f to scheme.primaryContainer.copy(alpha = 0.78f), 1f to scheme.primaryContainer.copy(alpha = 0.08f))))
            Column(Modifier.align(Alignment.CenterStart).padding(20.dp).fillMaxWidth(0.75f)) {
                Text("YOUR STATION", style = MaterialTheme.typography.labelMedium, color = scheme.onPrimaryContainer.copy(alpha = 0.8f))
                Text(
                    seed?.let { "From ${it.title}" } ?: "From anything in your library",
                    style = MaterialTheme.typography.headlineSmall,
                    color = scheme.onPrimaryContainer,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    seed?.let { "${it.artist}, and music like it" } ?: "Needle picks a song to start",
                    style = MaterialTheme.typography.bodyMedium,
                    color = scheme.onPrimaryContainer.copy(alpha = 0.85f),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Button(
                    onClick = ::startYourStationNow,
                    enabled = !loading,
                    modifier = Modifier.padding(top = 14.dp).heightIn(min = 48.dp),
                    colors = ButtonDefaults.buttonColors(containerColor = scheme.primary, contentColor = scheme.onPrimary),
                ) {
                    Icon(Icons.Rounded.PlayArrow, null, Modifier.size(20.dp))
                    Spacer(Modifier.width(6.dp))
                    Text("Start")
                }
            }
        }
    }
}

/** The quick mixes, two across: a tonal tile with its sign; Shuffle all is the strong one. */
@Composable
private fun MixGrid(mixes: List<Mix>) {
    BoxWithConstraints(Modifier.fillMaxWidth().padding(horizontal = Margin)) {
        val across = when {
            maxWidth >= 850.dp -> 5
            maxWidth >= 492.dp -> 3
            maxWidth >= 260.dp -> 2
            else -> 1
        }
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            mixes.chunked(across).forEach { row ->
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    row.forEach { mix -> MixTile(mix, Modifier.weight(1f)) }
                }
            }
        }
    }
}

@Composable
private fun MixTile(mix: Mix, modifier: Modifier) {
    val scheme = MaterialTheme.colorScheme
    val interaction = remember { androidx.compose.foundation.interaction.MutableInteractionSource() }
    val container = if (mix.strong) scheme.primaryContainer else scheme.surfaceContainer
    val ink = if (mix.strong) scheme.onPrimaryContainer else scheme.onSurface
    Column(
        modifier
            .pressSquash(interaction)
            .clip(RoundedCornerShape(20.dp))
            .background(container)
            .clickable(interaction, androidx.compose.material3.ripple(), enabled = mix.enabled, role = Role.Button, onClick = mix.onClick)
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Icon(mix.icon, null, tint = if (mix.strong) ink else scheme.primary)
        Column {
            Text(mix.title, style = MaterialTheme.typography.titleSmall, color = ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(mix.detail, style = MaterialTheme.typography.bodySmall, color = ink.copy(alpha = 0.75f), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** A station from one song: its cover with a small Radio mark; a tap starts it. */
@Composable
private fun StationTile(seed: Ranked, side: Dp) {
    val interaction = remember { androidx.compose.foundation.interaction.MutableInteractionSource() }
    Column(
        Modifier
            .width(side)
            .pressSquash(interaction, 0.03f)
            .clip(RoundedCornerShape(20.dp))
            .clickable(interaction, androidx.compose.material3.ripple(), role = Role.Button) { seed.songId?.let { startStation(it, seed.title) } }
            .semantics(mergeDescendants = true) { contentDescription = "${seed.title} radio, by ${seed.artist}" },
    ) {
        Box {
            Cover(seed.artwork, seed.album + seed.artist, Modifier.size(side))
            Row(
                Modifier.align(Alignment.BottomStart).padding(8.dp).clip(CircleShape).background(MaterialTheme.colorScheme.surfaceContainerHigh.copy(alpha = 0.92f)).padding(horizontal = 8.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Icon(Icons.Rounded.Radio, null, Modifier.size(12.dp))
                Text("Radio", style = MaterialTheme.typography.labelSmall)
            }
        }
        Text(seed.title, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp, start = 2.dp))
        Text(seed.artist, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(start = 2.dp, bottom = 4.dp))
    }
}
