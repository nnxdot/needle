package fyi.nnx.needle.m3e.extras

import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Extension
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.Link
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Lyrics
import androidx.compose.material.icons.rounded.PhoneAndroid
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.PowerSettingsNew
import androidx.compose.material.icons.rounded.Security
import androidx.compose.material.icons.rounded.SystemUpdateAlt
import androidx.compose.material.icons.rounded.Verified
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedListItem
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.PluginItem
import fyi.nnx.needle.core.PluginOffer
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.kit.CheckSwitch
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.kit.M3Page
import fyi.nnx.needle.m3e.kit.SettingsGroup
import fyi.nnx.needle.m3e.kit.SettingsIcon
import fyi.nnx.needle.m3e.settings.GroupNote
import fyi.nnx.needle.m3e.settings.rowColors
import fyi.nnx.needle.ui.PluginWords
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.SettingsSection
import fyi.nnx.needle.ui.Sources
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.offMain
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.updatesLine
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/*
 * Sources and plugins (drawing more "Sources and plugins"): your music first (this phone, the
 * servers built into Needle, Apple Music), then the plugins, each with a switch; Needle's own
 * plugins and a plugin from a link at the foot. A plugin's page: what it is, its switch, what it
 * may do, its server or account, its commands.
 */

/** A plugin's round icon: what it mostly does. */
private fun PluginItem.icon(): ImageVector = when {
    source != null -> Icons.Rounded.LibraryMusic
    findsLyrics -> Icons.Rounded.Lyrics
    effects.isNotEmpty() -> Icons.Rounded.GraphicEq
    else -> Icons.Rounded.Extension
}

/** "description · version", the plugin row's second line (its problem instead, if it has one). */
private fun PluginItem.line(): String =
    error ?: listOf(description, version).filter { it.isNotBlank() }.joinToString(" · ")

/** Route.Plugins. On a tablet's Settings the page sits in the pane: no Back there. */
@Composable
fun PluginsScreen(onBack: (() -> Unit)? = LocalNav.current.backOrNull()) {
    val nav = LocalNav.current
    val all = rememberPlugins()
    val servers = all?.filter { it.builtIn && it.source != null }.orEmpty()
    val plugins = all?.filter { !it.builtIn }
    val apple = rememberAppleStatus()
    var signingIn by remember { mutableStateOf<PluginItem?>(null) }
    val folders by fyi.nnx.needle.ui.rememberLoaded { folders() }
    M3Page("Sources and plugins", onBack = onBack) { padding ->
        LazyColumn(contentPadding = padding) {
            item(key = "music") {
                SettingsGroup("Your music") {
                    linkRow(Icons.Rounded.PhoneAndroid, "On this phone", phoneLine(folders?.size)) {
                        nav.open(Route.SettingsPage(SettingsSection.Library))
                    }
                    servers.forEach { server ->
                        val source = server.source!!
                        if (source.signedIn) {
                            linkRow(Icons.Rounded.LibraryMusic, source.name, serverLine(server)) {
                                nav.open(Route.SettingsPage(SettingsSection.Servers))
                            }
                        } else {
                            infoRow(Icons.Rounded.LibraryMusic, source.name, "Not signed in", trailing = {
                                FilledTonalButton(onClick = { signingIn = server }) { Text("Sign in") }
                            })
                        }
                    }
                    if (apple != null) {
                        if (apple.signedIn) linkRow(fyi.nnx.needle.ui.AppleMusicMark, "Apple Music", "Signed in · ${count(apple.songs.toInt(), "song")}") {
                            nav.open(Route.SettingsPage(SettingsSection.Servers))
                        } else infoRow(fyi.nnx.needle.ui.AppleMusicMark, "Apple Music", "Not signed in", trailing = {
                            FilledTonalButton(onClick = { nav.open(Route.SettingsPage(SettingsSection.Servers)) }) { Text("Sign in") }
                        })
                    }
                }
            }
            item(key = "plugins") {
                if (plugins == null) return@item
                if (plugins.isEmpty()) {
                    SettingsGroup("Plugins") { infoRow(Icons.Rounded.Extension, "No plugins yet", "Add Needle's plugins, or one from a link") }
                    return@item
                }
                SettingsGroup("Plugins") {
                    plugins.forEach { plugin -> pluginRow(plugin) { nav.open(Route.Plugin(plugin.id)) } }
                }
                GroupNote("Plugins run inside Needle, with only the permissions they list. A plugin from a link comes turned off.")
            }
            item(key = "add") { AddPlugins() }
        }
    }
    signingIn?.let { server ->
        // The sheet follows the server's state as the list is read again each second.
        val live = all?.firstOrNull { it.id == server.id } ?: server
        SignInSheet(live) { signingIn = null }
    }
}

private fun phoneLine(folders: Int?): String = when (folders) {
    null -> "Your music folders"
    0 -> "No music folder yet"
    else -> count(folders, "music folder")
}

/** A plugin in the list: its round icon, its name (with Verified or the core's quiet label), its line, its switch. */
private fun fyi.nnx.needle.m3e.kit.SettingsGroupScope.pluginRow(plugin: PluginItem, open: () -> Unit) {
    row { shapes ->
        val (on, set) = soonSwitch(plugin)
        SegmentedListItem(
            onClick = open,
            shapes = shapes,
            leadingContent = { SettingsIcon(plugin.icon()) },
            trailingContent = { CheckSwitch(on, { set(it) }) },
            supportingContent = {
                Text(
                    plugin.line(),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    color = if (plugin.error != null) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                )
            },
            colors = rowColors(),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(plugin.name, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                if (plugin.verified) Icon(Icons.Rounded.Verified, "Verified", Modifier.size(16.dp), tint = MaterialTheme.colorScheme.primary)
                else UnverifiedLabel()
            }
        }
    }
}

/** The core's quiet word for a plugin not from the Needle team ("Unverified"). */
@Composable
private fun UnverifiedLabel() {
    Text(
        PluginWords.label,
        style = MaterialTheme.typography.labelSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        maxLines = 1,
        modifier = Modifier.border(1.dp, MaterialTheme.colorScheme.outlineVariant, CircleShape).padding(horizontal = 6.dp, vertical = 1.dp),
    )
}

/**
 * A plugin's switch: it moves at once, then follows the plugin's answer (the list is read each
 * second), or goes back if none comes in 3 s.
 */
@Composable
private fun soonSwitch(plugin: PluginItem): Pair<Boolean, (Boolean) -> Unit> {
    var asked by remember(plugin.enabled) { mutableStateOf<Boolean?>(null) }
    LaunchedEffect(asked) { if (asked != null) { delay(3000); asked = null } }
    return (asked ?: plugin.enabled) to { on: Boolean ->
        asked = on
        core.setPluginEnabled(plugin.id, on)
        Sources.refreshSoon()
    }
}

/**
 * The foot of the page: updates waiting for a yes, "Add Needle's plugins" (the drawing's
 * full-width tonal button), a plugin from a link (look first, then Add), and Update now.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AddPlugins() {
    val scope = rememberCoroutineScope()
    var open by remember { mutableStateOf(false) }
    var link by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var updating by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var offer by remember { mutableStateOf<PluginOffer?>(null) }
    var waiting by remember { mutableStateOf(emptyList<PluginOffer>()) }
    LaunchedEffect(Unit) { waiting = offMain { core.waitingPluginUpdates() }.getOrDefault(emptyList()) }
    fun forget(o: PluginOffer) { scope.launch { offMain { core.forgetPluginOffer(o.token) } } }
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
                    Sources.refreshSoon()
                }
                .onFailure { error = it.message ?: "It could not be added." }
            busy = false
        }
    }
    Column(Modifier.animateContentSize()) {
        waiting.forEach { w -> OfferCard(w, update = true, busy = busy, onYes = { install(w, true) }, onNo = { forget(w); waiting = waiting - w }) }
        FilledTonalButton(
            onClick = {
                scope.launch {
                    val added = offMain { core.installBundledPlugins() }.getOrNull()
                    showMessage(if ((added ?: 0u) > 0u) "Added ${count(added!!.toInt(), "plugin")}" else "The plugins that come with Needle are all here")
                    Sources.refreshSoon()
                }
            },
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).height(56.dp),
        ) {
            Icon(Icons.Rounded.Add, null, Modifier.padding(end = 8.dp))
            Text("Add Needle's plugins")
        }
        FlowRow(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            TextButton(onClick = { open = true; error = null }, enabled = !open) {
                Icon(Icons.Rounded.Link, null, Modifier.size(18.dp).padding(end = 4.dp))
                Text("Add from a link…")
            }
            TextButton(enabled = !updating, onClick = {
                updating = true
                scope.launch {
                    offMain { core.updateLinkedPlugins() }.onSuccess { u ->
                        waiting = (waiting + u.waiting).distinctBy { it.id }
                        showMessage(updatesLine(u.applied, u.failed, u.waiting.size))
                        Sources.refreshSoon()
                    }.onFailure { showMessage(it.message ?: "Could not look for updates") }
                    updating = false
                }
            }) {
                Icon(Icons.Rounded.SystemUpdateAlt, null, Modifier.size(18.dp).padding(end = 4.dp))
                Text(if (updating) "Updating…" else "Update now")
            }
        }
        if (open) {
            Column(
                Modifier.padding(horizontal = 16.dp, vertical = 8.dp).fillMaxWidth().clip(M3Corners.Card).background(MaterialTheme.colorScheme.surfaceContainer).padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text("Add a plugin from a link", style = MaterialTheme.typography.titleMedium)
                TextField(
                    value = link,
                    onValueChange = { link = it },
                    label = { Text("Link") },
                    placeholder = { Text("https://…/plugin.json") },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go),
                    modifier = Modifier.fillMaxWidth(),
                )
                Text("Needle shows what the plugin is and what it may do. Nothing is added or run until you say yes.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                error?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error) }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilledTonalButton(onClick = {
                        offer?.let(::forget)
                        offer = null
                        open = false
                        error = null
                    }, modifier = Modifier.weight(1f)) { Text("Cancel") }
                    Button(enabled = !busy && link.isNotBlank(), modifier = Modifier.weight(1f), onClick = {
                        busy = true
                        error = null
                        offer?.let(::forget)
                        offer = null
                        val asked = link.trim()
                        scope.launch {
                            offMain { core.lookAtPluginLink(asked) }.onSuccess { offer = it }.onFailure { error = it.message ?: "Nothing could be read at that link." }
                            busy = false
                        }
                    }) { Text(if (busy && offer == null) "Looking…" else "Look") }
                }
            }
            offer?.let { o -> OfferCard(o, update = false, busy = busy, onYes = { install(o, false) }, onNo = { forget(o); offer = null }) }
        }
    }
}

/** What a link offers: name and version, where it is from, what it may do, Add and Cancel. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun OfferCard(offer: PluginOffer, update: Boolean, busy: Boolean, onYes: () -> Unit, onNo: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val texts = if (update && offer.newPermissions.isNotEmpty()) offer.newPermissions else offer.permissions
    Column(
        Modifier.padding(horizontal = 16.dp, vertical = 8.dp).fillMaxWidth().clip(M3Corners.Card).background(scheme.surfaceContainerHigh).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            SettingsIcon(Icons.Rounded.Extension)
            val installed = offer.installedVersion
            Text(
                if (update && installed != null) "${offer.name} ${offer.version} (you have $installed)" else "${offer.name}  ${offer.version}",
                style = MaterialTheme.typography.titleMedium,
                modifier = Modifier.weight(1f, fill = false),
            )
        }
        if (offer.author.isNotBlank()) Text("By ${offer.author}", style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant)
        Text(
            if (offer.secure) "From ${offer.from}" else "From ${offer.from} · not over https",
            style = MaterialTheme.typography.bodyMedium,
            color = if (offer.secure) scheme.onSurfaceVariant else scheme.error,
            maxLines = 3,
            overflow = TextOverflow.Ellipsis,
        )
        if (offer.description.isNotBlank()) Text(offer.description, style = MaterialTheme.typography.bodyMedium)
        if (!offer.verified) Row(
            Modifier.fillMaxWidth().clip(M3Corners.Thumb).background(scheme.surfaceContainerHighest).padding(12.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Icon(Icons.Rounded.Info, null, Modifier.size(18.dp), tint = scheme.onSurfaceVariant)
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(PluginWords.title, style = MaterialTheme.typography.titleSmall)
                Text(PluginWords.text, style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
            }
        }
        if (update && offer.newPermissions.isNotEmpty()) Text("This version asks for more:", style = MaterialTheme.typography.bodyMedium)
        if (texts.isNotEmpty()) FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            texts.forEach { t ->
                Text(t, style = MaterialTheme.typography.labelLarge, color = scheme.onSurfaceVariant, modifier = Modifier.border(1.dp, scheme.outlineVariant, CircleShape).padding(horizontal = 10.dp, vertical = 4.dp))
            }
        }
        if (offer.permissions.isEmpty()) Text("Needs no permissions.", style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
        if (offer.heavy) Text(offer.heavyText, style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
        Row(Modifier.padding(top = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilledTonalButton(onClick = onNo, modifier = Modifier.weight(1f)) { Text(if (update) "Not now" else "Cancel") }
            Button(enabled = !busy, onClick = onYes, modifier = Modifier.weight(1f)) { Text(if (update) "Update" else "Add") }
        }
        if (!update) Text("It comes turned off. Turn it on in the list.", style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
    }
}

/** Route.Plugin: what the plugin is, its switch, what it may do, its server or account, its commands. */
@Composable
fun PluginScreen(route: Route.Plugin) {
    val plugin = rememberPlugins()?.firstOrNull { it.id == route.id }
    M3Page(plugin?.name ?: "Plugin", subtitle = plugin?.let { p -> listOfNotNull(p.version.ifBlank { null }?.let { "Version $it" }, p.author.ifBlank { null }?.let { "by $it" }).joinToString(" · ").ifBlank { null } }) { padding ->
        if (plugin == null) return@M3Page
        LazyColumn(contentPadding = padding) {
            item(key = "about") {
                Column(Modifier.padding(horizontal = 20.dp, vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (plugin.description.isNotBlank()) Text(plugin.description, style = MaterialTheme.typography.bodyLarge)
                    plugin.error?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium) }
                }
            }
            item(key = "on") {
                SettingsGroup(null) {
                    row { shapes ->
                        val (on, set) = soonSwitch(plugin)
                        SegmentedListItem(
                            onClick = { set(!on) },
                            shapes = shapes,
                            leadingContent = { SettingsIcon(Icons.Rounded.PowerSettingsNew) },
                            trailingContent = { CheckSwitch(on, null) },
                            supportingContent = { Text(if (plugin.verified) "From the Needle team" else PluginWords.label) },
                            colors = rowColors(),
                        ) { Text("Turned on") }
                    }
                }
            }
            if (plugin.permissions.isNotEmpty()) item(key = "may") {
                SettingsGroup("It may") {
                    plugin.permissions.forEach { infoRow(Icons.Rounded.Security, it) }
                }
            }
            if (plugin.source != null && !plugin.builtIn) serverItems(plugin)
            item(key = "account") { SourceAccount(plugin.id) }
            val standalone = plugin.commands.filter { !it.forSongs }
            if (standalone.isNotEmpty() && plugin.enabled) item(key = "commands") {
                SettingsGroup("Commands") {
                    standalone.forEach { command ->
                        linkRow(Icons.Rounded.PlayArrow, command.title, trailing = { Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, null) }) {
                            core.runPluginCommand(plugin.id, command.id, emptyList())
                        }
                    }
                }
            }
            if (plugin.findsLyrics) item(key = "lyrics") { GroupNote("Finds lyrics: when a song has none of its own, Needle asks this plugin.") }
            if (plugin.effects.isNotEmpty()) item(key = "effects") { GroupNote("Sound effects: ${plugin.effects.joinToString(", ")}. Turn them on in Settings › Sound.") }
        }
    }
}
