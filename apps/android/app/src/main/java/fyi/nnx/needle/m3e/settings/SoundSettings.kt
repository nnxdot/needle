package fyi.nnx.needle.m3e.settings

import android.content.Context
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.Equalizer
import androidx.compose.material.icons.rounded.Extension
import androidx.compose.material.icons.rounded.Headphones
import androidx.compose.material.icons.rounded.Hearing
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material.icons.rounded.Usb
import androidx.compose.material.icons.rounded.VolumeDown
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SegmentedListItem
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.UsbDriver
import fyi.nnx.needle.core.EqBand
import fyi.nnx.needle.core.SoundSettings
import fyi.nnx.needle.m3e.kit.CheckSwitch
import fyi.nnx.needle.m3e.kit.ConnectedGroup
import fyi.nnx.needle.m3e.kit.FadingChipRow
import fyi.nnx.needle.m3e.kit.Haptics
import fyi.nnx.needle.m3e.kit.M3FilterChip
import fyi.nnx.needle.m3e.kit.M3Slider
import fyi.nnx.needle.m3e.kit.SettingsGroup
import fyi.nnx.needle.m3e.kit.SettingsIcon
import fyi.nnx.needle.m3e.kit.rememberHaptic
import fyi.nnx.needle.m3e.tabular
import fyi.nnx.needle.ui.OffWithUsb
import fyi.nnx.needle.ui.Tool
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.pickedFile
import fyi.nnx.needle.ui.restNote
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.soundToolsOff
import fyi.nnx.needle.ui.tryOpen
import fyi.nnx.needle.ui.useAndroidMixer
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Settings › Sound: the equalizer (ten bands or parametric, presets, preamp, your presets,
 * headphone corrections), headphones and speakers (crossfeed, mono, Bit-perfect USB, balance),
 * and the plugins' sound effects.
 */
@Composable
internal fun SoundPage(padding: PaddingValues) {
    var sound by remember { mutableStateOf<SoundSettings?>(null) }
    val presets = remember { runCatching { core.eqPresets() }.getOrDefault(emptyList()) }
    val frequencies = remember { runCatching { core.eqBands() }.getOrDefault(emptyList()) }
    var mine by remember { mutableStateOf(runCatching { core.myPresets() }.getOrDefault(emptyList())) }
    LaunchedEffect(Unit) { sound = withContext(Dispatchers.IO) { runCatching { core.soundSettings() }.getOrNull() } }
    val s = sound ?: return
    fun save(next: SoundSettings) {
        sound = next
        saveInBackground { core.setSoundSettings(next) }
    }
    fun reload() {
        NeedleApp.instance.scope.launch {
            sound = withContext(Dispatchers.IO) { runCatching { core.soundSettings() }.getOrNull() }
            mine = withContext(Dispatchers.IO) { runCatching { core.myPresets() }.getOrDefault(emptyList()) }
        }
    }
    val context = LocalContext.current
    var naming by remember { mutableStateOf(false) }
    val saveEq = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/plain")) { uri ->
        uri ?: return@rememberLauncherForActivityResult
        NeedleApp.instance.scope.launch(Dispatchers.IO) {
            runCatching {
                val text = core.eqFileText()
                context.contentResolver.openOutputStream(uri)?.use { it.write(text.toByteArray()) } ?: error("Could not save it")
            }.onSuccess { showMessage("Saved in the Equalizer APO format.") }.onFailure { showMessage(it.message ?: "Could not save it") }
        }
    }
    val correction = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        pickedFile(context, uri, { core.loadEqFile(it) }) {
            showMessage("Loaded a correction with ${count(it.toInt(), "band")}")
            reload()
        }
    }
    val off = soundToolsOff()
    val eqRests = restNote(Tool.Eq)
    val eqOn = s.eq && !off
    SettingsList(padding) {
        item {
            SettingsGroup("Equalizer") {
                switchRow(Icons.Rounded.Equalizer, "Equalizer", if (off) OffWithUsb else eqRests ?: "Shape the sound", eqOn, enabled = !off) { save(s.copy(eq = it)) }
                if (eqOn) {
                    blockRow {
                        ConnectedGroup(listOf("Ten bands", "Parametric"), if (s.mode == "parametric") 1 else 0, { i -> save(s.copy(mode = if (i == 1) "parametric" else "graphic")) })
                        // The presets: yours first (a star), then the core's; a change makes it "Custom".
                        FadingChipRow(contentPadding = PaddingValues(0.dp)) {
                            mine.forEach { name ->
                                M3FilterChip(name, s.preset == name, { saveInBackground(then = { reload() }) { core.usePreset(name) } })
                            }
                            if (s.mode == "graphic") presets.forEach { preset ->
                                M3FilterChip(preset.name, s.preset == preset.name, { save(s.copy(preset = preset.name, preamp = preset.preamp, bands = preset.bands)) })
                            }
                        }
                        if (s.mode == "graphic") EqBands(s.bands, frequencies) { changed -> save(s.copy(bands = changed, preset = "Custom")) }
                        else ParametricBands(s.parametric) { changed -> save(s.copy(parametric = changed, preset = "Custom")) }
                    }
                    row { shapes ->
                        var preamp by remember(s.preamp) { mutableFloatStateOf(s.preamp) }
                        SegmentedListItem(
                            shapes = shapes,
                            leadingContent = { SettingsIcon(Icons.Rounded.VolumeDown) },
                            trailingContent = { Text("%+.1f dB".format(preamp), style = MaterialTheme.typography.labelLarge.tabular, color = MaterialTheme.colorScheme.primary) },
                            supportingContent = {
                                Column {
                                    Text("Lower it if boosts make songs clip")
                                    M3Slider(preamp, { preamp = it }, Modifier.fillMaxWidth(), valueRange = -12f..6f, valueLabel = { "%+.1f dB".format(it) }, onValueChangeFinished = { save(s.copy(preamp = preamp)) })
                                }
                            },
                            colors = rowColors(),
                        ) { Text("Preamp") }
                    }
                    blockRow {
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            FilledTonalButton(onClick = { naming = true }) { Icon(Icons.Rounded.Star, null, RowIcon); Text("  Save as a preset") }
                            if (s.preset in mine) OutlinedButton(onClick = { saveInBackground { core.deletePreset(s.preset) }; mine = mine - s.preset }) { Text("Delete ${s.preset}") }
                            TextButton(onClick = { tryOpen("file picker") { correction.launch(arrayOf("text/plain", "*/*")) } }) { Text("Load a headphone correction…") }
                            TextButton(onClick = { tryOpen("file picker") { saveEq.launch("ParametricEQ.txt") } }) { Text("Save EQ file…") }
                        }
                    }
                }
            }
            if (eqOn && s.mode == "parametric") GroupNote("Loads AutoEq (ParametricEQ.txt) or Equalizer APO files.")
        }
        item {
            var balance by remember(s.balance) { mutableFloatStateOf(s.balance) }
            val app by NeedleApp.instance.app.collectAsState()
            val letGo by UsbDriver.letGo.collectAsState()
            val plugged by UsbDriver.plugged.collectAsState()
            SettingsGroup("Headphones and speakers") {
                switchRow(Icons.Rounded.Headphones, "Crossfeed", if (off) OffWithUsb else "Sides blend a little, as with speakers", s.crossfeed && !off, enabled = !off) { save(s.copy(crossfeed = it)) }
                switchRow(Icons.Rounded.Hearing, "Mono", if (off) OffWithUsb else "Both sides the same, for one earbud", s.mono && !off, enabled = !off) { save(s.copy(mono = it)) }
                usbRows(app.usbBitPerfect, letGo, plugged)
                sliderRow(
                    Icons.Rounded.Tune, "Balance",
                    when {
                        off -> "Off"
                        balance < -0.02f -> "Left ${(-balance * 100).toInt()}%"
                        balance > 0.02f -> "Right ${(balance * 100).toInt()}%"
                        else -> "Center"
                    },
                    if (off) 0f else balance, -1f..1f,
                    subtitle = if (off) OffWithUsb else null,
                    enabled = !off,
                    // Snaps to the middle near it.
                    onChange = { balance = if (kotlin.math.abs(it) < 0.04f) 0f else it },
                    onDone = { save(s.copy(balance = balance)) },
                )
            }
        }
        item { PluginEffects(off) }
    }
    if (naming) {
        var name by remember { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = { naming = false },
            title = { Text("Save as a preset") },
            text = { TextField(name, { name = it }, label = { Text("Name") }, singleLine = true) },
            confirmButton = {
                TextButton(enabled = name.isNotBlank(), onClick = {
                    naming = false
                    NeedleApp.instance.scope.launch {
                        withContext(Dispatchers.IO) { runCatching { core.savePreset(name) } }
                            .onSuccess { showMessage("Saved $name") }
                            .onFailure { showMessage(it.message ?: "Could not save it") }
                        reload()
                    }
                }) { Text("Save") }
            },
            dismissButton = { TextButton(onClick = { naming = false }) { Text("Cancel") } },
        )
    }
}

/**
 * Ten upright M3E sliders (drawing "A tool: Equalizer"): a rounded track each, the level filled
 * from a dashed 0 dB line, the handle with a gap around it, labels centred under each band. Drag
 * or tap; half-dB steps with a tick. With keys: OK takes hold of a band, up and down move it, OK
 * or Back lets go; not held, the arrows move on through the page.
 */
@Composable
private fun EqBands(gains: List<Float>, frequencies: List<Float>, onChange: (List<Float>) -> Unit) {
    var live by remember(gains) { mutableStateOf(gains) }
    val save by rememberUpdatedState(onChange)
    val haptic = rememberHaptic()
    val primary = MaterialTheme.colorScheme.primary
    val track = MaterialTheme.colorScheme.surfaceContainerHighest
    val line = MaterialTheme.colorScheme.outline
    Row(Modifier.fillMaxWidth().height(230.dp), horizontalArrangement = Arrangement.SpaceBetween) {
        live.forEachIndexed { i, gain ->
            Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
                var held by remember { mutableStateOf(false) }
                BackHandler(enabled = held) { held = false }
                Text(
                    if (gain % 1f == 0f) "%+.0f".format(gain) else "%+.1f".format(gain),
                    style = MaterialTheme.typography.labelSmall.tabular,
                    color = if (held) primary else MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    softWrap = false,
                )
                val focus = remember { MutableInteractionSource() }
                val set: (Float, Boolean) -> Unit = { value, done ->
                    val snapped = (Math.round(value * 2) / 2f).coerceIn(-12f, 12f)
                    if (snapped != live[i]) Haptics.tick(haptic)
                    live = live.toMutableList().also { it[i] = snapped }
                    if (done) save(live)
                }
                Canvas(
                    Modifier
                        .weight(1f)
                        .fillMaxWidth()
                        .padding(vertical = 6.dp)
                        .onFocusChanged { if (!it.isFocused) held = false }
                        .onKeyEvent {
                            val down = it.type == KeyEventType.KeyDown
                            when (it.key) {
                                Key.DirectionCenter, Key.Enter, Key.NumPadEnter -> { if (down) held = !held; true }
                                Key.Back, Key.Escape -> if (!held) false else { if (down) held = false; true }
                                Key.DirectionUp, Key.DirectionDown -> if (!held) false else {
                                    if (down) set(live[i] + if (it.key == Key.DirectionUp) 0.5f else -0.5f, true)
                                    true
                                }
                                else -> false
                            }
                        }
                        .semantics {
                            contentDescription = frequencies.getOrNull(i)?.let(::hzWords) ?: "Band ${i + 1}"
                            progressBarRangeInfo = ProgressBarRangeInfo(live[i], -12f..12f, 48)
                            setProgress { v -> set(v, true); true }
                        }
                        .focusable(interactionSource = focus)
                        .pointerInput(i, gains) {
                            detectVerticalDragGestures(onDragEnd = { save(live) }) { change, _ ->
                                val y = change.position.y.coerceIn(0f, size.height.toFloat())
                                set(12f - 24f * y / size.height, false)
                            }
                        }
                        .pointerInput(i, gains) {
                            detectTapGestures { at -> set(12f - 24f * at.y.coerceIn(0f, size.height.toFloat()) / size.height, true) }
                        },
                ) {
                    val w = 14.dp.toPx()
                    val x = (size.width - w) / 2
                    val mid = size.height / 2
                    val y = size.height * (1f - (live[i] + 12f) / 24f)
                    val gap = 5.dp.toPx()
                    val handle = 4.dp.toPx()
                    val r = CornerRadius(w / 2)
                    drawRoundRect(track, Offset(x, 0f), Size(w, size.height), r)
                    // The level, from the 0 dB line to the handle, with a gap before the handle.
                    val top = minOf(mid, y)
                    val bottom = maxOf(mid, y)
                    if (bottom - top > gap) {
                        val from = if (y < mid) y + gap else mid
                        val to = if (y < mid) mid else y - gap
                        drawRoundRect(primary, Offset(x, from), Size(w, (to - from).coerceAtLeast(0f)), r)
                    }
                    // The handle: a short bar, wider than the track.
                    drawRoundRect(primary, Offset(x - 4.dp.toPx(), y - handle / 2), Size(w + 8.dp.toPx(), handle), CornerRadius(handle / 2))
                    if (held) drawRoundRect(primary, Offset(x - 6.dp.toPx(), 0f), Size(w + 12.dp.toPx(), size.height), CornerRadius(w), style = androidx.compose.ui.graphics.drawscope.Stroke(2.dp.toPx()))
                    // The 0 dB line, dashed, across the band.
                    drawLine(line, Offset(0f, mid), Offset(size.width, mid), 1.dp.toPx(), pathEffect = PathEffect.dashPathEffect(floatArrayOf(4.dp.toPx(), 4.dp.toPx())))
                }
                Text(
                    frequencies.getOrNull(i)?.let { if (it >= 1000) "${(it / 1000).toInt()}k" else it.toInt().toString() } ?: "",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    textAlign = TextAlign.Center,
                )
            }
        }
    }
}

private fun hzWords(f: Float) = if (f >= 1000f) "${(f / 1000f).let { k -> if (k % 1f == 0f) k.toInt().toString() else k.toString() }} kHz" else "${f.toInt()} Hz"

private val BandKinds = listOf("peak" to "Peak", "lowshelf" to "Low shelf", "highshelf" to "High shelf", "lowpass" to "Low pass", "highpass" to "High pass", "notch" to "Notch")

/** The parametric equalizer: bands of any kind, each with its frequency, gain and width; at most 20. */
@Composable
private fun ParametricBands(bands: List<EqBand>, onChange: (List<EqBand>) -> Unit) {
    var live by remember(bands) { mutableStateOf(bands) }
    fun set(i: Int, band: EqBand, done: Boolean) {
        live = live.toMutableList().also { it[i] = band }
        if (done) onChange(live)
    }
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        live.forEachIndexed { i, band ->
            Column {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    var open by remember { mutableStateOf(false) }
                    androidx.compose.foundation.layout.Box {
                        TextButton(onClick = { open = true }) { Text(BandKinds.firstOrNull { it.first == band.kind }?.second ?: band.kind) }
                        DropdownMenu(open, { open = false }) {
                            BandKinds.forEach { (kind, label) -> DropdownMenuItem(text = { Text(label) }, onClick = { open = false; set(i, band.copy(kind = kind), true) }) }
                        }
                    }
                    Text(
                        "${hzWords(band.frequency)} · %+.1f dB · Q %.2f".format(band.gain, band.q),
                        style = MaterialTheme.typography.labelMedium.tabular,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.weight(1f),
                    )
                    CheckSwitch(band.on, { set(i, band.copy(on = it), true) })
                    IconButton(onClick = { onChange(live.filterIndexed { j, _ -> j != i }) }) { Icon(Icons.Rounded.Delete, "Remove band ${i + 1}") }
                }
                // Frequency on a log scale, as ears hear it.
                Text("Frequency", style = MaterialTheme.typography.labelMedium)
                M3Slider(
                    kotlin.math.log10(band.frequency.coerceIn(20f, 20000f)),
                    { set(i, band.copy(frequency = Math.pow(10.0, it.toDouble()).toFloat()), false) },
                    valueRange = kotlin.math.log10(20f)..kotlin.math.log10(20000f),
                    valueLabel = { "%.0f Hz".format(Math.pow(10.0, it.toDouble())) },
                    onValueChangeFinished = { onChange(live) },
                )
                if (band.kind in listOf("peak", "lowshelf", "highshelf")) {
                    Text("Gain", style = MaterialTheme.typography.labelMedium)
                    M3Slider(band.gain, { set(i, band.copy(gain = it), false) }, valueRange = -12f..12f, valueLabel = { "%+.1f dB".format(it) }, onValueChangeFinished = { onChange(live) })
                }
                Text("Width (Q)", style = MaterialTheme.typography.labelMedium)
                M3Slider(band.q, { set(i, band.copy(q = it), false) }, valueRange = 0.2f..6f, valueLabel = { "Q %.2f".format(it) }, onValueChangeFinished = { onChange(live) })
            }
        }
        if (live.size < 20) OutlinedButton(onClick = { onChange(live + EqBand(kind = "peak", frequency = 1000f, gain = 0f, q = 1f, on = true)) }) { Text("Add a band") }
    }
}

/**
 * Bit-perfect USB: Needle's own driver to a USB DAC, else Android's bit-perfect mixer. Its state in
 * the row's line; under it while on, Let go while paused; and Copy DAC details while one is plugged.
 */
private fun fyi.nnx.needle.m3e.kit.SettingsGroupScope.usbRows(on: Boolean, letGo: Boolean, plugged: String?) {
    row { shapes ->
        val context = LocalContext.current
        val app by NeedleApp.instance.app.collectAsState()
        val driver by UsbDriver.state.collectAsState()
        val replug by UsbDriver.replug.collectAsState()
        // What the driver plays now ("96 kHz, 24-bit"), read while the row shows.
        var playing by remember { mutableStateOf<String?>(null) }
        var exact by remember { mutableStateOf(true) }
        LaunchedEffect(driver) {
            while (driver is UsbDriver.State.Driving) {
                val status = runCatching { core.usbDacStatus() }.getOrNull()
                playing = status?.playing
                exact = status?.bitPerfect ?: true
                delay(1500)
            }
            playing = null
            exact = true
        }
        val line = when (val d = driver) {
            is UsbDriver.State.Driving -> {
                val now = playing ?: "Needle's own driver, up to ${d.info.bits}-bit"
                d.info.name + ": " + now + (if (exact || "not bit-perfect" in now) "" else ", not bit-perfect below 100%")
            }
            is UsbDriver.State.Resting -> "${d.info.name}: let go while paused"
            is UsbDriver.State.Fallback if replug != null -> "Unplug $replug and plug it in again to use Android's sound"
            is UsbDriver.State.Asking -> "Allow Needle to use ${d.name}"
            is UsbDriver.State.Fallback -> if (app.usbBitPerfect) "${d.name}: Android's bit-perfect mixer, where it has one" else "${d.name} plays through Android"
            else -> if (replug != null) "Unplug $replug and plug it in again to use Android's sound"
            else if (plugged != null) "$plugged: the exact sound; other sounds wait"
            else "Plug in a USB DAC for the exact sound"
        }
        val why = (driver as? UsbDriver.State.Fallback)?.why?.takeIf { app.usbBitPerfect }
        val haptic = rememberHaptic()
        SegmentedListItem(
            onClick = {
                val on = !app.usbBitPerfect
                Haptics.toggle(haptic, on)
                setUsb(context, on)
            },
            shapes = shapes,
            leadingContent = { SettingsIcon(Icons.Rounded.Usb) },
            trailingContent = { CheckSwitch(app.usbBitPerfect, null) },
            supportingContent = {
                Column {
                    Text(line)
                    if (why != null) Text(
                        if (replug != null) "Needle's own driver could not play to it ($why)." else "Needle's own driver could not play to it ($why), so Android plays to it instead.",
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            },
            colors = rowColors(),
        ) { Text("Bit-perfect USB") }
    }
    if (on) dependentSwitchRow("Let go while paused", "Other apps can play through the DAC; Play takes it back", letGo) { v -> UsbDriver.setLetGo(NeedleApp.instance, v) }
    if (plugged != null) linkRow(Icons.Rounded.ContentCopy, "Copy DAC details", "What Needle read from $plugged, for a report", trailing = {}) {
        val context = NeedleApp.instance
        UsbDriver.copyDetails(context) { text ->
            if (text == null) showMessage("Needle could not read the DAC") else {
                context.getSystemService(android.content.ClipboardManager::class.java)
                    ?.setPrimaryClip(android.content.ClipData.newPlainText("DAC details", text))
                showMessage("DAC details copied")
            }
        }
    }
}

/** Bit-perfect USB on or off: on, Needle's driver tries first; off, it lets the DAC go to Android. */
private fun setUsb(context: Context, on: Boolean) {
    NeedleApp.instance.updateApp { it.copy(usbBitPerfect = on) }
    if (on) {
        NeedleApp.instance.scope.launch(Dispatchers.Main) {
            delay(100)
            UsbDriver.check(context)
        }
    } else {
        UsbDriver.release(context, UsbDriver.State.None) {
            useAndroidMixer(context, false)
            UsbDriver.check(context)
        }
    }
}

/** The plugins' sound effects: each on or off with its sliders under it. */
@Composable
private fun PluginEffects(off: Boolean) {
    var effects by remember { mutableStateOf<List<fyi.nnx.needle.core.Effect>?>(null) }
    var refresh by remember { mutableIntStateOf(0) }
    LaunchedEffect(refresh) { effects = withContext(Dispatchers.IO) { runCatching { core.effects() }.getOrNull() } }
    val list = effects ?: return
    SettingsGroup("Effects from plugins") {
        if (list.isEmpty()) infoRow(Icons.Rounded.Extension, "No effects yet", "Plugins can add effects, such as a compressor or reverb")
        list.forEach { effect ->
            row { shapes ->
                var shownOn by remember(effect.id, effect.on) { mutableStateOf(effect.on) }
                val haptic = rememberHaptic()
                SegmentedListItem(
                    shapes = shapes,
                    enabled = !off,
                    leadingContent = { SettingsIcon(Icons.Rounded.Extension) },
                    trailingContent = {
                        CheckSwitch(shownOn && !off, { on ->
                            Haptics.toggle(haptic, on)
                            shownOn = on
                            NeedleApp.instance.scope.launch { withContext(NeedleApp.instance.saves) { runCatching { core.setEffect(effect.plugin, effect.id, on) } }; delay(300); refresh++ }
                        }, enabled = !off)
                    },
                    supportingContent = {
                        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            Text(if (off) OffWithUsb else effect.failure ?: "${effect.pluginName} · ${effect.description}", color = if (effect.failure != null) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant)
                            if (shownOn && !off) effect.params.forEach { param ->
                                var value by remember(effect.id, param.id, param.value) { mutableFloatStateOf(param.value) }
                                Row {
                                    Text(param.name, style = MaterialTheme.typography.labelMedium, modifier = Modifier.weight(1f))
                                    Text(if (value == param.value) param.shown else "%.2f".format(value), style = MaterialTheme.typography.labelMedium.tabular, color = MaterialTheme.colorScheme.primary)
                                }
                                if (param.max > param.min) M3Slider(value, { value = it }, valueRange = param.min..param.max, valueLabel = { "%.2f".format(it) }, onValueChangeFinished = {
                                    NeedleApp.instance.scope.launch { withContext(NeedleApp.instance.saves) { runCatching { core.setEffectParam(effect.plugin, effect.id, param.id, value) } }; delay(300); refresh++ }
                                })
                            }
                        }
                    },
                    colors = rowColors(),
                ) { Text(effect.name) }
            }
        }
    }
}

