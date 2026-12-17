package fyi.nnx.needle.m3e.settings

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.IosShare
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedListItem
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.kit.ConnectedGroup
import fyi.nnx.needle.m3e.kit.M3Page
import fyi.nnx.needle.m3e.kit.M3Slider
import fyi.nnx.needle.m3e.kit.SettingsGroup
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.ThemeSlots
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.tryOpen
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/*
 * A theme of your own (Settings › Appearance › New theme, Edit this theme): its name, the look it
 * starts from, and each colour it changes. Saved as a theme file, as on the computer.
 */

private fun hexOf(color: Color) = "#%06X".format(color.toArgb() and 0xFFFFFF)
private fun colorOf(hex: String?): Color? = hex?.removePrefix("#")?.takeIf { it.length == 6 }?.toLongOrNull(16)?.let { Color(0xFF000000 or it) }

/** Runs `work` off the main thread, then `done` with its result (or says what went wrong). */
private fun <T> later(work: suspend () -> T, finished: () -> Unit = {}, done: (T) -> Unit) {
    NeedleApp.instance.scope.launch(Dispatchers.Main) {
        withContext(Dispatchers.IO) { runCatching { work() } }
            .onSuccess(done)
            .onFailure { showMessage(it.message ?: "It did not work") }
        finished()
    }
}

/** Route.ThemeEditor; `null` makes a new theme. */
@Composable
fun ThemeEditorScreen(route: Route.ThemeEditor) {
    val id = route.id
    val nav = LocalNav.current
    val existing = remember(id) { id?.let { i -> runCatching { core.themes() }.getOrDefault(emptyList()).firstOrNull { it.id == i } } }
    var name by remember { mutableStateOf(existing?.name ?: "My theme") }
    var base by remember { mutableStateOf(existing?.base ?: "dark") }
    val colors = remember { mutableStateMapOf<String, String>().apply { existing?.colors?.let { putAll(it) } } }
    var picking by remember { mutableStateOf<String?>(null) }
    var saving by remember { mutableStateOf(false) }
    var askDelete by remember { mutableStateOf(false) }
    val scheme = MaterialTheme.colorScheme
    val context = LocalContext.current
    var exporting by remember { mutableStateOf<fyi.nnx.needle.core.ThemeExport?>(null) }
    val saveFile = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/toml")) { uri ->
        val file = exporting
        exporting = null
        if (uri == null || file == null) return@rememberLauncherForActivityResult
        later({ context.contentResolver.openOutputStream(uri)?.use { it.write(file.text.toByteArray()) } ?: error("Could not save the theme") }) {
            showMessage("Saved ${file.fileName}. Send it to a friend, or add it on another device with Add a theme file.")
        }
    }
    val defaults = mapOf(
        "page" to scheme.background, "sidebar" to scheme.surfaceContainerLow, "card" to scheme.surfaceContainer,
        "card_hover" to scheme.surfaceContainerHigh, "text" to scheme.onSurface, "text_muted" to scheme.onSurfaceVariant,
        "accent" to scheme.primary, "accent_text" to scheme.onPrimary, "border" to scheme.outline,
        "border_soft" to scheme.outlineVariant, "danger" to scheme.error,
    )
    val bases = listOf("dark" to "Night", "midnight" to "Midnight", "light" to "Day")
    val editable = existing != null && !existing.readOnly
    M3Page(if (existing == null) "New theme" else "Edit theme") { padding ->
        LazyColumn(contentPadding = padding) {
            item(key = "name") {
                SettingsGroup(null) {
                    blockRow {
                        TextField(name, { name = it }, label = { Text("Name") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                    }
                }
            }
            item(key = "base") {
                SettingsGroup("Starts from") {
                    blockRow { ConnectedGroup(bases.map { it.second }, bases.indexOfFirst { it.first == base }, { base = bases[it].first }) }
                }
            }
            item(key = "colors") {
                SettingsGroup("Colours") {
                    ThemeSlots.forEach { (slot, label) ->
                        row { shapes ->
                            val color = colorOf(colors[slot])
                            SegmentedListItem(
                                onClick = { picking = slot },
                                shapes = shapes,
                                leadingContent = {
                                    Box(Modifier.size(40.dp).clip(CircleShape).background(color ?: defaults[slot] ?: Color.Gray).border(1.dp, scheme.outlineVariant, CircleShape))
                                },
                                supportingContent = { Text(colors[slot] ?: "As the look it starts from") },
                                trailingContent = if (color != null) ({
                                    TextButton(onClick = { colors.remove(slot) }, modifier = Modifier.semantics { contentDescription = "Reset $label" }) { Text("Reset") }
                                }) else null,
                                colors = rowColors(),
                            ) { Text(label) }
                        }
                    }
                }
            }
            item(key = "buttons") {
                Column(Modifier.padding(horizontal = 16.dp, vertical = 16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    // Once: a second tap would make a second theme and go back two pages.
                    Button(enabled = !saving && name.isNotBlank(), modifier = Modifier.fillMaxWidth().height(56.dp), onClick = {
                        saving = true
                        later({ core.saveTheme(id?.takeUnless { existing?.readOnly == true }, name, base, colors.toMap()) }, { saving = false }) { saved ->
                            NeedleApp.instance.themeVersion.value++
                            NeedleApp.instance.updateApp { it.copy(theme = saved) }
                            showMessage("Saved $name")
                            nav.back()
                        }
                    }) { Text("Save and use it") }
                    if (editable) Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        FilledTonalButton(enabled = !saving, modifier = Modifier.weight(1f), onClick = {
                            later({ core.exportTheme(existing!!.id) }) { file ->
                                exporting = file
                                tryOpen("file picker") { saveFile.launch(file.fileName) }
                            }
                        }) {
                            Icon(Icons.Rounded.IosShare, null, Modifier.size(18.dp).padding(end = 4.dp))
                            Text("Export…")
                        }
                        FilledTonalButton(enabled = !saving, modifier = Modifier.weight(1f), onClick = { askDelete = true }) {
                            Icon(Icons.Rounded.Delete, null, Modifier.size(18.dp).padding(end = 4.dp), tint = scheme.error)
                            Text("Delete", color = scheme.error)
                        }
                    }
                }
            }
        }
    }
    if (askDelete && existing != null) Confirm("Delete ${existing.name}?", "Needle goes back to Night. A theme you exported stays in its file.", "Delete", danger = true, onDismiss = { askDelete = false }) {
        saving = true
        later({ core.deleteTheme(existing.id) }, { saving = false }) {
            NeedleApp.instance.themeVersion.value++
            NeedleApp.instance.updateApp { it.copy(theme = "night") }
            showMessage("Deleted ${existing.name}")
            nav.back()
        }
    }
    picking?.let { slot ->
        ColorDialog(colorOf(colors[slot]) ?: defaults[slot] ?: Color.Gray, { picking = null }) { colors[slot] = hexOf(it); picking = null }
    }
}

/** A colour, chosen by hue, colourfulness and lightness, or typed as #rrggbb. */
@Composable
private fun ColorDialog(start: Color, onDismiss: () -> Unit, onPick: (Color) -> Unit) {
    val hsl = remember { FloatArray(3).also { androidx.core.graphics.ColorUtils.colorToHSL(start.toArgb(), it) } }
    var h by remember { mutableFloatStateOf(hsl[0]) }
    var s by remember { mutableFloatStateOf(hsl[1]) }
    var l by remember { mutableFloatStateOf(hsl[2]) }
    // A typed colour is kept as typed; moving a slider makes the colour the sliders' again.
    var exact by remember { mutableStateOf<Color?>(null) }
    val color = exact ?: Color.hsl(h, s, l)
    var typed by remember { mutableStateOf(hexOf(color)) }
    fun slid() {
        exact = null
        typed = hexOf(Color.hsl(h, s, l))
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Colour") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Box(Modifier.fillMaxWidth().heightIn(min = 64.dp).clip(M3Corners.Cover).background(color))
                Text("Hue", style = MaterialTheme.typography.labelLarge)
                M3Slider(h, { h = it; slid() }, Modifier.semantics { contentDescription = "Hue" }, valueRange = 0f..359f, valueLabel = { "%.0f°".format(it) })
                Text("Colourfulness", style = MaterialTheme.typography.labelLarge)
                M3Slider(s, { s = it; slid() }, Modifier.semantics { contentDescription = "Colourfulness" })
                Text("Lightness", style = MaterialTheme.typography.labelLarge)
                M3Slider(l, { l = it; slid() }, Modifier.semantics { contentDescription = "Lightness" })
                TextField(typed, { t ->
                    typed = t
                    colorOf(t.trim())?.let { c ->
                        exact = c
                        val out = FloatArray(3)
                        androidx.core.graphics.ColorUtils.colorToHSL(c.toArgb(), out)
                        h = out[0]; s = out[1]; l = out[2]
                    }
                }, singleLine = true, label = { Text("Hex") }, modifier = Modifier.fillMaxWidth())
            }
        },
        confirmButton = { TextButton(onClick = { onPick(color) }) { Text("Use it") } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}
