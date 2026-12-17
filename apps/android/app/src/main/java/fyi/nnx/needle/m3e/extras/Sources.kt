package fyi.nnx.needle.m3e.extras

import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Logout
import androidx.compose.material.icons.rounded.AccountCircle
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.Dns
import androidx.compose.material.icons.rounded.DownloadForOffline
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Schedule
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material.icons.rounded.Visibility
import androidx.compose.material.icons.rounded.VisibilityOff
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.MaterialTheme
import fyi.nnx.needle.m3e.adaptive.AdaptiveBottomSheet
import androidx.compose.material3.SegmentedListItem
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.applemusic.AppleMusicHost
import fyi.nnx.needle.applemusic.AppleMusicToken
import fyi.nnx.needle.applemusic.TokenState
import fyi.nnx.needle.core.AppleMusicStatus
import fyi.nnx.needle.core.PluginItem
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.kit.CheckSwitch
import fyi.nnx.needle.m3e.kit.SettingsGroup
import fyi.nnx.needle.m3e.kit.SettingsIcon
import fyi.nnx.needle.m3e.settings.Confirm
import fyi.nnx.needle.m3e.settings.GroupNote
import fyi.nnx.needle.m3e.settings.rowColors
import fyi.nnx.needle.m3e.tabular
import fyi.nnx.needle.ui.AppleMusicMark
import fyi.nnx.needle.ui.Sources
import fyi.nnx.needle.ui.WebSignIns
import fyi.nnx.needle.ui.ago
import fyi.nnx.needle.ui.appleSyncProblem
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.isSyncingLine
import fyi.nnx.needle.ui.offMain
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.signInLine
import fyi.nnx.needle.ui.syncSummary
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/*
 * Where music comes from: the music servers built into Needle (Navidrome, Subsonic), Apple Music,
 * and a plugin's own account (a web sign-in such as the YouTube Music plugin's). Drawing more
 * "Sources and plugins" and "Sign in". Sign-in is Navidrome and Subsonic only (M3E.md).
 */

/** The plugins, read again every second while Needle is on screen, as they load and sync. */
@Composable
internal fun rememberPlugins(): List<PluginItem>? {
    var list by remember { mutableStateOf<List<PluginItem>?>(null) }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                list = withContext(Dispatchers.IO) { runCatching { core.plugins() }.getOrNull() }
                delay(1000)
            }
        }
    }
    return list
}

/** Apple Music's state, read again each second while it shows (a sync's count and time move). */
@Composable
internal fun rememberAppleStatus(): AppleMusicStatus? {
    var status by remember { mutableStateOf<AppleMusicStatus?>(null) }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                status = offMain { Sources.api.appleStatus() }.getOrNull()
                status?.let { if (Sources.appleSignedIn.value != it.signedIn) Sources.refresh() }
                delay(1000)
            }
        }
    }
    return status
}

/** A server's state in one short line ("Signed in · 12,408 songs"). */
internal fun serverLine(plugin: PluginItem): String {
    val source = plugin.source ?: return plugin.description
    return when {
        !source.signedIn -> "Not signed in"
        source.syncing -> "Updating the song list…"
        source.error != null -> "Can't reach the server"
        else -> "Signed in · ${count(source.songs.toInt(), "song")}"
    }
}

/** Settings › Music servers: each server built into Needle, then Apple Music. */
@Composable
fun MusicServersPage(padding: PaddingValues) {
    val servers = rememberPlugins()?.filter { it.builtIn && it.source != null }
    LazyColumn(contentPadding = padding) {
        servers?.forEach { serverItems(it) }
        appleMusicItems()
    }
}

/**
 * A music server: its card (icon, name, how it is now, a wavy line while it works), its numbers,
 * what to do with it, what its songs take on this phone, its switches, and Sign out. Signed out:
 * one row with Sign in…, which opens the sign-in sheet.
 */
internal fun LazyListScope.serverItems(plugin: PluginItem) {
    val source = plugin.source ?: return
    item(key = "card-${plugin.id}") { ServerCard(plugin) }
    if (!source.signedIn) {
        item(key = "signin-${plugin.id}") {
            var signing by remember { mutableStateOf(false) }
            SettingsGroup(null) {
                infoRow(Icons.Rounded.Dns, "Not signed in", "Address and account", trailing = {
                    FilledTonalButton(onClick = { signing = true }) { Text("Sign in…") }
                })
            }
            source.error?.let { GroupNote(it, error = true) }
            if (signing) SignInSheet(plugin) { signing = false }
        }
        return
    }
    item(key = "stats-${plugin.id}") { ServerStats(plugin) }
    item(key = "actions-${plugin.id}") {
        var askRefresh by remember { mutableStateOf(false) }
        SettingsGroup(null) {
            linkRow(Icons.Rounded.Sync, "Bring in songs again", "Ask the server for its songs", enabled = !source.syncing, trailing = {}) { core.sourceSync(plugin.id) }
            // The servers built into Needle can bring in everything afresh.
            if (plugin.builtIn) linkRow(Icons.Rounded.Refresh, "Refresh everything", "Every song and cover again", enabled = !source.syncing, trailing = {}) { askRefresh = true }
        }
        if (askRefresh) Confirm("Refresh everything?", "Needle gets every song and cover again. Songs no longer on the server leave your library.", "Refresh", onDismiss = { askRefresh = false }) {
            core.sourceRefresh(plugin.id)
        }
    }
    if (plugin.builtIn) item(key = "storage-${plugin.id}") { PhoneStorage(plugin) }
    if (source.switches.isNotEmpty()) item(key = "switches-${plugin.id}") {
        SettingsGroup("On the server") {
            source.switches.forEach { switch ->
                row { shapes ->
                    // Moves at once, then follows the server's answer (read each second).
                    var asked by remember(switch.on) { mutableStateOf<Boolean?>(null) }
                    LaunchedEffect(asked) { if (asked != null) { delay(3000); asked = null } }
                    val on = asked ?: switch.on
                    SegmentedListItem(
                        onClick = { asked = !on; core.sourceSwitch(plugin.id, switch.id, !on) },
                        shapes = shapes,
                        leadingContent = { SettingsIcon(Icons.Rounded.Tune) },
                        trailingContent = { CheckSwitch(on, null) },
                        supportingContent = switch.detail.ifBlank { null }?.let { { Text(it) } },
                        colors = rowColors(),
                    ) { Text(switch.label) }
                }
            }
        }
    }
    item(key = "signout-${plugin.id}") {
        var askSignOut by remember { mutableStateOf(false) }
        SettingsGroup(null) {
            row { shapes ->
                SegmentedListItem(
                    onClick = { askSignOut = true },
                    shapes = shapes,
                    leadingContent = { SettingsIcon(Icons.AutoMirrored.Rounded.Logout) },
                    supportingContent = { Text("Its songs leave your library") },
                    colors = rowColors(),
                ) { Text("Sign out", color = MaterialTheme.colorScheme.error) }
            }
        }
        if (askSignOut) Confirm("Sign out of ${source.name}?", "Its songs leave your library. You can sign in again at any time.", "Sign out", danger = true, onDismiss = { askSignOut = false }) {
            core.sourceSignOut(plugin.id)
        }
    }
}

/**
 * The head of a source (a server, Apple Music): its round icon and name, how it is now with a
 * coloured dot, a wavy line while it works, its problem in the error colour. A tonal card.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun SourceCard(icon: ImageVector, name: String, dot: Color?, status: String?, busy: Boolean = false, error: String? = null) {
    Column(
        Modifier.padding(horizontal = 16.dp, vertical = 8.dp).fillMaxWidth().clip(M3Corners.Card).background(MaterialTheme.colorScheme.surfaceContainerHigh).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            Box(Modifier.size(52.dp).clip(CircleShape).background(MaterialTheme.colorScheme.primaryContainer), contentAlignment = Alignment.Center) {
                Icon(icon, null, Modifier.size(28.dp), tint = MaterialTheme.colorScheme.onPrimaryContainer)
            }
            Column(Modifier.weight(1f)) {
                Text(name, style = MaterialTheme.typography.titleLarge)
                if (status != null && dot != null) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Box(Modifier.size(8.dp).clip(CircleShape).background(dot))
                    Text(status, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
        if (busy) LinearWavyProgressIndicator(Modifier.fillMaxWidth())
        if (error != null) Text(error, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error)
    }
}

/** The green of "Connected", the one colour not from the scheme (a status light). */
private val Connected = Color(0xFF3DBA5C)

@Composable
private fun ServerCard(plugin: PluginItem) {
    val source = plugin.source ?: return
    val error = source.error
    val (dot, status) = when {
        !source.signedIn -> null to null
        source.syncing -> MaterialTheme.colorScheme.primary to (if (source.received > 0u) "Updating the song list… ${count(source.received.toInt(), "song")} so far" else "Asking the server for its songs…")
        error != null -> MaterialTheme.colorScheme.error to "Can't reach the server"
        source.coversLeft > 0u -> MaterialTheme.colorScheme.primary to "Bringing in covers… ${count(source.coversLeft.toInt(), "cover")} to go"
        else -> Connected to "Connected"
    }
    SourceCard(Icons.Rounded.Dns, source.name, dot, status, busy = source.signedIn && (source.syncing || source.coversLeft > 0u), error = error.takeIf { source.signedIn && !source.syncing })
}

/** The server's numbers on four tiles: songs, albums, artists, and when it was last updated. */
@Composable
private fun ServerStats(plugin: PluginItem) {
    val source = plugin.source ?: return
    val stats by produceState<List<ULong>?>(null, plugin.id, source.songs, source.syncedAt) {
        value = withContext(Dispatchers.IO) { runCatching { core.sourceStats(plugin.id) }.getOrNull() }
    }
    val updated = source.syncedAt?.let {
        val now = System.currentTimeMillis()
        if (now - it * 1000 < 60_000) "Just now"
        else android.text.format.DateUtils.getRelativeTimeSpanString(it * 1000, now, android.text.format.DateUtils.MINUTE_IN_MILLIS, android.text.format.DateUtils.FORMAT_ABBREV_RELATIVE).toString()
    } ?: "Not yet"
    val number = java.text.NumberFormat.getIntegerInstance()
    // A number not read yet is no tile: never a dash.
    val tiles = listOfNotNull(
        Triple(Icons.Rounded.MusicNote, number.format(source.songs.toLong()), "Songs"),
        stats?.getOrNull(0)?.let { Triple(Icons.Rounded.Album, number.format(it.toLong()), "Albums") },
        stats?.getOrNull(1)?.let { Triple(Icons.Rounded.Person, number.format(it.toLong()), "Artists") },
        Triple(Icons.Rounded.Schedule, updated, "Updated"),
    )
    Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        tiles.forEach { (icon, value, label) ->
            Column(
                Modifier.weight(1f).clip(M3Corners.Cover).background(MaterialTheme.colorScheme.surfaceContainer).padding(12.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Icon(icon, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.primary)
                Text(value, style = MaterialTheme.typography.titleMedium.tabular, maxLines = 1, softWrap = false, autoSize = androidx.compose.foundation.text.TextAutoSize.StepBased(minFontSize = 11.sp, maxFontSize = 16.sp))
                Text(label, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

/** What one server's songs take on this phone: a count and a size, in words. */
private fun usage(context: android.content.Context, use: List<ULong>?): String {
    val songs = use?.getOrNull(0)?.toInt() ?: 0
    val bytes = use?.getOrNull(1)?.toLong() ?: 0L
    return if (songs == 0) "None" else "${count(songs, "song")} · ${android.text.format.Formatter.formatShortFileSize(context, bytes)}"
}

/** The songs kept on purpose and the songs played lately, each with a way to give the space back. */
@Composable
private fun PhoneStorage(server: PluginItem) {
    val context = LocalContext.current
    var refresh by remember { mutableIntStateOf(0) }
    var kept by remember { mutableStateOf<List<ULong>?>(null) }
    var cached by remember { mutableStateOf<List<ULong>?>(null) }
    LaunchedEffect(server.id, refresh) {
        while (true) {
            withContext(Dispatchers.IO) {
                kept = runCatching { core.keptUsage(server.id) }.getOrNull()
                cached = runCatching { core.streamCacheUsage(server.id) }.getOrNull()
            }
            delay(5000)
        }
    }
    var asking by remember { mutableStateOf<String?>(null) }
    val keptSongs = kept?.getOrNull(0)?.toInt() ?: 0
    val cachedSongs = cached?.getOrNull(0)?.toInt() ?: 0
    val cachedSize = android.text.format.Formatter.formatShortFileSize(context, cached?.getOrNull(1)?.toLong() ?: 0L)
    SettingsGroup("On this phone") {
        infoRow(Icons.Rounded.DownloadForOffline, "Kept offline", usage(context, kept), trailing = {
            if (keptSongs > 0) TextButton(onClick = { asking = "kept" }) { Text("Stop keeping all") }
        })
        infoRow(Icons.Rounded.History, "Played lately", "They play again without the network · ${usage(context, cached)}", trailing = {
            if (cachedSongs > 0) TextButton(onClick = { asking = "cache" }) { Text("Free space") }
        })
    }
    when (asking) {
        "kept" -> Confirm("Stop keeping ${count(keptSongs, "song")}?", "They stay on this phone until the space is needed, then they stream again.", "Stop keeping", onDismiss = { asking = null }) {
            NeedleApp.instance.scope.launch(Dispatchers.IO) {
                runCatching { core.forgetKept(server.id) }
                    .onSuccess { showMessage("Stopped keeping ${count(it.toInt(), "song")}") }
                    .onFailure { showMessage(it.message ?: "Could not stop keeping the songs") }
                refresh++
            }
        }
        "cache" -> Confirm("Free $cachedSize?", "These songs stream again the next time you play them. Songs you kept stay.", "Free space", onDismiss = { asking = null }) {
            NeedleApp.instance.scope.launch(Dispatchers.IO) {
                runCatching { core.clearStreamCache(server.id) }
                    .onSuccess { showMessage("Freed the space of ${count(it.toInt(), "song")}") }
                    .onFailure { showMessage(it.message ?: "Could not free the space") }
                refresh++
            }
        }
    }
}

/**
 * The sign-in sheet (drawing more "Sign in"): the server's round icon and name, then filled text
 * fields (the field you are in gets the accent underline and label), the address note, the
 * password's eye, "Your password stays on this phone", and Cancel | Sign in. It closes by itself
 * once the server says yes; the server's no shows in the sheet.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun SignInSheet(plugin: PluginItem, onClose: () -> Unit) {
    val source = plugin.source ?: return
    val fields = remember(plugin.id) { mutableStateMapOf<String, String>() }
    var signingIn by remember { mutableStateOf(false) }
    var asked by remember { mutableStateOf(false) }
    // Once the plugins say signed in (read each second by the page), the sheet is done.
    LaunchedEffect(source.signedIn, asked) { if (asked && source.signedIn) onClose() }
    // A server can take a few seconds to answer; then the button comes back.
    LaunchedEffect(signingIn) { if (signingIn) { delay(5000); signingIn = false } }
    AdaptiveBottomSheet(onDismissRequest = onClose, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true), containerColor = MaterialTheme.colorScheme.surfaceContainerLow) {
        Column(
            Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp).navigationBarsPadding().imePadding().padding(bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                Box(Modifier.size(52.dp).clip(CircleShape).background(MaterialTheme.colorScheme.secondaryContainer), contentAlignment = Alignment.Center) {
                    Icon(Icons.Rounded.Dns, null, tint = MaterialTheme.colorScheme.onSecondaryContainer)
                }
                Column {
                    Text(source.name, style = MaterialTheme.typography.headlineSmall)
                    Text("Sign in to your server", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            Spacer(Modifier.height(4.dp))
            source.fields.forEachIndexed { i, field ->
                var shown by remember { mutableStateOf(false) }
                TextField(
                    value = fields[field.id] ?: "",
                    onValueChange = { fields[field.id] = it },
                    label = { Text(field.label) },
                    placeholder = { Text(field.placeholder) },
                    singleLine = true,
                    // The first field is the address: its note under it.
                    supportingText = if (i == 0) ({ Text("The whole address, with http:// or https://.") }) else null,
                    visualTransformation = if (field.secret && !shown) PasswordVisualTransformation() else VisualTransformation.None,
                    trailingIcon = if (field.secret) ({
                        IconButton(onClick = { shown = !shown }) { Icon(if (shown) Icons.Rounded.VisibilityOff else Icons.Rounded.Visibility, if (shown) "Hide the password" else "Show the password") }
                    }) else null,
                    keyboardOptions = KeyboardOptions(keyboardType = if (field.secret) KeyboardType.Password else if (i == 0) KeyboardType.Uri else KeyboardType.Text),
                    modifier = Modifier.fillMaxWidth(),
                )
            }
            if (source.fields.any { it.secret }) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Icon(Icons.Rounded.Lock, null, Modifier.size(18.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                Text("Your password stays on this phone.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (asked && !signingIn) source.error?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium) }
            Row(Modifier.fillMaxWidth().padding(top = 4.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                FilledTonalButton(onClick = onClose, modifier = Modifier.weight(1f).height(52.dp)) { Text("Cancel") }
                Button(
                    enabled = !signingIn,
                    onClick = {
                        signingIn = true
                        asked = true
                        val sent = fields.toMap()
                        NeedleApp.instance.scope.launch(Dispatchers.IO) { runCatching { core.sourceSignIn(plugin.id, sent) } }
                    },
                    modifier = Modifier.weight(1f).height(52.dp),
                ) { Text(if (signingIn) "Signing in…" else "Sign in") }
            }
        }
    }
}

/**
 * Apple Music: its card, then by its state: not available (with Try again), Sign in… (Apple's own
 * window), or Update now, the quality note, and Sign out (its songs stay, marked missing).
 */
internal fun LazyListScope.appleMusicItems() {
    item(key = "apple") {
        val s = rememberAppleStatus() ?: return@item
        val view by AppleMusicHost.view.collectAsState()
        var askSignOut by remember { mutableStateOf(false) }
        val blocked = when (AppleMusicToken.state) {
            TokenState.NotSetUp -> "Apple Music is not set up in this build."
            TokenState.NoNetwork -> if (!s.signedIn) "Apple Music cannot be reached. Check the network." else null
            else -> null
        }
        val (dot, status) = when {
            !s.signedIn -> null to null
            s.syncing -> MaterialTheme.colorScheme.primary to "Getting your Apple Music library…"
            s.error != null -> MaterialTheme.colorScheme.error to (appleSyncProblem(s.error) ?: "")
            else -> Connected to run {
                val now = System.currentTimeMillis() / 1000
                "Signed in · ${count(s.songs.toInt(), "song")}" + s.lastSync?.let { " · updated ${ago(now - it)}" }.orEmpty()
            }
        }
        Column {
            SourceCard(AppleMusicMark, "Apple Music", dot, status, busy = s.signedIn && s.syncing)
            when {
                blocked != null && !view.signingIn -> SettingsGroup(null) {
                    infoRow(AppleMusicMark, "Not available", blocked, trailing = {
                        if (AppleMusicToken.state == TokenState.NoNetwork) TextButton(onClick = { AppleMusicToken.again(); AppleMusicHost.signIn() }) { Text("Try again") }
                    })
                }
                !s.signedIn -> {
                    SettingsGroup(null) {
                        infoRow(
                            AppleMusicMark, "Not signed in",
                            when {
                                view.windowOpen -> "Finish in Apple's window"
                                view.signingIn -> "Opening Apple's window…"
                                else -> "Your Apple Music account"
                            },
                            trailing = {
                                FilledTonalButton(enabled = !view.signingIn, onClick = { AppleMusicToken.again(); AppleMusicHost.signIn() }) {
                                    Text(if (view.signingIn) "Signing in…" else "Sign in…")
                                }
                            },
                        )
                    }
                    view.problem?.let { GroupNote(it, error = true) }
                }
                else -> {
                    SettingsGroup(null) {
                        linkRow(Icons.Rounded.Sync, "Update now", "Get your Apple Music library again", enabled = !s.syncing, trailing = {}) {
                            NeedleApp.instance.scope.launch(Dispatchers.IO) { runCatching { core.appleMusicUpdateNow() } }
                        }
                        row { shapes ->
                            SegmentedListItem(
                                onClick = { askSignOut = true },
                                shapes = shapes,
                                leadingContent = { SettingsIcon(Icons.AutoMirrored.Rounded.Logout) },
                                supportingContent = { Text("Its songs stay, marked missing") },
                                colors = rowColors(),
                            ) { Text("Sign out", color = MaterialTheme.colorScheme.error) }
                        }
                    }
                    GroupNote("Songs play from Apple Music, up to 256 kbps AAC. They cannot be kept on this phone or saved as files.")
                }
            }
        }
        if (askSignOut) Confirm("Sign out of Apple Music?", "Its songs stay, marked missing, until you sign in again.", "Sign out", danger = true, onDismiss = { askSignOut = false }) {
            AppleMusicHost.signOut { error ->
                Sources.refresh()
                if (error != null) showMessage(error.message ?: "Could not sign out")
            }
        }
    }
}

/** The site a source signs in to: the core's `host`, else the cookie site's. */
private fun siteOf(source: fyi.nnx.needle.core.CatalogueSource): String {
    val web = source.webSignIn ?: return source.name
    return web.host.ifEmpty { runCatching { Uri.parse(web.cookieSite).host }.getOrNull() ?: source.name }
}

/** A sign-in on Google's pages (the risk line is about Google only). */
private fun isGoogle(source: fyi.nnx.needle.core.CatalogueSource): Boolean {
    val web = source.webSignIn ?: return false
    return listOf(web.startUrl, web.cookieSite).any { link ->
        val host = runCatching { Uri.parse(link).host }.getOrNull().orEmpty()
        host == "google.com" || host.endsWith(".google.com") || host == "youtube.com" || host.endsWith(".youtube.com")
    }
}

/**
 * A plugin's own account on its service's web page (the YouTube Music plugin's Google sign-in):
 * Sign in… opens the sign-in window; signed in, the playlists' sync and Sign out. As today
 * (ui/WebSignIn.kt), drawn in M3E groups.
 */
@Composable
internal fun SourceAccount(pluginId: String) {
    val list by Sources.list.collectAsState()
    val source = list.firstOrNull { it.id == pluginId && it.webSignIn != null } ?: return
    val states by WebSignIns.states.collectAsState()
    val state = states[source.id] ?: WebSignIns.State()
    val line = signInLine(source, state)
    if (!source.signedIn) {
        SettingsGroup("Account") {
            infoRow(
                Icons.Rounded.AccountCircle, "Not signed in",
                when {
                    state.windowOpen -> "Finish in the sign-in window"
                    state.signingIn -> "Signing in…"
                    else -> "Sign in to ${siteOf(source)} for ${source.name}"
                },
                trailing = {
                    FilledTonalButton(enabled = !state.signingIn, onClick = { WebSignIns.start(source) }) { Text(if (state.signingIn) "Signing in…" else "Sign in…") }
                },
            )
        }
        if (line != null) GroupNote(line, error = true)
        if (isGoogle(source)) GroupNote("Google may limit an account that signs in here. A spare account is safer.")
        return
    }
    var askSignOut by remember { mutableStateOf(false) }
    val status = source.syncStatus
    val syncing = isSyncingLine(status)
    LaunchedEffect(source.id) {
        while (true) {
            Sources.refresh()
            delay(if (isSyncingLine(Sources.list.value.firstOrNull { it.id == source.id }?.syncStatus.orEmpty())) 3_000 else 15_000)
        }
    }
    SettingsGroup("Account") {
        infoRow(Icons.Rounded.AccountCircle, "Signed in", "Home, search and the heart use your account")
        if (source.canEditPlaylists || status.isNotEmpty()) {
            infoRow(Icons.Rounded.Sync, "Playlists", syncSummary(status).first, trailing = {
                if (source.canEditPlaylists) FilledTonalButton(enabled = !syncing, onClick = {
                    NeedleApp.instance.scope.launch(Dispatchers.Main) {
                        withContext(Dispatchers.IO) { runCatching { core.sourceSyncPlaylists(source.id) } }
                            .onFailure { showMessage(it.message?.ifBlank { null } ?: "The playlists of ${source.name} could not sync now.") }
                        Sources.refresh()
                    }
                }) { Text("Sync now") }
            })
        }
        row { shapes ->
            SegmentedListItem(
                onClick = { askSignOut = true },
                shapes = shapes,
                leadingContent = { SettingsIcon(Icons.AutoMirrored.Rounded.Logout) },
                supportingContent = { Text("Home and search go back to the plain ones") },
                colors = rowColors(),
            ) { Text("Sign out", color = MaterialTheme.colorScheme.error) }
        }
    }
    syncSummary(status).second?.let { GroupNote(it) }
    if (askSignOut) Confirm("Sign out of ${source.name}?", "Needle forgets the account. You can sign in again at any time.", "Sign out", danger = true, onDismiss = { askSignOut = false }) {
        WebSignIns.signOut(source)
    }
}

