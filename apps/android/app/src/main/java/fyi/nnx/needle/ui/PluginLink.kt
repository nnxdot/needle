package fyi.nnx.needle.ui

import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.border
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material3.Icon
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.core.PluginOffer
import fyi.nnx.needle.core.SongSource
import kotlinx.coroutines.launch

/*
 * Settings › Plugins: "Add from a link…" (DESIGN part 3). A field for the link, then what the
 * link offers just as it is (name, version, where it is from, what it may do, the heavy note),
 * with Add and Cancel. Nothing is added or run before the yes; the plugin comes turned off.
 * "Update now" looks at every plugin added from a link; an update that may do more waits for a
 * yes. The words are the computer's.
 */

/** What "Update now" says, in one line. */
fun updatesLine(applied: List<String>, failed: List<String>, waiting: Int): String {
    val said = applied.map { line -> line.substringBeforeLast(' ').let { name -> "$name is now ${line.substringAfterLast(' ')}." } } +
        failed.map { line -> "${line.substringBefore(':')} could not be updated:${line.substringAfter(':')}" }
    return if (said.isEmpty() && waiting == 0) "Every plugin from a link is up to date." else said.joinToString(" ")
}

@OptIn(androidx.compose.foundation.layout.ExperimentalLayoutApi::class)
@Composable
fun PluginLinks(onChanged: () -> Unit, first: @Composable () -> Unit = {}) {
    val scope = rememberCoroutineScope()
    var open by remember { mutableStateOf(false) }
    var link by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var updating by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var offer by remember { mutableStateOf<PluginOffer?>(null) }
    var waiting by remember { mutableStateOf(emptyList<PluginOffer>()) }
    // Updates the daily check found that wait for a yes.
    LaunchedEffect(Unit) { waiting = offMain { core.waitingPluginUpdates() }.getOrDefault(emptyList()) }
    fun install(o: PluginOffer, update: Boolean) {
        busy = true
        scope.launch {
            offMain { core.installPluginOffer(o.token) }
                .onSuccess {
                    waiting = waiting.filter { it.id != o.id }
                    if (update) showMessage("${o.name} is updated.") else {
                        offer = null
                        open = false
                        link = ""
                        showMessage("Added ${o.name}. It is off until you turn it on.")
                    }
                    onChanged()
                }
                .onFailure { error = it.message ?: "It could not be added." }
            busy = false
        }
    }
    Column(Modifier.animateContentSize()) {
        FlowRow(Modifier.padding(horizontal = Edge, vertical = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            first()
            FilledTonalButton(onClick = { open = true; error = null }, enabled = !open) { Text("Add from a link…") }
            TextButton(enabled = !updating, onClick = {
                updating = true
                scope.launch {
                    offMain { core.updateLinkedPlugins() }.onSuccess { u ->
                        waiting = (waiting + u.waiting).distinctBy { it.id }
                        showMessage(updatesLine(u.applied, u.failed, u.waiting.size))
                        onChanged()
                    }.onFailure { showMessage(it.message ?: "Could not look for updates") }
                    updating = false
                }
            }) { Text(if (updating) "Updating…" else "Update now") }
        }
        waiting.forEach { w -> OfferCard(w, update = true, busy = busy, onYes = { install(w, true) }, onNo = { scope.launch { offMain { core.forgetPluginOffer(w.token) } }; waiting = waiting - w }) }
        if (open) {
            Column(Modifier.fillMaxWidth().padding(horizontal = Edge, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("Add a plugin from a link", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                OutlinedTextField(
                    value = link,
                    onValueChange = { link = it },
                    label = { Text("Link") },
                    placeholder = { Text("https://…/plugin.json") },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go),
                    modifier = Modifier.remoteEscape().fillMaxWidth(),
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Button(enabled = !busy && link.isNotBlank(), onClick = {
                        busy = true
                        error = null
                        offer?.let { old -> scope.launch { offMain { core.forgetPluginOffer(old.token) } } }
                        offer = null
                        val asked = link.trim()
                        scope.launch {
                            offMain { core.lookAtPluginLink(asked) }.onSuccess { offer = it }.onFailure { error = it.message ?: "Nothing could be read at that link." }
                            busy = false
                        }
                    }) { Text(if (busy && offer == null) "Looking…" else "Look") }
                    TextButton(onClick = {
                        offer?.let { old -> scope.launch { offMain { core.forgetPluginOffer(old.token) } } }
                        offer = null
                        open = false
                        error = null
                    }) { Text("Cancel") }
                }
                Text("Needle shows what the plugin is and what it may do. Nothing is added or run until you say yes.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                error?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error) }
            }
            offer?.let { o ->
                OfferCard(o, update = false, busy = busy, onYes = { install(o, false) }, onNo = {
                    scope.launch { offMain { core.forgetPluginOffer(o.token) } }
                    offer = null
                })
            }
        }
    }
}

/** The words for a plugin not from the Needle team (the core's, the same on every system). */
val PluginWords: fyi.nnx.needle.core.PluginWarning by lazy { fyi.nnx.needle.core.pluginWarning() }

/** The warning before Add for an unverified plugin: a quiet note in the app's own surface. */
@Composable
fun UnverifiedNote(modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    Row(
        modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(scheme.surfaceContainerHighest).padding(horizontal = 12.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Icon(Icons.Rounded.Info, contentDescription = null, tint = scheme.onSurfaceVariant, modifier = Modifier.padding(top = 1.dp).size(18.dp))
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(PluginWords.title, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
            Text(PluginWords.text, style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
        }
    }
}

/** What a link offers: name and version, where it is from, what it may do, Add and Cancel. */
@OptIn(androidx.compose.foundation.layout.ExperimentalLayoutApi::class)
@Composable
private fun OfferCard(offer: PluginOffer, update: Boolean, busy: Boolean, onYes: () -> Unit, onNo: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val texts = if (update && offer.newPermissions.isNotEmpty()) offer.newPermissions else offer.permissions
    Column(
        Modifier.padding(horizontal = Edge, vertical = 8.dp).fillMaxWidth().softLine().padding(vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            SourceMark(SongSource(offer.id, offer.name, offer.mark, "catalogue"), 16.dp, tint = scheme.onSurface)
            val installed = offer.installedVersion
            Text(
                if (update && installed != null) "${offer.name} ${offer.version} (you have $installed)" else "${offer.name}  ${offer.version}",
                style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.weight(1f, fill = false),
            )
        }
        // Each on its own line (the owner's fault, 2026-11-25): side by side, a long link or a
        // file's path took the whole width and squeezed the author into a strip, one letter a line.
        if (offer.author.isNotBlank()) Text("By ${offer.author}", style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant)
        Text(
            if (offer.secure) "From ${offer.from}" else "From ${offer.from} · not over https",
            style = MaterialTheme.typography.bodyMedium,
            color = if (offer.secure) scheme.onSurfaceVariant else scheme.error,
            maxLines = 3,
            overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
        )
        if (offer.description.isNotBlank()) Text(offer.description, style = MaterialTheme.typography.bodyMedium)
        // Not from the Needle team (any link but needle.nnx.fyi): the core's own words, calm and
        // short, so Add stays in view. Nothing is blocked.
        if (!offer.verified) UnverifiedNote()
        if (update && offer.newPermissions.isNotEmpty()) Text("This version asks for more:", style = MaterialTheme.typography.bodyMedium)
        if (texts.isNotEmpty()) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                texts.forEach { t ->
                    Text(
                        t,
                        style = MaterialTheme.typography.labelLarge,
                        color = scheme.onSurfaceVariant,
                        modifier = Modifier.border(1.dp, scheme.outlineVariant, CircleShape).padding(horizontal = 10.dp, vertical = 4.dp),
                    )
                }
            }
        }
        if (offer.permissions.isEmpty()) Text("Needs no permissions.", style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
        if (offer.heavy) Text(offer.heavyText, style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
        // The offer comes in below the link's field: Add is scrolled into view (a phone).
        val addInView = remember { androidx.compose.foundation.relocation.BringIntoViewRequester() }
        LaunchedEffect(offer.token) { kotlinx.coroutines.delay(150); runCatching { addInView.bringIntoView() } }
        Row(Modifier.bringIntoViewRequester(addInView), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button(enabled = !busy, onClick = onYes) { Text(if (update) "Update" else "Add") }
            TextButton(onClick = onNo) { Text(if (update) "Not now" else "Cancel") }
        }
        if (!update) Text("It comes turned off. Turn it on in the list below.", style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
    }
}
