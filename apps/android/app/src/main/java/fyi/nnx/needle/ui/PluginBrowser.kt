package fyi.nnx.needle.ui

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import fyi.nnx.needle.core.PluginOffer
import fyi.nnx.needle.core.PluginRepository
import fyi.nnx.needle.core.RepositoryPlugin
import fyi.nnx.needle.core.SongSource
import kotlinx.coroutines.launch

/** A shared, inset-aware browser. Each style supplies its own permission review. */
@Composable
internal fun PluginBrowser(
    close: () -> Unit,
    changed: (String) -> Unit,
    review: @Composable (PluginOffer, Boolean, () -> Unit, () -> Unit) -> Unit,
) {
    var link by remember { mutableStateOf("") }
    var repositories by remember { mutableStateOf(emptyList<PluginRepository>()) }
    var offer by remember { mutableStateOf<PluginOffer?>(null) }
    var removing by remember { mutableStateOf<RepositoryPlugin?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    val list = rememberLazyListState()
    val scope = rememberCoroutineScope()
    suspend fun reload() {
        offMain { core.pluginRepositories() }.onSuccess { repositories = it }.onFailure { error = it.message }
    }
    LaunchedEffect(Unit) { reload() }
    DisposableEffect(offer) {
        val token = offer?.token
        onDispose { if (token != null) core.forgetPluginOffer(token) }
    }
    fun runAction(action: suspend () -> Unit) {
        if (busy) return
        busy = true
        error = null
        scope.launch {
            try {
                action()
                if (error != null) list.scrollToItem(0)
            } finally { busy = false }
        }
    }
    fun inspect(url: String, expected: String? = null, refresh: Boolean = false) = runAction {
        offMain { core.openPluginSource(url, expected, refresh) }
            .onSuccess { result ->
                offer = result
                if (result == null) {
                    if (!refresh) link = ""
                    reload()
                }
            }.onFailure { error = it.message ?: "Could not read this link." }
    }
    fun back() {
        if (!busy) {
            error = null
            if (offer != null) offer = null else close()
        }
    }
    Dialog(onDismissRequest = ::back, properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        val focus = LocalFocusManager.current
        fun submit() {
            if (link.isNotBlank() && !busy) {
                focus.clearFocus()
                inspect(link.trim())
            }
        }
        Surface(
            modifier = Modifier.safeDrawingPadding().imePadding().padding(12.dp).widthIn(max = 540.dp).fillMaxWidth(),
            shape = MaterialTheme.shapes.extraLarge,
            color = MaterialTheme.colorScheme.surfaceContainer,
        ) {
            val current = offer
            LazyColumn(
                state = if (current == null) list else rememberLazyListState(),
                contentPadding = PaddingValues(vertical = 12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (busy) item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
                if (current != null) {
                    item {
                        error?.let { Text(it, Modifier.padding(horizontal = 20.dp), color = MaterialTheme.colorScheme.error) }
                        review(current, busy, {
                            runAction {
                                offMain { core.installPluginOffer(current.token) }
                                    .onSuccess { id ->
                                        changed(id)
                                        showMessage(if (current.installedVersion != null) "Updated " + current.name else "Added " + current.name + ". Turn it on in Plugins.")
                                        offer = null
                                        link = ""
                                        reload()
                                        list.scrollToItem(0)
                                    }.onFailure { error = it.message ?: "Install failed." }
                            }
                        }, ::back)
                    }
                } else {
                    item {
                        Column(Modifier.padding(horizontal = 20.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            Text("Plugins and repositories", style = MaterialTheme.typography.titleLarge)
                            OutlinedTextField(
                                value = link, onValueChange = { link = it }, enabled = !busy,
                                label = { Text("Plugin or repository URL") }, placeholder = { Text("https://…") },
                                singleLine = true, modifier = Modifier.remoteEscape().fillMaxWidth(),
                                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go),
                                keyboardActions = KeyboardActions(onGo = { submit() }),
                            )
                            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                                TextButton(onClick = ::back, enabled = !busy) { Text("Done") }
                                Button(onClick = ::submit, enabled = !busy && link.isNotBlank()) { Text("Open link") }
                            }
                            error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
                            Text("Repositories are saved here. Review each plugin before installing it.", style = MaterialTheme.typography.bodySmall)
                        }
                    }
                    repositories.forEach { repo ->
                        item {
                            Column(Modifier.padding(horizontal = 20.dp)) {
                                HorizontalDivider(Modifier.padding(vertical = 8.dp))
                                Text(repo.name, style = MaterialTheme.typography.titleMedium)
                                if (repo.link.isNotEmpty()) {
                                    Text(repo.link, style = MaterialTheme.typography.bodySmall)
                                    Row {
                                        TextButton(enabled = !busy, onClick = { inspect(repo.link, refresh = true) }) { Text("Refresh") }
                                        TextButton(enabled = !busy, onClick = {
                                            runAction {
                                                offMain { core.removePluginRepository(repo.link) }
                                                    .onSuccess { reload() }.onFailure { error = it.message }
                                            }
                                        }) { Text("Remove repository") }
                                    }
                                    if (repo.plugins.isEmpty()) Text("No plugins listed.")
                                }
                            }
                        }
                        items(repo.plugins) { item ->
                            Row(Modifier.padding(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                                SourceMark(SongSource(item.id, item.name, item.mark, "catalogue"), 24.dp, tint = MaterialTheme.colorScheme.primary)
                                Column(Modifier.weight(1f)) {
                                    Text(item.name + "  " + item.version, style = MaterialTheme.typography.titleSmall)
                                    if (item.author.isNotBlank()) Text(item.author, style = MaterialTheme.typography.labelMedium)
                                    if (item.description.isNotBlank()) Text(item.description, style = MaterialTheme.typography.bodyMedium)
                                    if (repo.link.isNotEmpty() && item.installed != null) Text("Installed " + item.installed, style = MaterialTheme.typography.labelMedium)
                                    Row(verticalAlignment = Alignment.CenterVertically) {
                                        FilledTonalButton(enabled = !busy, onClick = { inspect(item.url, item.id) }) {
                                            Text(if (item.installed == null) "Review" else "Check version")
                                        }
                                        if (repo.link.isEmpty()) TextButton(enabled = !busy, onClick = { removing = item }) { Text("Uninstall") }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    removing?.let { item ->
        AlertDialog(
            onDismissRequest = { removing = null },
            title = { Text("Uninstall " + item.name + "?") },
            text = { Text("This removes the plugin and its local files.") },
            dismissButton = { TextButton(onClick = { removing = null }) { Text("Cancel") } },
            confirmButton = {
                TextButton(onClick = {
                    removing = null
                    runAction {
                        offMain { core.uninstallLinkedPlugin(item.id, item.url) }
                            .onSuccess { changed(item.id); reload() }.onFailure { error = it.message }
                    }
                }) { Text("Uninstall") }
            },
        )
    }
}
