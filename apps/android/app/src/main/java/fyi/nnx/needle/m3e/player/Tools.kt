package fyi.nnx.needle.m3e.player

import androidx.compose.foundation.focusable
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import android.content.Context
import android.net.wifi.WifiManager
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.Cast
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.PhoneAndroid
import androidx.compose.material.icons.rounded.Remove
import androidx.compose.material.icons.rounded.Speaker
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Output
import fyi.nnx.needle.core.SoundSettings
import fyi.nnx.needle.core.SpeedPitch
import fyi.nnx.needle.m3e.NowPlaying
import fyi.nnx.needle.m3e.clock
import fyi.nnx.needle.m3e.kit.CheckSwitch
import fyi.nnx.needle.m3e.kit.ConnectedGroup
import fyi.nnx.needle.m3e.kit.FadingChipRow
import fyi.nnx.needle.m3e.kit.Haptics
import fyi.nnx.needle.m3e.kit.M3Slider
import fyi.nnx.needle.m3e.kit.ToolSheet
import fyi.nnx.needle.m3e.kit.ToolSheetHost
import fyi.nnx.needle.m3e.kit.rememberHaptic
import fyi.nnx.needle.m3e.tabular
import fyi.nnx.needle.ui.OffWithUsb
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.SettingsSection
import fyi.nnx.needle.ui.SleepShake
import fyi.nnx.needle.ui.VideoUi
import fyi.nnx.needle.ui.onComputer
import fyi.nnx.needle.ui.rememberSleepTimer
import fyi.nnx.needle.ui.restNote
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.soundToolsOff
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt
import fyi.nnx.needle.ui.Tool as RestTool

private val core get() = NeedleApp.instance.core

/**
 * The player's tool sheets (rule 8): the tools bar sets `LocalPlayerUi.current.tool`, and the
 * sheet for it opens here, in the song's colours. Every tool uses the shared [ToolSheet]: title
 * (and switch), one big value, Reset at the top, then the control. The More sheet, Add songs and
 * a lyric line's card are hosted here too.
 */
@Composable
internal fun ToolSheets(inPane: Boolean, inlineQueue: Boolean) {
    val ui = LocalPlayerUi.current
    val song = NowPlaying.rememberSong()
    val tool = ui.tool
    if (tool != null && !(inlineQueue && tool == Tool.UpNext)) {
        val close = { ui.tool = null }
        ToolSheetHost(onDismiss = close) {
            when (tool) {
                Tool.Speed -> SpeedPitchBody(close)
                Tool.Eq -> EqualizerBody(close)
                Tool.Sleep -> SleepTimerBody(close)
                Tool.UpNext -> UpNextBody(close)
                Tool.Speakers -> PlayOnBody(close)
                Tool.Loop -> if (song != null) LoopBody(song.id)
                Tool.Video -> SongOrVideoBody()
                // Lyrics is a look and Time the lyrics a page (the tools bar opens them).
                Tool.Lyrics, Tool.Timing -> Unit
            }
        }
    }
    if (song != null && ui.more) MoreSheet(song, inPane)
    if (ui.adding) AddSongsSheet()
    if (song != null) LyricCardSheet(song)
}

// ---------- Rows the sheets share

/** The shape of row [i] of [count] in a short group: big outer corners, small ones between. */
internal fun rowShape(i: Int, count: Int): Shape = when {
    count == 1 -> RoundedCornerShape(20.dp)
    i == 0 -> RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp, bottomStart = 6.dp, bottomEnd = 6.dp)
    i == count - 1 -> RoundedCornerShape(topStart = 6.dp, topEnd = 6.dp, bottomStart = 20.dp, bottomEnd = 20.dp)
    else -> RoundedCornerShape(6.dp)
}

/** A group of rows, 2 dp apart (rule 6). */
@Composable
internal fun RowGroup(content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(2.dp), content = content)
}

/** A switch row in a sheet: the words, and a switch with a check when on; the whole row toggles. */
@Composable
internal fun SheetSwitch(title: String, sub: String?, on: Boolean, shape: Shape, enabled: Boolean = true, change: (Boolean) -> Unit) {
    val haptic = rememberHaptic()
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 64.dp)
            .clip(shape)
            .background(MaterialTheme.colorScheme.surfaceContainerHigh)
            .toggleable(on, enabled = enabled, role = Role.Switch) { Haptics.toggle(haptic, it); change(it) }
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.bodyLarge)
            if (sub != null) Text(sub, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        CheckSwitch(on, null, enabled = enabled)
    }
}

/** A plain line under a sheet's value, in the quiet colour. */
@Composable
internal fun SheetNote(text: String, modifier: Modifier = Modifier) {
    Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = modifier)
}

/** A small label above a control ("Your speed buttons", "Pitch"), with what it is set to at its end. */
@Composable
internal fun ControlLabel(text: String, value: String? = null, action: (@Composable () -> Unit)? = null) {
    Row(Modifier.fillMaxWidth().heightIn(min = 32.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(text, style = MaterialTheme.typography.titleSmall, modifier = Modifier.weight(1f))
        action?.invoke()
        if (value != null) Text(value, style = MaterialTheme.typography.titleSmall.tabular, color = MaterialTheme.colorScheme.primary)
    }
}

// ---------- Speed and pitch

/**
 * Speed and pitch (calm2 "A tool open: Speed"): the speed big, a thick slider (0.5× to 2× in
 * steps of 0.05, a tick at each), your own speed buttons as one connected group (Edit: pick one,
 * − and + move it 0.05 past the others, Remove, + adds; 2 to 6 buttons, 1× stays), pitch −12 to
 * +12 semitones, Keep the pitch (on), Only for this song (off). Reset goes back to normal (the
 * core fades, keeping its place). Off with Bit-perfect USB, where nothing may change the sound.
 */
@Composable
fun SpeedPitchBody(onDone: () -> Unit) {
    val scope = rememberCoroutineScope()
    val haptic = rememberHaptic()
    var now by remember { mutableStateOf<SpeedPitch?>(null) }
    LaunchedEffect(Unit) { now = withContext(Dispatchers.IO) { runCatching { core.speedAndPitch() }.getOrNull() } }
    var presets by remember { mutableStateOf(listOf(0.75f, 1f, 1.25f, 1.5f, 2f)) }
    LaunchedEffect(Unit) { withContext(Dispatchers.IO) { runCatching { core.speedPresets() }.getOrNull() }?.let { presets = it } }
    var speed by remember { mutableFloatStateOf(1f) }
    var pitch by remember { mutableFloatStateOf(0f) }
    LaunchedEffect(now) { now?.let { speed = it.speed; pitch = it.semitones } }
    fun apply(change: (SpeedPitch) -> SpeedPitch) {
        val v = now ?: return
        val next = change(v)
        now = next
        scope.launch(Dispatchers.IO) { runCatching { core.setSpeedAndPitch(next) }.onFailure { showMessage(it.message ?: "Could not change the speed") } }
    }
    val v = now
    val off = soundToolsOff() || v != null && !v.available
    val changed = speed != 1f || pitch != 0f
    Column(Modifier.verticalScroll(rememberScrollState())) {
        ToolSheet(
            "Speed and pitch",
            speedName(speed),
            onReset = if (changed && !off) ({ speed = 1f; pitch = 0f; apply { it.copy(speed = 1f, semitones = 0f) } }) else null,
        ) {
            if (off) {
                SheetNote(OffWithUsb)
                return@ToolSheet
            }
            val enabled = v != null
            M3Slider(
                value = speed,
                onValueChange = {
                    val next = kotlin.math.round(it * 20) / 20f
                    if (next != speed) Haptics.tick(haptic)
                    speed = next
                },
                onValueChangeFinished = { apply { it.copy(speed = speed) } },
                valueRange = 0.5f..2f, valueLabel = { speedName(it) },
                thick = true,
                enabled = enabled,
                modifier = Modifier.semantics { contentDescription = "Speed"; stateDescription = speedName(speed) },
            )
            var editing by remember { mutableStateOf(false) }
            ControlLabel("Your speed buttons", action = {
                TextButton(onClick = { editing = !editing }, enabled = enabled) { Text(if (editing) "Done" else "Edit") }
            })
            SpeedButtons(presets, speed, enabled, editing, onPick = { p -> speed = p; apply { it.copy(speed = p) } }) { list ->
                presets = list
                scope.launch(Dispatchers.IO) { runCatching { core.setSpeedPresets(list) }.getOrNull()?.let { presets = it } }
            }
            val semis = kotlin.math.round(pitch).toInt()
            ControlLabel("Pitch", (if (semis > 0) "+" else "") + "$semis semitone" + if (kotlin.math.abs(semis) == 1) "" else "s")
            M3Slider(
                value = pitch,
                onValueChange = { pitch = kotlin.math.round(it) },
                onValueChangeFinished = { apply { it.copy(semitones = pitch) } },
                valueRange = -12f..12f, valueLabel = { "%+d st".format(it.roundToInt()) },
                steps = 23,
                enabled = enabled,
                modifier = Modifier.semantics { contentDescription = "Pitch" },
            )
            RowGroup {
                SheetSwitch("Keep the pitch", "Voices stay natural at any speed", v?.keepPitch ?: true, rowShape(0, 2), enabled) { on -> apply { it.copy(keepPitch = on) } }
                SheetSwitch("Only for this song", "The next song plays at 1×", v?.onlyThisSong ?: false, rowShape(1, 2), enabled) { on -> apply { it.copy(onlyThisSong = on) } }
            }
        }
    }
}

/**
 * The speed buttons as one connected group that fits its width. Editing, a press picks a button
 * (1× stays), − and + move it a step past the others (the core's rules, the same on every
 * system), Remove takes it away, and + adds one (up to 6).
 */
@Composable
private fun SpeedButtons(presets: List<Float>, speed: Float, enabled: Boolean, editing: Boolean, onPick: (Float) -> Unit, onChange: (List<Float>) -> Unit) {
    var picked by remember { mutableStateOf<Float?>(null) }
    LaunchedEffect(editing) { picked = null }
    val names = presets.map { speedName(it).removeSuffix("×") } + if (editing && presets.size < 6) listOf("+") else emptyList()
    val selected = if (editing) presets.indexOfFirst { p -> picked?.let { kotlin.math.abs(it - p) < 1e-4f } == true }
    else presets.indexOfFirst { kotlin.math.abs(speed - it) < 0.01f }
    ConnectedGroup(names, selected, { i ->
        if (!enabled) return@ConnectedGroup
        if (i == presets.size) {
            runCatching { core.speedPresetAdded(presets) }.getOrNull()?.let { added ->
                onChange((presets + added).sorted())
                picked = added
            }
        } else if (editing) {
            if (kotlin.math.abs(presets[i] - 1f) < 1e-4f) showMessage("1× stays") else picked = presets[i]
        } else onPick(presets[i])
    }, check = false)
    val value = picked
    AnimatedVisibility(editing && value != null, enter = fadeIn() + expandVertically(), exit = fadeOut() + shrinkVertically()) {
        val shown = value ?: 1f
        fun nudge(up: Boolean) {
            val next = runCatching { core.speedPresetStep(presets, shown, up) }.getOrDefault(shown)
            if (next == shown) return
            onChange(presets.map { if (kotlin.math.abs(it - shown) < 1e-4f) next else it }.sorted())
            picked = next
        }
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilledTonalIconButton(onClick = { nudge(false) }) { Icon(Icons.Rounded.Remove, "Slower") }
            Text(speedName(shown), style = MaterialTheme.typography.titleLarge.tabular, color = MaterialTheme.colorScheme.primary, textAlign = TextAlign.Center, modifier = Modifier.widthIn(min = 64.dp))
            FilledTonalIconButton(onClick = { nudge(true) }) { Icon(Icons.Rounded.Add, "Faster") }
            Spacer(Modifier.weight(1f))
            if (presets.size > 2) TextButton(onClick = {
                onChange(presets.filter { kotlin.math.abs(it - shown) > 1e-4f })
                picked = null
            }) { Text("Remove") }
        }
    }
}

// ---------- Equalizer

/**
 * The Equalizer (pages-real "A tool: Equalizer"): its switch; the preset's name big; Reset (to
 * Flat); the presets as a chip row that fades at its edge (yours first, then the core's: Flat,
 * Bass boost, Treble boost, Loudness, Vocal, ...; a change makes it "Custom"); the ten bands as
 * upright M3E sliders with a dashed 0 dB line; "Save as Yours" dim until a band changes. No
 * separate Bass boost slider (M3E.md "Decisions"). The rest (preamp, parametric bands, headphone
 * corrections) is in Settings › Sound.
 */
@Composable
fun EqualizerBody(onDone: () -> Unit) {
    val open = rememberOpenFromPlayer()
    var sound by remember { mutableStateOf<SoundSettings?>(null) }
    val presets = remember { runCatching { core.eqPresets() }.getOrDefault(emptyList()) }
    val freqs = remember { runCatching { core.eqBands() }.getOrDefault(emptyList()) }
    var mine by remember { mutableStateOf(runCatching { core.myPresets() }.getOrDefault(emptyList())) }
    LaunchedEffect(Unit) { sound = withContext(Dispatchers.IO) { runCatching { core.soundSettings() }.getOrNull() } }
    var touched by remember { mutableStateOf(false) }
    var naming by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    fun reload() {
        scope.launch {
            sound = withContext(Dispatchers.IO) { runCatching { core.soundSettings() }.getOrNull() }
            mine = withContext(Dispatchers.IO) { runCatching { core.myPresets() }.getOrDefault(emptyList()) }
        }
    }
    fun save(next: SoundSettings) {
        sound = next
        scope.launch(Dispatchers.IO) { runCatching { core.setSoundSettings(next) }.onFailure { showMessage(it.message ?: "Could not change the equalizer") } }
    }
    val s = sound
    val off = soundToolsOff()
    val rest = restNote(RestTool.Eq)
    Column(Modifier.verticalScroll(rememberScrollState())) {
        ToolSheet(
            "Equalizer",
            when {
                s == null -> ""
                off || !s.eq -> "Off"
                else -> s.preset.ifEmpty { "Custom" }
            },
            on = if (s != null && !off) s.eq else null,
            onToggle = { on -> s?.let { save(it.copy(eq = on)) } },
            onReset = if (s != null && !off && s.mode == "graphic" && (s.bands.any { it != 0f } || s.preamp != 0f)) ({
                val flat = presets.firstOrNull { it.name.equals("Flat", ignoreCase = true) }
                save(s.copy(preset = flat?.name ?: "Flat", preamp = flat?.preamp ?: 0f, bands = flat?.bands ?: s.bands.map { 0f }))
                touched = false
            }) else null,
        ) {
            if (s == null) return@ToolSheet
            if (off) SheetNote(OffWithUsb)
            if (rest != null) SheetNote(rest)
            if (s.mode == "parametric") {
                SheetNote("Your parametric equalizer is on (${s.parametric.size} bands). Its bands are changed in Settings › Sound.")
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilledTonalButton(onClick = { save(s.copy(mode = "graphic")) }, enabled = !off) { Text("Use ten bands") }
                    TextButton(onClick = { open(Route.SettingsPage(SettingsSection.Sound)) }) { Text("Settings › Sound") }
                }
                return@ToolSheet
            }
            FadingChipRow(contentPadding = androidx.compose.foundation.layout.PaddingValues(0.dp)) {
                mine.forEach { name ->
                    FilterChip(
                        selected = s.preset == name,
                        onClick = {
                            touched = false
                            scope.launch { withContext(Dispatchers.IO) { runCatching { core.usePreset(name) } }; reload() }
                        },
                        label = { Text(name, maxLines = 1) },
                        leadingIcon = { Icon(Icons.Rounded.Star, "Yours", Modifier.size(FilterChipDefaults.IconSize)) },
                        enabled = !off,
                    )
                }
                presets.forEach { preset ->
                    FilterChip(
                        selected = s.preset == preset.name,
                        onClick = { touched = false; save(s.copy(preset = preset.name, preamp = preset.preamp, bands = preset.bands)) },
                        label = { Text(preset.name, maxLines = 1) },
                        leadingIcon = if (s.preset == preset.name) ({ Icon(Icons.Rounded.Check, null, Modifier.size(FilterChipDefaults.IconSize)) }) else null,
                        enabled = !off,
                        colors = FilterChipDefaults.filterChipColors(
                            selectedContainerColor = MaterialTheme.colorScheme.primary,
                            selectedLabelColor = MaterialTheme.colorScheme.onPrimary,
                            selectedLeadingIconColor = MaterialTheme.colorScheme.onPrimary,
                        ),
                    )
                }
            }
            EqBands(s.bands, freqs, enabled = s.eq && !off) { changed ->
                touched = true
                save(s.copy(bands = changed, preset = "Custom"))
            }
            Button(
                onClick = { naming = true },
                enabled = touched && !off,
                modifier = Modifier.fillMaxWidth().height(56.dp),
            ) { Text("Save as Yours") }
            if (s.preset in mine) TextButton(onClick = {
                scope.launch(Dispatchers.IO) { runCatching { core.deletePreset(s.preset) } }
                mine = mine - s.preset
            }) { Text("Delete ${s.preset}") }
            TextButton(onClick = { open(Route.SettingsPage(SettingsSection.Sound)) }) { Text("More in Settings › Sound") }
        }
    }
    if (naming) {
        var name by remember { mutableStateOf(if ("Yours" in mine) "Yours ${mine.size + 1}" else "Yours") }
        AlertDialog(
            onDismissRequest = { naming = false },
            title = { Text("Save as a preset") },
            text = { OutlinedTextField(name, { name = it }, label = { Text("Name") }, singleLine = true) },
            confirmButton = {
                TextButton(enabled = name.isNotBlank(), onClick = {
                    naming = false
                    scope.launch {
                        withContext(Dispatchers.IO) { runCatching { core.savePreset(name.trim()) } }
                            .onSuccess { showMessage("Saved ${name.trim()}"); touched = false }
                            .onFailure { showMessage(it.message ?: "Could not save it") }
                        reload()
                    }
                }) { Text("Save") }
            },
            dismissButton = { TextButton(onClick = { naming = false }) { Text("Cancel") } },
        )
    }
}

/** "32", "1k", "16k": a band's frequency under it. */
private fun bandName(hz: Float): String = if (hz >= 1000f) (hz / 1000f).let { k -> if (k % 1f == 0f) "${k.toInt()}k" else "%.1fk".format(k) } else hz.roundToInt().toString()

/**
 * The ten bands, upright M3E sliders (−12 to +12 dB in half steps; a tick at each whole dB): a
 * rounded track each, filled from the dashed 0 dB line to the value, the handle a short bar with
 * a gap round it; labels centred under each band. A tap moves a band there; a drag follows.
 */
@Composable
private fun EqBands(gains: List<Float>, freqs: List<Float>, enabled: Boolean, onChange: (List<Float>) -> Unit) {
    var live by remember(gains) { mutableStateOf(gains) }
    val save by rememberUpdatedState(onChange)
    val haptic = rememberHaptic()
    val track = MaterialTheme.colorScheme.surfaceContainerHighest
    val accent = if (enabled) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface.copy(alpha = 0.38f)
    val line = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.6f)
    val gap = MaterialTheme.colorScheme.surfaceContainerLow
    Column {
        Box(Modifier.fillMaxWidth().height(220.dp)) {
            // The 0 dB line across all bands, dashed.
            Canvas(Modifier.fillMaxSize()) {
                val y = size.height / 2
                drawLine(line, Offset(0f, y), Offset(size.width, y), strokeWidth = 1.dp.toPx(), pathEffect = PathEffect.dashPathEffect(floatArrayOf(6.dp.toPx(), 5.dp.toPx())))
            }
            Row(Modifier.fillMaxSize()) {
                live.forEachIndexed { i, gain ->
                    var dragging by remember(gains, enabled) { mutableStateOf(false) }
                    var changeId by remember(enabled) { mutableStateOf(0) }
                    LaunchedEffect(changeId, dragging) {
                        if (changeId != 0 && !dragging) { delay(850); changeId = 0 }
                    }
                    fun set(v: Float) {
                        changeId++
                        val next = (kotlin.math.round(v * 2) / 2f).coerceIn(-12f, 12f)
                        if (next.toInt() != live[i].toInt() || (next % 1f == 0f && next != live[i])) Haptics.tick(haptic)
                        live = live.toMutableList().also { it[i] = next }
                    }
                    BoxWithConstraints(
                        Modifier
                            .weight(1f)
                            .fillMaxHeight()
                            .semantics {
                                contentDescription = freqs.getOrNull(i)?.let { f -> if (f >= 1000f) "${bandName(f)}Hz" else "${f.roundToInt()} Hz" } ?: "Band ${i + 1}"
                                stateDescription = "%+.1f dB".format(gain)
                                progressBarRangeInfo = ProgressBarRangeInfo(gain, -12f..12f, 47)
                                if (enabled) setProgress { v -> set(v); save(live); true }
                            }
                            .then(
                                if (!enabled) Modifier else Modifier
                                    .onKeyEvent { event ->
                                        if (event.type != KeyEventType.KeyDown) return@onKeyEvent false
                                        val step = when (event.key) {
                                            Key.DirectionUp -> 0.5f
                                            Key.DirectionDown -> -0.5f
                                            else -> return@onKeyEvent false
                                        }
                                        set(live[i] + step)
                                        save(live)
                                        true
                                    }
                                    .focusable()
                                    .pointerInput(i, gains) {
                                        detectTapGestures { p -> set(12f - p.y / size.height * 24f); save(live) }
                                    }
                                    .pointerInput(i, gains) {
                                        detectVerticalDragGestures(
                                            onDragStart = { dragging = true },
                                            onDragEnd = { dragging = false; save(live) },
                                            onDragCancel = { dragging = false; save(live) },
                                        ) { change, _ ->
                                            change.consume()
                                            set(12f - change.position.y / size.height * 24f)
                                        }
                                    },
                            ),
                        contentAlignment = Alignment.Center,
                    ) {
                        if (enabled && (dragging || changeId != 0)) {
                            fyi.nnx.needle.m3e.kit.ValueBubble("%+.1f dB".format(gain), (12f - gain) / 24f, clearance = 26.dp)
                        }
                        Canvas(Modifier.fillMaxHeight().width((maxWidth - 10.dp).coerceIn(6.dp, 26.dp))) {
                            val w = size.width
                            val h = size.height
                            val mid = h / 2
                            val y = mid - gain / 12f * mid
                            val r = CornerRadius(w / 2.5f)
                            val handleGap = 6.dp.toPx()
                            val handle = 4.dp.toPx()
                            // The track, cut round the handle.
                            drawRoundRect(track, Offset(0f, 0f), Size(w, (y - handleGap).coerceAtLeast(0f)), r)
                            drawRoundRect(track, Offset(0f, y + handleGap), Size(w, (h - y - handleGap).coerceAtLeast(0f)), r)
                            // The fill, from 0 dB to the value.
                            val top = minOf(mid, y)
                            val bottom = maxOf(mid, y)
                            if (bottom - top > handleGap) {
                                val from = if (y < mid) y + handleGap else mid
                                val to = if (y < mid) mid else y - handleGap
                                if (to > from) drawRoundRect(accent, Offset(0f, from), Size(w, to - from), CornerRadius(6.dp.toPx()))
                            }
                            // The handle: a bar a little wider than the track.
                            drawRoundRect(gap, Offset(-4.dp.toPx(), y - handle / 2 - 2.dp.toPx()), Size(w + 8.dp.toPx(), handle + 4.dp.toPx()), CornerRadius(4.dp.toPx()))
                            drawRoundRect(accent, Offset(-3.dp.toPx(), y - handle / 2), Size(w + 6.dp.toPx(), handle), CornerRadius(handle / 2))
                        }
                    }
                }
            }
        }
        Row(Modifier.fillMaxWidth().padding(top = 6.dp)) {
            live.indices.forEach { i ->
                Text(
                    freqs.getOrNull(i)?.let(::bandName) ?: "",
                    style = MaterialTheme.typography.labelMedium.tabular,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    textAlign = TextAlign.Center,
                    maxLines = 1,
                    modifier = Modifier.weight(1f),
                )
            }
        }
    }
}

// ---------- Sleep timer

/** "stops at 22:18", in the phone's own clock format. */
private fun stopsAt(context: Context, unixSeconds: Long): String =
    android.text.format.DateFormat.getTimeFormat(context).format(java.util.Date(unixSeconds * 1000))

/** Minutes left: "12 min" or "1 h 05". */
internal fun minutesLeft(seconds: Double): String {
    val m = kotlin.math.ceil(seconds / 60).toInt().coerceAtLeast(0)
    return if (m >= 60) "%d h %02d".format(m / 60, m % 60) else "$m min"
}

/**
 * The Sleep timer (more "A tool: Sleep timer"): its switch; the time big ("25 min"), when it
 * stops under it; Reset turns it off; quick picks as one group (15, 30, 45, 1 hour, End of song,
 * End of album; the core's minutes), then a big slider with the moon inside (5 minutes to 2
 * hours), Fade out over the last minute (on), Shake to add 10 minutes (off). While it runs: Add
 * 10 minutes, and the moon in the tools bar is lit. Not for the computer's player.
 */
@Composable
fun SleepTimerBody(onDone: () -> Unit) {
    val context = LocalContext.current
    val running = rememberSleepTimer()
    val minutes = remember {
        val all = runCatching { core.sleepMinutes() }.getOrDefault(listOf(15u, 30u, 45u, 60u)).map { it.toInt() }
        all.take(4)
    }
    var choice by remember { mutableStateOf("30") }
    var slider by remember { mutableFloatStateOf(30f) }
    var fade by remember { mutableStateOf(runCatching { core.sleepFade() }.getOrDefault(true)) }
    var shake by remember { mutableStateOf(SleepShake.on(context)) }
    LaunchedEffect(running?.kind, running?.minutes) {
        val r = running ?: return@LaunchedEffect
        choice = if (r.kind == "minutes") r.minutes.toString() else r.kind
        if (r.kind == "minutes") slider = r.minutes.toFloat().coerceIn(5f, 120f)
    }
    fun start(kind: String) {
        val m = kind.toIntOrNull()
        runCatching { core.startSleepTimer(if (m != null) "minutes" else kind, (m ?: 0).toUInt(), fade) }
            .onFailure { showMessage(it.message ?: "The sleep timer did not start") }
    }
    if (onComputer()) {
        ToolSheet("Sleep timer", "") { SheetNote("The sleep timer works for songs playing on this phone.") }
        return
    }
    val chosen = choice.toIntOrNull()
    Column(Modifier.verticalScroll(rememberScrollState())) {
        ToolSheet(
            "Sleep timer",
            when {
                running != null -> minutesLeft(running.remaining)
                chosen != null -> if (chosen % 60 == 0) "${chosen / 60} h" else "$chosen min"
                choice == "end_of_song" -> "End of song"
                else -> "End of album"
            },
            on = running != null,
            onToggle = { on -> if (on) start(choice) else runCatching { core.cancelSleepTimer() } },
            onReset = if (running != null) ({ runCatching { core.cancelSleepTimer() } }) else null,
        ) {
            SheetNote(
                if (running == null) "Music stops softly when the time is up."
                else "Stops at ${stopsAt(context, running.endsAt)}" + when (running.kind) {
                    "end_of_song" -> ", at the end of this song"
                    "end_of_album" -> ", at the end of this album"
                    else -> ""
                },
            )
            val picks = minutes.map { it.toString() } + listOf("end_of_song", "end_of_album")
            ConnectedGroup(
                picks.map { p -> p.toIntOrNull()?.let { if (it == 60) "1 h" else "$it" } ?: if (p == "end_of_song") "Song" else "Album" },
                picks.indexOf(choice),
                { i ->
                    choice = picks[i]
                    picks[i].toIntOrNull()?.let { slider = it.toFloat() }
                    if (running != null) start(picks[i])
                },
                check = false,
            )
            Box(contentAlignment = Alignment.CenterStart) {
                M3Slider(
                    value = slider,
                    onValueChange = { slider = it; choice = it.roundToInt().toString() },
                    onValueChangeFinished = { if (running != null) start(choice) },
                    valueRange = 5f..120f, valueLabel = { "${it.roundToInt()} min" },
                    steps = 22,
                    thick = true,
                    modifier = Modifier.semantics { contentDescription = "Minutes"; stateDescription = "${slider.roundToInt()} minutes" },
                )
                Icon(
                    Icons.Rounded.Bedtime,
                    null,
                    tint = MaterialTheme.colorScheme.onPrimary,
                    modifier = Modifier.padding(start = 8.dp).size(16.dp),
                )
            }
            Row(Modifier.fillMaxWidth()) {
                Text("5 min", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
                Text("2 h", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            RowGroup {
                SheetSwitch("Fade out", "The last minute gets quieter", fade, rowShape(0, 2)) { on ->
                    fade = on
                    runCatching { core.setSleepFade(on) }
                }
                SheetSwitch("Shake to add 10 minutes", "While the timer runs", shake, rowShape(1, 2)) { on ->
                    shake = on
                    SleepShake.set(context, on)
                }
            }
            if (running == null) {
                val ends = chosen?.let { stopsAt(context, System.currentTimeMillis() / 1000 + it * 60L) }
                Button(
                    onClick = { start(choice); onDone() },
                    modifier = Modifier.fillMaxWidth().height(56.dp),
                ) { Text(if (ends != null) "Start · stops at $ends" else "Start") }
            } else {
                FilledTonalButton(
                    onClick = { runCatching { core.addSleepMinutes(10u) } },
                    modifier = Modifier.fillMaxWidth().height(56.dp),
                ) { Text("Add 10 minutes") }
            }
        }
    }
}

// ---------- Play on

/** Where the music plays now, in a few words: the computer, a speaker by name, several, or this phone. */
@Composable
internal fun speakerInUse(): String {
    val playback = NowPlaying.rememberPlayback()
    val network = playback.value?.networkOutput == true
    val names by produceState(emptyList<String>(), network) {
        value = if (network) withContext(Dispatchers.IO) { runCatching { core.groupMembers().map { it.name }.filter { it.isNotBlank() } }.getOrDefault(emptyList()) } else emptyList()
    }
    return when {
        onComputer() -> "Your computer"
        !network -> "This phone"
        names.size == 1 -> names[0]
        names.size > 1 -> "${names.size} speakers"
        else -> "A speaker"
    }
}

/**
 * Play on (today's Speakers sheet, in the tool sheet's look): This phone and the speakers found
 * on the network (Chromecast, DLNA, AirPlay), one or several at once; while several play, each
 * one's timing (live); choosing several, Line them up; Done.
 */
@OptIn(androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun PlayOnBody(onDone: () -> Unit) {
    val context = LocalContext.current
    var all by remember { mutableStateOf<List<Output>?>(null) }
    val chosen = remember { mutableStateMapOf<String, Boolean>() }
    val delays = remember { mutableStateMapOf<String, Int>() }
    var phone by remember { mutableStateOf(true) }
    var members by remember { mutableStateOf<List<fyi.nnx.needle.core.GroupMember>>(emptyList()) }
    val live = remember { mutableStateMapOf<String, Int>() }
    var before by remember { mutableStateOf<Pair<Set<String>, Boolean>?>(null) }
    val inUse = speakerInUse()
    LaunchedEffect(Unit) {
        val wifi = context.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
        val lock = wifi?.createMulticastLock("needle-speakers")?.apply { setReferenceCounted(false); acquire() }
        try {
            val found = withContext(Dispatchers.IO) { runCatching { core.speakers() }.getOrNull() }
            if (found != null) {
                found.chosen.forEach { chosen[it] = true }
                delays.putAll(found.delays)
                phone = found.thisPhone
                before = found.chosen.toSet() to found.thisPhone
                members = withContext(Dispatchers.IO) { runCatching { core.groupMembers() }.getOrDefault(emptyList()) }
                members.forEach { live[it.key] = it.delay }
                all = found.all
            } else all = emptyList()
        } finally {
            lock?.release()
        }
    }
    val unchanged = before == (chosen.filterValues { it }.keys.toSet() to phone)
    val timing = unchanged && members.size > 1
    fun apply() {
        if (timing) { onDone(); return }
        val found = all.orEmpty().map { it.id }.toSet()
        val ids = chosen.filterValues { it }.keys.filter { it in found }
        val group = ids.size + (if (phone) 1 else 0) > 1
        NeedleApp.instance.scope.launch(Dispatchers.IO) {
            runCatching { core.setSpeakers(ids, phone || ids.isEmpty(), if (group) delays.toMap() else emptyMap()) }
                .onFailure { showMessage(it.message ?: "Could not play there") }
        }
        showMessage(
            when {
                ids.isEmpty() -> "Playing on this phone"
                group -> "Playing on ${ids.size + (if (phone) 1 else 0)} at once"
                else -> "Playing on ${all?.firstOrNull { it.id == ids[0] }?.name ?: "the speaker"}"
            },
        )
        onDone()
    }
    Column(Modifier.verticalScroll(rememberScrollState())) {
        ToolSheet("Play on", inUse) {
            SheetNote("Choose one, or several to play on all at once.")
            restNote(RestTool.Speakers)?.let { SheetNote(it) }
            val list = all
            val count = 1 + (list?.size ?: 0)
            RowGroup {
                SpeakerRow(Icons.Rounded.PhoneAndroid, "This phone", null, phone, rowShape(0, count), enabled = list != null) { phone = it }
                list.orEmpty().forEachIndexed { i, o ->
                    SpeakerRow(if (o.kind == "Chromecast") Icons.Rounded.Cast else Icons.Rounded.Speaker, o.name, o.kind, chosen[o.id] == true, rowShape(i + 1, count)) { chosen[o.id] = it }
                }
            }
            if (list == null) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                LoadingIndicator(Modifier.size(32.dp))
                SheetNote("Looking for speakers on your network…")
            }
            if (list != null && list.isEmpty()) SheetNote("No speakers found. Chromecast, DLNA, and AirPlay speakers on the same Wi-Fi show here.")
            val playing = chosen.filterValues { it }.keys.toList() + (if (phone) listOf("") else emptyList())
            if (timing) {
                ControlLabel("Speaker timing")
                SheetNote("Move a late or early speaker's slider.")
                members.forEach { member ->
                    val label = if (member.key.isEmpty()) "This phone" else member.name
                    val ms = live[member.key] ?: 0
                    ControlLabel(label, "${if (ms > 0) "+" else ""}$ms ms")
                    M3Slider(
                        ms.toFloat(),
                        { live[member.key] = (it / 10).roundToInt() * 10 },
                        valueRange = -1000f..1000f, valueLabel = { "%+d ms".format(it.roundToInt()) },
                        onValueChangeFinished = {
                            val set = live[member.key] ?: 0
                            NeedleApp.instance.scope.launch(Dispatchers.IO) {
                                runCatching { core.setSpeakerDelay(member.key, set) }.onFailure { showMessage(it.message ?: "Could not move it") }
                            }
                        },
                        modifier = Modifier.semantics { contentDescription = "$label timing"; stateDescription = "$ms ms" },
                    )
                }
            } else if (playing.size > 1) {
                ControlLabel("Line them up")
                SheetNote("Hold back any that plays early, until they sound as one.")
                playing.forEach { id ->
                    val label = if (id.isEmpty()) "This phone" else list?.firstOrNull { it.id == id }?.name ?: "Speaker"
                    val ms = delays[id] ?: 0
                    ControlLabel(label, "$ms ms")
                    M3Slider(ms.toFloat(), { delays[id] = (it / 10).toInt() * 10 }, valueRange = 0f..1000f, valueLabel = { "${it.roundToInt()} ms" }, modifier = Modifier.semantics { contentDescription = "$label delay"; stateDescription = "$ms ms" })
                }
            }
            Button(onClick = ::apply, enabled = all != null, modifier = Modifier.fillMaxWidth().height(56.dp)) { Text("Done") }
        }
    }
}

@Composable
private fun SpeakerRow(icon: androidx.compose.ui.graphics.vector.ImageVector, name: String, kind: String?, on: Boolean, shape: Shape, enabled: Boolean = true, onChange: (Boolean) -> Unit) {
    val haptic = rememberHaptic()
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 64.dp)
            .clip(shape)
            .background(if (on) MaterialTheme.colorScheme.secondaryContainer else MaterialTheme.colorScheme.surfaceContainerHigh)
            .toggleable(on, enabled = enabled, role = Role.Checkbox) { Haptics.toggle(haptic, it); onChange(it) }
            .padding(horizontal = 16.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Icon(icon, null, tint = if (on) MaterialTheme.colorScheme.onSecondaryContainer else MaterialTheme.colorScheme.onSurfaceVariant)
        Column(Modifier.weight(1f)) {
            Text(name, style = MaterialTheme.typography.bodyLarge)
            if (kind != null) Text(kind, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        if (on) Icon(Icons.Rounded.Check, null, tint = MaterialTheme.colorScheme.onSecondaryContainer)
    }
}

// ---------- A-B loop

/** The A-B loop's first mark, for the song it was made on (kept while the player opens and shuts). */
private val loopMark = mutableStateOf<Pair<String, Double>?>(null)

/**
 * One step of the A-B loop (today's three taps): the first marks A, the second B (too short:
 * try again further on), the third lets go. "Loop from …", "Looping … to …", "Loop off".
 * The loop is the phone's player's own.
 */
fun loopStep(songId: String) {
    val p = NeedleApp.instance.playback.value
    val at = p?.position ?: 0.0
    val looping = runCatching { core.loopRange() }.getOrDefault(emptyList())
    val mark = loopMark.value?.takeIf { it.first == songId }?.second
    when {
        songId.startsWith(fyi.nnx.needle.ui.PcPrefix) -> showMessage("The A-B loop works for songs playing on this phone")
        looping.isNotEmpty() -> { core.setLoop(null, null); loopMark.value = null; showMessage("Loop off") }
        mark == null -> { loopMark.value = songId to at; showMessage("Loop from ${clock(at)}: choose A-B loop again where it ends") }
        else -> {
            val a = minOf(mark, at)
            val b = maxOf(mark, at)
            if (b - a < 0.5) showMessage("Too short to loop: choose it again further on")
            else {
                core.setLoop(a, b)
                loopMark.value = null
                showMessage("Looping ${clock(a)} to ${clock(b)}")
            }
        }
    }
}

/** What the loop is now: "1:02 to 1:30", "From 1:02", or "Off". */
@Composable
internal fun loopText(songId: String, loop: List<Double>): String {
    val mark by loopMark
    return when {
        loop.size >= 2 -> "${clock(loop[0])} to ${clock(loop[1])}"
        mark?.first == songId -> "From ${clock(mark!!.second)}"
        else -> "Off"
    }
}

/** The A-B loop's sheet: what it is, and one big button for its next step. */
@Composable
fun LoopBody(songId: String) {
    val tools = rememberToolsOn()
    val mark by loopMark
    val marked = mark?.first == songId
    val looping = tools.loop.isNotEmpty()
    ToolSheet(
        "A-B loop",
        loopText(songId, tools.loop),
        onReset = if (looping || marked) ({ core.setLoop(null, null); loopMark.value = null; showMessage("Loop off") }) else null,
    ) {
        restNote(RestTool.AbLoop)?.let { SheetNote(it) }
        SheetNote(
            when {
                looping -> "The part between A and B plays over and over."
                marked -> "A is marked. Press again where the part ends."
                else -> "Press where the part starts, then again where it ends."
            },
        )
        Button(
            onClick = { loopStep(songId) },
            modifier = Modifier.fillMaxWidth().height(56.dp),
            colors = ButtonDefaults.buttonColors(),
        ) {
            Text(
                when {
                    looping -> "Loop off"
                    marked -> "Mark B here"
                    else -> "Mark A here"
                },
            )
        }
    }
}

// ---------- Song or video

/**
 * Song or video (more "Music video"): Song | Video for an item that has both, the video's
 * quality (Auto, with the height playing and "Low data", or each height), Video glow, and in
 * test builds a way to copy the video's facts.
 */
@Composable
fun SongOrVideoBody() {
    val playback = NowPlaying.rememberPlayback()
    val isVideo = playback.value?.current?.isVideo == true
    val glow by VideoUi.glow.collectAsState()
    Column(Modifier.verticalScroll(rememberScrollState())) {
        ToolSheet("Song or video", if (isVideo) "Video" else "Song") {
            VersionChoice(Modifier.align(Alignment.CenterHorizontally))
            VideoQuality()
            RowGroup {
                SheetSwitch("Video glow", "The video's own light behind the player", glow, rowShape(0, 1)) { VideoUi.setGlow(it) }
            }
            if (fyi.nnx.needle.BuildConfig.TEST_LOG) {
                val context = LocalContext.current
                TextButton(onClick = { fyi.nnx.needle.ui.copyVideoFacts(context) }) { Text("Copy the video's facts") }
            }
        }
    }
}

/** The video's quality as one connected group: Auto first, then each height, largest first. */
@Composable
private fun VideoQuality() {
    var quality by remember { mutableStateOf(runCatching { core.videoQuality() }.getOrNull()) }
    LaunchedEffect(Unit) {
        while (true) {
            kotlinx.coroutines.delay(1000)
            quality = runCatching { core.videoQuality() }.getOrNull()
        }
    }
    val q = quality ?: return
    if (q.heights.size < 2) return
    ControlLabel(
        "Video quality",
        when {
            q.choice != 0u -> "${q.choice}p"
            q.lowDataLimits -> "Auto · ${if (q.playingHeight > 0u) q.playingHeight else 480u}p · Low data"
            q.playingHeight > 0u -> "Auto · ${q.playingHeight}p"
            else -> "Auto"
        },
    )
    val options = listOf(0u) + q.heights.take(4)
    ConnectedGroup(
        options.map { if (it == 0u) "Auto" else "${it}p" },
        options.indexOf(q.choice).coerceAtLeast(0),
        { i -> runCatching { core.setVideoQuality(options[i]) }; quality = runCatching { core.videoQuality() }.getOrNull() },
        check = false,
    )
}

/** A clickable row in a sheet, for the rare actions. */
@Composable
internal fun SheetLink(title: String, value: String? = null, shape: Shape, onClick: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .clip(shape)
            .background(MaterialTheme.colorScheme.surfaceContainerHigh)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(title, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
        if (value != null) Text(value, style = MaterialTheme.typography.bodyMedium.tabular, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
    }
}
