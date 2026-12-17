package fyi.nnx.needle.m3e.extras

import androidx.compose.foundation.layout.imePadding
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Send
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.FileDownload
import androidx.compose.material.icons.rounded.FileUpload
import androidx.compose.material.icons.rounded.LinkOff
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.QrCodeScanner
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material.icons.rounded.Visibility
import androidx.compose.material.icons.rounded.VisibilityOff
import androidx.compose.material3.Button
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.PcSong
import fyi.nnx.needle.core.PcState
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.kit.ConnectedGroup
import fyi.nnx.needle.m3e.kit.CoverImage
import fyi.nnx.needle.m3e.kit.M3Page
import fyi.nnx.needle.m3e.kit.M3Slider
import fyi.nnx.needle.m3e.kit.SettingsGroup
import fyi.nnx.needle.m3e.kit.SettingsIcon
import fyi.nnx.needle.m3e.settings.GroupNote
import fyi.nnx.needle.m3e.settings.blockRow
import fyi.nnx.needle.m3e.settings.expandRow
import fyi.nnx.needle.m3e.settings.rowColors
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.tryOpen
import fyi.nnx.needle.ui.withPickedFile
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

/*
 * Connect to your computer (drawing more "Connect"): a card in the third colour with the computer
 * and what plays on it, Play here | On the computer, then Send, Search, Volume, Disconnect. Not
 * connected: scan the computer's QR code or type its address. And Sync: one locked file.
 */

/** Runs a call to the computer off the main thread, and says what went wrong. */
private fun pc(work: () -> Unit) {
    NeedleApp.instance.scope.launch(Dispatchers.IO) {
        runCatching { work() }.onFailure { showMessage(it.message ?: "Your computer did not answer") }
    }
}

/** Route.Connect. On a tablet's Settings the page sits in the pane: no Back there. */
@Composable
fun ConnectScreen(onBack: (() -> Unit)? = LocalNav.current.backOrNull()) {
    val scope = rememberCoroutineScope()
    var connected by remember { mutableStateOf(runCatching { core.pcConnected() }.getOrDefault(false)) }
    var busy by remember { mutableStateOf(!connected) }
    var state by remember { mutableStateOf<PcState?>(null) }
    fun connect(address: String) {
        if (busy) return
        busy = true
        scope.launch {
            val result = withContext(Dispatchers.IO) { runCatching { core.connectPc(address.trim()) } }
            busy = false
            result.onSuccess { connected = true; showMessage("Connected to Needle on your computer") }
                .onFailure { showMessage(it.message ?: "Could not connect") }
        }
    }
    LaunchedEffect(Unit) {
        if (!connected) {
            connected = withContext(Dispatchers.IO) { runCatching { core.reconnectPc() }.getOrDefault(false) }
            busy = false
        }
    }
    LaunchedEffect(connected) {
        while (connected) {
            state = withContext(Dispatchers.IO) { runCatching { core.pcState() }.getOrNull() }
            delay(1000)
        }
    }
    M3Page("Your computer", onBack = onBack) { padding ->
        LazyColumn(contentPadding = padding) {
            if (!connected) {
                item(key = "how") { NotConnected(busy, ::connect) }
                return@LazyColumn
            }
            item(key = "card") { ComputerCard(state) }
            item(key = "where") { WherePlays(state) }
            item(key = "rows") {
                SettingsGroup(null) {
                    linkRow(Icons.AutoMirrored.Rounded.Send, "Send to the computer", "What plays here goes on there", trailing = {}) {
                        pc { if (core.moveToPc() > 0u) showMessage("Playing on your computer now") }
                    }
                    expandRow(Icons.Rounded.Search, "Search your computer", "Play its songs here or there") { _ -> PcSearch() }
                    row { shapes ->
                        var volume by remember(state?.volume) { mutableStateOf(state?.volume ?: 1f) }
                        SegmentedListItem(
                            shapes = shapes,
                            leadingContent = { SettingsIcon(Icons.AutoMirrored.Rounded.VolumeUp) },
                            supportingContent = { M3Slider(volume, { volume = it }, onValueChangeFinished = { pc { core.pcVolume(volume) } }) },
                            colors = rowColors(),
                        ) { Text("Volume on the computer") }
                    }
                }
            }
            item(key = "disconnect") {
                FilledTonalButton(
                    onClick = { core.disconnectPc(); connected = false; state = null },
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp).height(52.dp),
                ) {
                    Icon(Icons.Rounded.LinkOff, null, Modifier.padding(end = 8.dp))
                    Text("Disconnect")
                }
            }
        }
    }
}

/** How to connect: scan the computer's QR code, or type its address. */
@Composable
private fun NotConnected(busy: Boolean, connect: (String) -> Unit) {
    val context = LocalContext.current
    var link by remember { mutableStateOf("") }
    Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Column(
            Modifier.fillMaxWidth().clip(M3Corners.Card).background(MaterialTheme.colorScheme.tertiaryContainer).padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Box(Modifier.size(52.dp).clip(CircleShape).background(MaterialTheme.colorScheme.tertiary), contentAlignment = Alignment.Center) {
                Icon(Icons.Rounded.Computer, null, tint = MaterialTheme.colorScheme.onTertiary)
            }
            Text("Control Needle on your computer, play its music here, and move what plays from one to the other.", style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onTertiaryContainer)
            Text("On the computer, turn on the phone remote in Settings › Playback. Both need to be on the same network.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onTertiaryContainer)
        }
        Button(enabled = !busy, modifier = Modifier.fillMaxWidth().height(56.dp), onClick = {
            val scanner = GmsBarcodeScanning.getClient(context, GmsBarcodeScannerOptions.Builder().setBarcodeFormats(Barcode.FORMAT_QR_CODE).build())
            scanner.startScan()
                .addOnSuccessListener { code -> code.rawValue?.let(connect) }
                .addOnFailureListener { showMessage("The scanner could not start: ${it.message}") }
        }) {
            Icon(Icons.Rounded.QrCodeScanner, null, Modifier.padding(end = 8.dp))
            Text("Scan the QR code")
        }
        TextField(
            link, { link = it },
            label = { Text("Or its address") },
            placeholder = { Text("http://192.168.1.5:47380/r/…") },
            singleLine = true,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
            modifier = Modifier.fillMaxWidth(),
        )
        FilledTonalButton(enabled = !busy && link.isNotBlank(), onClick = { connect(link) }, modifier = Modifier.fillMaxWidth().height(52.dp)) {
            Text(if (busy) "Connecting…" else "Connect")
        }
    }
}

/** The tertiary card: the computer, then what plays on it, with Play/Pause and skips. */
@Composable
private fun ComputerCard(state: PcState?) {
    val scheme = MaterialTheme.colorScheme
    val current = state?.current
    Column(
        Modifier.padding(horizontal = 16.dp, vertical = 8.dp).fillMaxWidth().clip(M3Corners.Card).background(scheme.tertiaryContainer).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            Box(Modifier.size(52.dp).clip(CircleShape).background(scheme.tertiary), contentAlignment = Alignment.Center) {
                Icon(Icons.Rounded.Computer, null, tint = scheme.onTertiary)
            }
            Column {
                Text("Your computer", style = MaterialTheme.typography.titleLarge, color = scheme.onTertiaryContainer)
                Text("Connected to Needle on your computer", style = MaterialTheme.typography.bodyMedium, color = scheme.onTertiaryContainer.copy(alpha = 0.8f))
            }
        }
        Row(
            Modifier.fillMaxWidth().clip(M3Corners.Cover).background(scheme.surfaceContainerLowest.copy(alpha = 0.6f)).padding(10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            CoverImage(current?.cover, Modifier.size(52.dp), shape = M3Corners.Thumb)
            Column(Modifier.weight(1f)) {
                Text(current?.title ?: "Nothing playing", style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(current?.artist ?: "on your computer", style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            IconButton(onClick = { pc { core.pcDo("previous") } }) { Icon(Icons.Rounded.SkipPrevious, "Previous") }
            FilledIconButton(
                onClick = { pc { core.pcDo("toggle") } },
                colors = IconButtonDefaults.filledIconButtonColors(containerColor = scheme.tertiary, contentColor = scheme.onTertiary),
            ) { Icon(if (state?.playing == true) Icons.Rounded.Pause else Icons.Rounded.PlayArrow, if (state?.playing == true) "Pause on the computer" else "Play on the computer") }
            IconButton(onClick = { pc { core.pcDo("next") } }) { Icon(Icons.Rounded.SkipNext, "Next") }
        }
    }
}

/** Play here | On the computer: where the music plays. Moving it carries the song and its place. */
@Composable
private fun WherePlays(state: PcState?) {
    val shown by NeedleApp.instance.remoteShown.collectAsState()
    // The choice moves at once; the app's own state follows a moment later.
    var asked by remember(shown) { mutableStateOf<Int?>(null) }
    val selected = asked ?: if (shown || (state?.playing == true && NeedleApp.instance.playback.value?.playing != true)) 1 else 0
    ConnectedGroup(
        listOf("Play here", "On the computer"),
        selected,
        { i ->
            asked = i
            if (i == 0) {
                pc { if (core.moveFromPc()) showMessage("Playing here now") }
                NeedleApp.instance.openPlayer.tryEmit(Unit)
            } else {
                pc { if (core.moveToPc() > 0u) showMessage("Playing on your computer now") }
            }
        },
        Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
    )
}

/** The computer's songs: a field, then each song with Play here and Play on the computer. */
@Composable
private fun PcSearch() {
    var query by remember { mutableStateOf("") }
    var found by remember { mutableStateOf<List<PcSong>>(emptyList()) }
    LaunchedEffect(query) {
        delay(300)
        found = if (query.isBlank()) emptyList() else withContext(Dispatchers.IO) { runCatching { core.pcSearch(query) }.getOrDefault(emptyList()) }
    }
    Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        TextField(query, { query = it }, placeholder = { Text("Songs, albums, artists") }, leadingIcon = { Icon(Icons.Rounded.Search, null) }, singleLine = true, modifier = Modifier.fillMaxWidth())
        found.take(30).forEach { song ->
            var menu by remember(song.id) { mutableStateOf(false) }
            Row(
                Modifier.fillMaxWidth().clip(M3Corners.Thumb).clickable { menu = !menu }.padding(vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                CoverImage(song.cover, Modifier.size(44.dp), shape = M3Corners.Thumb)
                Column(Modifier.weight(1f)) {
                    Text(song.title, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(song.artist, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            if (menu) Row(Modifier.padding(start = 56.dp, bottom = 6.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilledTonalButton(onClick = {
                    pc { core.playFromPc(listOf(song), 0u, 0.0) }
                    NeedleApp.instance.openPlayer.tryEmit(Unit)
                    menu = false
                }) { Text("Play here") }
                TextButton(onClick = { pc { core.pcPlay(listOf(song.id)) }; menu = false }) { Text("On the computer") }
            }
        }
    }
}

/** Route.Sync: history, ratings and playlists in one locked file, to and from a computer. */
@Composable
fun SyncScreen(onBack: (() -> Unit)? = LocalNav.current.backOrNull()) {
    val context = LocalContext.current
    var passphrase by remember { mutableStateOf("") }
    var shown by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    fun run(work: suspend () -> String) {
        busy = true
        NeedleApp.instance.scope.launch {
            val message = runCatching { withContext(Dispatchers.IO) { work() } }.fold({ it }, { it.message ?: "It did not work" })
            busy = false
            showMessage(message)
        }
    }
    val save = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { uri ->
        uri ?: return@rememberLauncherForActivityResult
        run {
            val file = File(context.cacheDir, "needle-sync.bin")
            core.exportSync(file.absolutePath, passphrase)
            context.contentResolver.openOutputStream(uri)!!.use { out -> file.inputStream().use { it.copyTo(out) } }
            file.delete()
            "Saved your history, ratings, and playlists"
        }
    }
    val read = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        uri ?: return@rememberLauncherForActivityResult
        run {
            val report = withPickedFile(context, uri) { core.importSync(it, passphrase) }
            NeedleApp.instance.libraryChanged()
            "Matched ${count(report.songsMatched.toInt(), "song")}, added ${count(report.listensAdded.toInt(), "listen")} and ${count(report.playlistsAdded.toInt(), "playlist")}" +
                if (report.songsNotFound > 0u) ". ${count(report.songsNotFound.toInt(), "song")} not on this phone." else "."
        }
    }
    val ready = !busy && passphrase.length >= 12
    M3Page("Sync", Modifier.imePadding(), onBack = onBack) { padding ->
        LazyColumn(contentPadding = padding) {
            item(key = "about") {
                Text(
                    "Move your play history, ratings, and playlists between this phone and Needle on a computer, as one locked file. No music and no passwords are in it.",
                    style = MaterialTheme.typography.bodyLarge,
                    modifier = Modifier.padding(horizontal = 20.dp, vertical = 4.dp),
                )
            }
            item(key = "pass") {
                TextField(
                    passphrase, { passphrase = it },
                    label = { Text("Passphrase") },
                    singleLine = true,
                    visualTransformation = if (shown) VisualTransformation.None else PasswordVisualTransformation(),
                    trailingIcon = { IconButton(onClick = { shown = !shown }) { Icon(if (shown) Icons.Rounded.VisibilityOff else Icons.Rounded.Visibility, if (shown) "Hide the passphrase" else "Show the passphrase") } },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                    supportingText = { Text("At least 12 characters. Use the same one on both.") },
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 12.dp),
                )
            }
            item(key = "do") {
                SettingsGroup(null) {
                    linkRow(Icons.Rounded.FileUpload, "Save a sync file", "For Needle on a computer", enabled = ready, trailing = {}) {
                        tryOpen("file picker") { save.launch("library.needle") }
                    }
                    linkRow(Icons.Rounded.FileDownload, "Read a sync file", "From Needle on a computer", enabled = ready, trailing = {}) {
                        tryOpen("file picker") { read.launch(arrayOf("*/*")) }
                    }
                }
                GroupNote("On the computer: Settings › Library, under Move to another computer.")
            }
        }
    }
}
