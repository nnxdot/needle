package fyi.nnx.needle.m3e.settings

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Alarm
import androidx.compose.material.icons.rounded.AllInclusive
import androidx.compose.material.icons.rounded.DataSaverOn
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.OpenInFull
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.SwapHoriz
import androidx.compose.material.icons.rounded.Widgets
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.ImeAction
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.TileAction
import fyi.nnx.needle.WakeAlarm
import fyi.nnx.needle.core.PlaybackSettings
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.kit.SettingsGroup
import fyi.nnx.needle.ui.OffWithUsb
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.Tool
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.isTv
import fyi.nnx.needle.ui.rememberLoaded
import fyi.nnx.needle.ui.restNote
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.soundToolsOff
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Settings › Playback: between songs, the alarm and the tile, choosing a song, when Up next ends, radio. */
@Composable
internal fun PlaybackPage(padding: PaddingValues) {
    var settings by remember { mutableStateOf<PlaybackSettings?>(null) }
    LaunchedEffect(Unit) { settings = withContext(Dispatchers.IO) { runCatching { core.playbackSettings() }.getOrNull() } }
    val app by NeedleApp.instance.app.collectAsState()
    val more by NeedleApp.instance.more.collectAsState()
    val s = settings ?: return
    fun save(next: PlaybackSettings) {
        settings = next
        saveInBackground { core.setPlaybackSettings(next) }
    }
    val nav = LocalNav.current
    val context = LocalContext.current
    // Shown as off, and kept: they apply again when Needle's USB driver lets go.
    val off = soundToolsOff()
    val crossfadeRests = restNote(Tool.Crossfade)
    val measured by rememberLoaded(s.soundAnalysis) { measured() }
    val tv = isTv()
    SettingsList(padding) {
        // Only where this device shows a video's picture; a plain row above the first group.
        if (fyi.nnx.needle.video.VideoClock.offered()) item {
            var lowData by remember { mutableStateOf(runCatching { core.videoQuality().lowData }.getOrDefault(false)) }
            SettingsGroup(null) {
                switchRow(Icons.Rounded.DataSaverOn, "Low data mode", "Smaller video pictures, to use less data", lowData) { on ->
                    runCatching { core.setLowDataMode(on) }
                    lowData = runCatching { core.videoQuality().lowData }.getOrDefault(on)
                }
            }
        }
        item {
            var fade by remember(s.crossfade) { mutableFloatStateOf(s.crossfade) }
            SettingsGroup("Between songs") {
                sliderRow(
                    Icons.Rounded.SwapHoriz, "Crossfade",
                    if (off || fade < 0.5f) "Off" else "${fade.toInt()} s",
                    if (off) 0f else fade, 0f..12f, steps = 11,
                    subtitle = if (off) OffWithUsb else crossfadeRests ?: "Songs overlap; albums stay gapless",
                    enabled = !off,
                    onChange = { fade = it },
                    onDone = { save(s.copy(crossfade = fade)) },
                )
                // A dependent row: only while there is a crossfade to time.
                if (fade >= 0.5f) dependentSwitchRow("Smart mixes", if (off) OffWithUsb else "Fades where the music ends, in whole bars", more.smartMix && !off, enabled = !off) { on ->
                    NeedleApp.instance.updateMore { it.copy(smartMix = on) }
                }
                val loudness = when {
                    !s.replayGain -> 0
                    s.albumGain -> 2
                    else -> 1
                }
                choiceRow(
                    Icons.Rounded.GraphicEq, "Even out loudness",
                    if (off) OffWithUsb else "From the songs' ReplayGain tags. Album keeps an album's quiet and loud songs as made.",
                    listOf("Off", "Song", "Album"), if (off) 0 else loudness, enabled = !off,
                ) { i -> save(s.copy(replayGain = i > 0, albumGain = i == 2)) }
            }
        }
        // Android's own: the alarm and the Quick Settings tile. Not on a TV.
        if (!tv) item {
            val alarm = remember { WakeAlarm.read(context) }
            var tile by remember { mutableStateOf(TileAction.read(context)) }
            val tiles = listOf("mix" to "Smart mix", "shuffle" to "Shuffle all", "sleep" to "Sleep 30 min")
            SettingsGroup("Alarm and tile") {
                linkRow(
                    Icons.Rounded.Alarm, "Wake up to music", "A playlist or a smart mix as your alarm",
                    trailing = { Text(if (alarm.on) WakeAlarm.timeText(context, alarm) else "Off") },
                ) { nav.open(Route.Alarm) }
                choiceRow(Icons.Rounded.Widgets, "Quick Settings tile", "What it plays with nothing to go on with", tiles.map { it.second }, tiles.indexOfFirst { it.first == tile }.coerceAtLeast(0)) { i ->
                    tile = tiles[i].first
                    TileAction.set(context, tile)
                }
            }
        }
        item {
            SettingsGroup("When you choose a song") {
                switchRow(Icons.Rounded.OpenInFull, "Open the player on play", "Shown as soon as a song starts", app.openPlayerOnPlay) { on ->
                    NeedleApp.instance.updateApp { it.copy(openPlayerOnPlay = on) }
                }
                switchRow(Icons.Rounded.Shuffle, "Shuffle stays on", "Shuffle turns on and off; the song goes on", more.shuffleStays) { on ->
                    NeedleApp.instance.updateMore { it.copy(shuffleStays = on) }
                    // Turned off while shuffle is on: back to the list's own order.
                    if (!on) NeedleApp.instance.scope.launch(Dispatchers.IO) {
                        if (runCatching { core.playback().shuffle }.getOrDefault(false)) runCatching { core.setShuffle(false) }
                    }
                }
            }
        }
        item {
            SettingsGroup("When Up next ends") {
                expandRow(Icons.Rounded.AllInclusive, "When the queue runs out", "Songs that match a search", s.autoplayQuery.ifBlank { "Off" }) {
                    var query by remember(s.autoplayQuery) { mutableStateOf(s.autoplayQuery) }
                    // Checked off the main thread as it is typed.
                    val problem by produceState<String?>(null, query) {
                        value = if (query.isBlank()) null else withContext(Dispatchers.IO) {
                            runCatching { if (core.isRule(query)) core.checkRule(query) else null }.getOrNull()
                        }
                    }
                    val keep = { if (query != s.autoplayQuery && problem == null) { save(s.copy(autoplayQuery = query.trim())); showMessage("Saved") } }
                    TextField(
                        query, { query = it },
                        label = { Text("Search") },
                        placeholder = { Text("rating >= 4") },
                        singleLine = true,
                        isError = problem != null,
                        supportingText = { Text(problem ?: "Leave it empty to stop when Up next ends.") },
                        trailingIcon = { if (query != s.autoplayQuery && problem == null) TextButton(onClick = keep) { Text("Save") } },
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                        keyboardActions = KeyboardActions(onDone = { keep() }),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }
        }
        item {
            SettingsGroup("Radio") {
                switchRow(
                    Icons.Rounded.Radio, "Measure songs for radio",
                    measured?.let { m -> if (m.size == 2 && m[1] > 0u) "${m[0]} of ${m[1]} measured" else null } ?: "How each song sounds, read on this phone",
                    s.soundAnalysis,
                ) { save(s.copy(soundAnalysis = it)) }
            }
        }
    }
}
