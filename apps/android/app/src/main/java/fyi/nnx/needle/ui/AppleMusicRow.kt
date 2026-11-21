package fyi.nnx.needle.ui

import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.repeatOnLifecycle
import fyi.nnx.needle.applemusic.AppleMusicHost
import fyi.nnx.needle.applemusic.AppleMusicToken
import fyi.nnx.needle.applemusic.TokenState
import fyi.nnx.needle.core.AppleMusicStatus
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/*
 * Apple Music in Settings › Music servers: one row beside the servers', in the same shape
 * (DESIGN part 9, SETTINGS-STYLE.md): the sign-in, the account's state, Update now, Sign out,
 * and the one note about quality. Apple Music has no place of its own: its music is in the
 * library, with its mark.
 */

/** "just now", "5 min ago", "3 h ago", "2 days ago". */
fun ago(seconds: Long): String = when (val s = seconds.coerceAtLeast(0)) {
    in 0 until 60 -> "just now"
    in 60 until 3600 -> "${s / 60} min ago"
    in 3600 until 86_400 -> "${s / 3600} h ago"
    else -> "${s / 86_400} days ago"
}

/** The sync's problem in the listener's words (as on the computer). */
fun appleSyncProblem(error: String?): String? {
    error ?: return null
    val lower = error.lowercase()
    return when {
        "plan" in lower -> "This Apple Music account has no plan that plays full songs."
        "could not reach" in lower || "cannot be reached" in lower -> "Apple Music cannot be reached. Check the network."
        "not set up" in lower -> "Apple Music is not set up in this build."
        "sign in" in lower -> "Sign in to Apple Music again."
        else -> error
    }
}

@Composable
fun AppleMusicRow() {
    // Read again each second while it shows: a sync's count and its time move.
    var status by remember { mutableStateOf<AppleMusicStatus?>(null) }
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle) {
        lifecycle.repeatOnLifecycle(androidx.lifecycle.Lifecycle.State.STARTED) {
            while (true) {
                status = offMain { Sources.api.appleStatus() }.getOrNull()
                status?.let { if (Sources.appleSignedIn.value != it.signedIn) Sources.refresh() }
                delay(1000)
            }
        }
    }
    val view by AppleMusicHost.view.collectAsState()
    val s = status ?: return
    var askSignOut by remember { mutableStateOf(false) }
    Group {
        Column(Modifier.animateContentSize()) {
            // The pass could not be had: one line, and only what can work.
            val blocked = when (AppleMusicToken.state) {
                TokenState.NotSetUp -> "Apple Music is not set up in this build."
                TokenState.NoNetwork -> if (!s.signedIn) "Apple Music cannot be reached. Check the network." else null
                else -> null
            }
            when {
                blocked != null && !view.signingIn -> SettingRow(AppleMusicMark, "Apple Music", blocked) {
                    if (AppleMusicToken.state == TokenState.NoNetwork) TextButton(onClick = { AppleMusicToken.again() }) { Text("Try again") }
                }
                !s.signedIn -> {
                    SettingRow(
                        AppleMusicMark,
                        "Apple Music",
                        // One short line, as the servers' row (SETTINGS-STYLE.md).
                        if (view.signingIn) "Finish in Apple's window" else "Not signed in",
                    ) {
                        // The same button as the servers' Sign in….
                        FilledTonalButton(enabled = !view.signingIn, onClick = { AppleMusicToken.again(); AppleMusicHost.signIn() }) {
                            Text(if (view.signingIn) "Signing in…" else "Sign in…")
                        }
                    }
                    view.problem?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(start = 68.dp, end = 16.dp, bottom = 12.dp)) }
                }
                else -> {
                    val line = if (s.syncing) "Getting your Apple Music library…" else {
                        val now = System.currentTimeMillis() / 1000
                        val updated = s.lastSync?.let { " · updated ${ago(now - it)}" }.orEmpty()
                        "Signed in. ${count(s.songs.toInt(), "song")}$updated."
                    }
                    SettingRow(AppleMusicMark, "Apple Music", line)
                    Row(Modifier.fillMaxWidth().padding(start = 60.dp, end = 16.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        TextButton(enabled = !s.syncing, onClick = { NeedleAppCore.appleUpdateNow() }) { Text("Update now") }
                        TextButton(onClick = { askSignOut = true }) { Text("Sign out") }
                    }
                    appleSyncProblem(s.error)?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(start = 68.dp, end = 16.dp, bottom = 6.dp)) }
                    Text(
                        "Songs play from Apple Music, up to 256 kbps AAC. They cannot be kept on this phone or saved as files.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(start = 68.dp, end = 16.dp, bottom = 12.dp),
                    )
                }
            }
        }
    }
    if (askSignOut) {
        GlassAlertDialog(
            onDismissRequest = { askSignOut = false },
            title = { Text("Sign out of Apple Music?") },
            text = { Text("Its songs stay, marked missing, until you sign in again.") },
            confirmButton = {
                TextButton(onClick = {
                    askSignOut = false
                    AppleMusicHost.signOut { error ->
                        Sources.refresh()
                        if (error != null) showMessage(error.message ?: "Could not sign out")
                    }
                }) { Text("Sign out", color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton(onClick = { askSignOut = false }) { Text("Cancel") } },
        )
    }
}

/** "Update now": the Apple Music library again (in the background). */
private object NeedleAppCore {
    fun appleUpdateNow() {
        fyi.nnx.needle.NeedleApp.instance.scope.launch(kotlinx.coroutines.Dispatchers.IO) {
            runCatching { fyi.nnx.needle.NeedleApp.instance.core.appleMusicUpdateNow() }
        }
    }
}
