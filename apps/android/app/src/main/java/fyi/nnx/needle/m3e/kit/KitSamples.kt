package fyi.nnx.needle.m3e.kit

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.Palette
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.tabular

/**
 * Every kit part once, with made-up words (nothing from the listener's library): a reference
 * for the helpers, and what Home shows until Home is built. Not part of the design.
 */
@Composable
fun KitSamples(padding: PaddingValues) {
    var kind by remember { mutableIntStateOf(1) }
    var chip by remember { mutableIntStateOf(0) }
    var heart by remember { mutableStateOf(true) }
    var shuffle by remember { mutableStateOf(false) }
    var repeat by remember { mutableStateOf(false) }
    var playing by remember { mutableStateOf(true) }
    var speed by remember { mutableFloatStateOf(1.25f) }
    var covers by remember { mutableStateOf(true) }
    var music by remember { mutableStateOf(false) }
    var sheet by remember { mutableStateOf(false) }
    LazyColumn(contentPadding = padding, verticalArrangement = Arrangement.spacedBy(12.dp)) {
        item { Label("Connected group") }
        item { ConnectedGroup(listOf("Playlists", "Albums", "Artists", "Songs"), kind, { kind = it }, Modifier.padding(horizontal = 16.dp)) }
        item { Label("Chip row") }
        item {
            FadingChipRow {
                listOf("All", "Songs", "Albums", "Artists", "Playlists", "In lyrics").forEachIndexed { i, label ->
                    M3FilterChip(label, chip == i, { chip = i })
                }
            }
        }
        item { Label("Toggles, Play") }
        item {
            Row(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                SquareToggle(heart, { heart = it }, Icons.Rounded.FavoriteBorder, "Favorite", checkedIcon = Icons.Rounded.Favorite)
                SquareToggle(shuffle, { shuffle = it }, Icons.Rounded.Shuffle, "Shuffle")
                SquareToggle(repeat, { repeat = it }, Icons.Rounded.Repeat, "Repeat")
                MorphPlayButton(playing, { playing = !playing })
            }
        }
        item { Label("Slider") }
        item {
            Row(Modifier.padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("×" + "%.2f".format(speed), style = MaterialTheme.typography.titleMedium.tabular, modifier = Modifier.padding(end = 12.dp))
                M3Slider(speed, { speed = it }, Modifier.weight(1f), valueRange = 0.5f..2f, steps = 5, thick = true)
            }
        }
        item { SettingsGroup("Settings group") {
            switchRow(Icons.Rounded.Palette, "Colours from covers", "Albums, playlists, artists", covers) { covers = it }
            switchRow(Icons.Rounded.AutoAwesome, "Colours from the music", "The whole app takes the song's colours", music) { music = it }
            linkRow(Icons.Rounded.Tune, "Tool sheet", "Opens the shared sheet") { sheet = true }
        } }
        item { Label("Covers") }
        item {
            Row(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                CoverImage(null, Modifier.size(120.dp))
                ArtistCircle(null, "Hana Mori", Modifier.size(96.dp))
                CookieCover(null, Modifier.size(96.dp))
            }
        }
        item { Label("Rows") }
        item { TonalRow("Paper Lanterns", subtitle = "Hana Mori", playing = true, onClick = {}, leading = { CoverImage(null, Modifier.size(48.dp), M3Corners.Thumb) }) }
        items(24) { i ->
            TonalRow("Song ${i + 1}", subtitle = "Made-up artist", picked = i == 2, onClick = {}, leading = { CoverImage(null, Modifier.size(48.dp), M3Corners.Thumb) })
        }
        item { Spacer(Modifier.height(8.dp)) }
    }
    if (sheet) ToolSheetHost({ sheet = false }) {
        ToolSheet("Speed", "%.2f".format(speed).trimEnd('0').trimEnd('.') + "×", onReset = { speed = 1f }) {
            M3Slider(speed, { speed = it }, Modifier.fillMaxWidth(), valueRange = 0.5f..2f, steps = 5, thick = true)
            ConnectedGroup(listOf("0.75", "1.0", "1.25", "1.5", "2.0"), listOf(0.75f, 1f, 1.25f, 1.5f, 2f).indexOf(speed), { speed = listOf(0.75f, 1f, 1.25f, 1.5f, 2f)[it] }, check = false)
            FilledTonalButton(onClick = { sheet = false }, modifier = Modifier.fillMaxWidth()) { Text("Done") }
        }
    }
}

@Composable
private fun Label(text: String) {
    Text(text, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(start = 28.dp, top = 8.dp))
}
