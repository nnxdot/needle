package fyi.nnx.needle.m3e

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Notice
import fyi.nnx.needle.performOperation
import fyi.nnx.needle.ui.LoadErrors
import fyi.nnx.needle.ui.Ui
import fyi.nnx.needle.ui.copyToCache
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.tryOpen
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/*
 * What today's root (ui/Root.kt, ui/Overlays.kt) does for the whole app besides drawing pages,
 * taken over by the M3E root (M3E.md "Decisions"): messages, plugins' notices and questions,
 * the load-error bar, and the welcome guide's first start.
 */

/**
 * Messages from anywhere in Needle (`showMessage`), as today: taken only while the app is on
 * screen, the newest at once in place of one still showing, about 2.5 s each; one held from
 * more than 30 s ago is no longer news.
 */
@Composable
fun MessagesEffect(snackbar: SnackbarHostState) {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            Ui.messages.receiveAsFlow().collectLatest { (at, text) ->
                if (android.os.SystemClock.uptimeMillis() - at < 30_000) {
                    withTimeoutOrNull((text.length * 55L).coerceIn(3000L, 12000L)) { snackbar.showSnackbar(text, duration = SnackbarDuration.Indefinite) }
                }
            }
        }
    }
}

/**
 * What plugins tell and ask the app (the core's notices), read a few times a second while the
 * app is on screen: messages show, a library change reloads the pages, questions wait in line
 * in [questions] and are asked one at a time ([PluginQuestion]).
 */
@Composable
fun PluginNoticesEffect(questions: SnapshotStateList<Notice.Question>) {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                val notices = withContext(Dispatchers.IO) { runCatching { NeedleApp.instance.core.takeNotices() }.getOrDefault(emptyList()) }
                for (notice in notices) {
                    when (notice) {
                        is Notice.Message -> showMessage(notice.text)
                        is Notice.LibraryChanged -> NeedleApp.instance.libraryChanged()
                        is Notice.Question -> questions += notice
                    }
                }
                delay(700)
            }
        }
    }
}

/**
 * A plugin's question: a line of text in a dialog, or a file from Android's picker (copied
 * where the plugin can read it). Every way out answers, so a plugin never waits for ever.
 */
@Composable
fun PluginQuestion(q: Notice.Question, done: () -> Unit) {
    val context = LocalContext.current
    val core = NeedleApp.instance.core
    var text by remember(q.id) { mutableStateOf(q.default) }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri == null) { core.answer(q.id, null, null); done() }
        else NeedleApp.instance.scope.launch(Dispatchers.Main) {
            performOperation({ copyToCache(context, uri) }, { path ->
                core.answer(q.id, null, path)
                done()
            }, { error ->
                showMessage(error.message ?: "Could not read that file")
                core.answer(q.id, null, null)
                done()
            }, {})
        }
    }
    if (q.file) {
        LaunchedEffect(q.id) {
            if (!tryOpen("file picker") { pick.launch(arrayOf("*/*")) }) {
                core.answer(q.id, null, null)
                done()
            }
        }
        return
    }
    AlertDialog(
        onDismissRequest = { core.answer(q.id, null, null); done() },
        title = { Text(q.title.ifBlank { q.plugin }) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("${q.plugin} asks", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                if (q.prompt.isNotBlank()) Text(q.prompt)
                OutlinedTextField(text, { text = it }, singleLine = true, modifier = Modifier.fillMaxWidth())
            }
        },
        confirmButton = { TextButton(onClick = { core.answer(q.id, text, null); done() }) { Text("OK") } },
        dismissButton = { TextButton(onClick = { core.answer(q.id, null, null); done() }) { Text("Cancel") } },
    )
}

/**
 * The loads on the page that failed (`LoadErrors`, filled by `rememberLoaded`), told once above
 * the bar: the first one's words and Retry, which tries them all again.
 */
@Composable
fun LoadErrorBar(modifier: Modifier = Modifier) {
    val failure = LoadErrors.list.firstOrNull()
    var last by remember { mutableStateOf("") }
    if (failure != null) last = failure.message
    AnimatedVisibility(failure != null, modifier, enter = fadeIn(tween(150)), exit = fadeOut(tween(150))) {
        Row(
            Modifier
                .padding(horizontal = 16.dp, vertical = 4.dp)
                .widthIn(max = 640.dp)
                .fillMaxWidth()
                .heightIn(min = 52.dp)
                .background(MaterialTheme.colorScheme.errorContainer, RoundedCornerShape(26.dp))
                .padding(start = 20.dp, end = 8.dp)
                .semantics { liveRegion = LiveRegionMode.Polite },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(last, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onErrorContainer, modifier = Modifier.weight(1f).padding(vertical = 8.dp))
            TextButton(onClick = { LoadErrors.retry() }) { Text("Retry") }
        }
    }
}

/**
 * The welcome guide shows: asked for again (Settings › About), or the first time Needle opens
 * with no music, as today (once begun it stays until it is finished, which sets `welcomed`).
 * Dismissing the guide for this session leaves the saved welcome choice untouched.
 */
@Composable
fun rememberWelcoming(): Pair<Boolean, () -> Unit> {
    val app by NeedleApp.instance.app.collectAsState()
    val version by NeedleApp.instance.libraryVersion.collectAsState()
    val songs by produceState<UInt?>(null, version) {
        value = withContext(Dispatchers.IO) { runCatching { NeedleApp.instance.core.songCount() }.getOrNull() }
    }
    val again by Ui.welcome.collectAsState()
    var guiding by rememberSaveable { mutableStateOf(false) }
    var closed by rememberSaveable { mutableStateOf(false) }
    if (!app.welcomed && songs == 0u) guiding = true
    val showing = again || (guiding && !app.welcomed && !closed)
    return showing to { Ui.welcome.value = false; closed = true }
}
