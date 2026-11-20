package fyi.nnx.needle.amtest

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import fyi.nnx.needle.applemusic.AppleMusicPlayState
import kotlinx.coroutines.delay
import java.util.Locale
import kotlin.math.roundToInt

/**
 * Debug builds only: "Needle AM test", a tool for the owner to try Apple Music's web player on
 * a phone. Sign in, play one song, pause, seek, volume, sign out; and what the player knows.
 */
class AmTestActivity : ComponentActivity() {
    private val askNotifications = registerForActivityResult(ActivityResultContracts.RequestPermission()) {}

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // The foreground service's notification (Android 13 and newer ask).
        if (Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            askNotifications.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
        if (AmTest.token.isNotEmpty()) AmTest.ensure(this)
        setContent {
            val dark = isSystemInDarkTheme()
            MaterialTheme(colorScheme = if (dark) darkColorScheme() else lightColorScheme()) {
                Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
                    Screen()
                }
            }
        }
    }

    @Composable
    private fun Screen() {
        val context = this
        val pair by AmTest.player.collectAsState()
        val player = pair?.first
        val focus = pair?.second
        val idle = remember { kotlinx.coroutines.flow.MutableStateFlow(fyi.nnx.needle.applemusic.AppleMusicStatus()) }
        val status by (player?.status ?: idle).collectAsState()
        val noOwner = remember { kotlinx.coroutines.flow.MutableStateFlow(fyi.nnx.needle.applemusic.AppleMusicFocus.Owner.NONE) }
        val owner by (focus?.owner ?: noOwner).collectAsState()
        val problem by AmTest.problem.collectAsState()
        var songId by rememberSaveable { mutableStateOf("6781024437") }
        var removeMark by rememberSaveable { mutableStateOf(AmTest.removeWebViewMark) }
        var now by remember { mutableLongStateOf(android.os.SystemClock.elapsedRealtime()) }
        LaunchedEffect(Unit) {
            while (true) {
                now = android.os.SystemClock.elapsedRealtime()
                delay(250)
            }
        }
        val hasToken = AmTest.token.isNotEmpty()
        val webViewVersion = remember(player) { player?.webViewVersion() ?: "" }

        Column(
            Modifier
                .fillMaxSize()
                .safeDrawingPadding()
                .verticalScroll(rememberScrollState())
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text("Needle AM test", style = MaterialTheme.typography.headlineSmall)
            Text("Debug builds only. Apple Music's web player in a hidden web view.", style = MaterialTheme.typography.bodySmall)
            if (!hasToken) {
                Text("No test token.", color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.titleMedium)
                Text("This build has no developer token. Nothing can play.", style = MaterialTheme.typography.bodyMedium)
            }

            Button(onClick = { player?.authorize() }, enabled = player != null && status.ready && !status.authorized, modifier = Modifier.fillMaxWidth()) {
                Text("Sign in")
            }
            OutlinedTextField(
                value = songId,
                onValueChange = { v -> songId = v.filter { it.isLetterOrDigit() || it == '.' } },
                label = { Text("Catalogue song id") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            Button(
                onClick = {
                    val p = player ?: return@Button
                    AmTest.startService(context)
                    p.load(songId.trim())
                    focus?.play()
                },
                enabled = player != null && status.ready && songId.isNotBlank(),
                modifier = Modifier.fillMaxWidth(),
            ) { Text("Play one song") }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                Button(onClick = { focus?.pause() }, enabled = player != null, modifier = Modifier.weight(1f)) { Text("Pause") }
                Button(onClick = { focus?.play() }, enabled = player != null && status.songId != null, modifier = Modifier.weight(1f)) { Text("Resume") }
            }
            Button(onClick = { player?.seek(60.0) }, enabled = player != null, modifier = Modifier.fillMaxWidth()) { Text("Seek to 1:00") }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                Button(onClick = { player?.setVolume(1.0) }, enabled = player != null, modifier = Modifier.weight(1f)) { Text("Volume 100%") }
                Button(onClick = { player?.setVolume(0.5) }, enabled = player != null, modifier = Modifier.weight(1f)) { Text("50%") }
                Button(onClick = { player?.setVolume(0.1) }, enabled = player != null, modifier = Modifier.weight(1f)) { Text("10%") }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                Button(
                    onClick = {
                        focus?.stop()
                        AmTest.stopService(context)
                    },
                    enabled = player != null,
                    modifier = Modifier.weight(1f),
                ) { Text("Stop") }
                Button(
                    onClick = {
                        focus?.stop()
                        player?.unauthorize()
                        AmTest.stopService(context)
                    },
                    enabled = player != null && status.authorized,
                    modifier = Modifier.weight(1f),
                ) { Text("Sign out") }
            }

            HorizontalDivider(Modifier.padding(vertical = 8.dp))
            Line("Signed in", if (status.authorized) "yes" else "no")
            Line(
                "State",
                buildString {
                    append(status.state?.wire ?: "nothing loaded")
                    if (status.state == AppleMusicPlayState.PLAYING && status.preview) append(" (30-second preview)")
                    status.songId?.let { append(", song $it") }
                },
            )
            Line("Time", "${clock(status.positionNow(now))} / ${if (status.duration > 0) clock(status.duration) else "?"}")
            Line("Key system", status.keySystem.ifEmpty { if (status.ready) "none" else "?" })
            Line("Volume asked", percent(status.volumeAsked))
            Line(
                "Volume in force",
                status.volume?.let { v -> "${percent(v.inForce)} (volumeApplied ${v.applied})" } ?: "not told yet (no song)",
            )
            Line("WebView", webViewVersion.ifEmpty { "?" })
            Line("MusicKit", status.musicKitVersion.ifEmpty { "?" })
            Line("Storefront", status.storefront.ifEmpty { "?" })
            Line("Page", if (status.ready) "ready" else if (status.pageLoaded) "loaded, configuring" else "loading")
            Line(
                "Audio focus",
                when (owner) {
                    fyi.nnx.needle.applemusic.AppleMusicFocus.Owner.NEEDLE -> "Needle holds it"
                    fyi.nnx.needle.applemusic.AppleMusicFocus.Owner.WEB_VIEW -> "the web view took it itself"
                    fyi.nnx.needle.applemusic.AppleMusicFocus.Owner.NONE -> "not held"
                },
            )
            Line("Sign-in window", if (status.signInOpen) "open" else "closed")
            Line(
                "Last error",
                status.lastError?.let { e -> "${e.code.wire}: ${e.plain}" + (e.detail?.let { " ($it)" } ?: "") } ?: "none",
            )
            if (problem.isNotEmpty()) Line("Host", problem)

            HorizontalDivider(Modifier.padding(vertical = 8.dp))
            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                Text("Take \"wv\" out of the user agent", modifier = Modifier.weight(1f))
                Switch(checked = removeMark, onCheckedChange = { removeMark = it })
            }
            Button(
                onClick = {
                    AmTest.stopService(context)
                    AmTest.restart(context, removeMark)
                },
                enabled = hasToken,
                modifier = Modifier.fillMaxWidth(),
            ) { Text("Restart the test player") }
            Text(
                "For the screen-off test: play, then turn the screen off. The notification \"Needle AM test\" stays while the test service runs.",
                style = MaterialTheme.typography.bodySmall,
            )
        }
    }

    @Composable
    private fun Line(label: String, value: String) {
        Row(Modifier.fillMaxWidth()) {
            Text(label, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(0.38f))
            Text(value, style = MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace), modifier = Modifier.weight(0.62f))
        }
    }

    private fun percent(v: Double) = "${(v * 100).roundToInt()}%"

    private fun clock(seconds: Double): String {
        val s = seconds.coerceAtLeast(0.0).toLong()
        return String.format(Locale.ROOT, "%d:%02d", s / 60, s % 60)
    }
}
