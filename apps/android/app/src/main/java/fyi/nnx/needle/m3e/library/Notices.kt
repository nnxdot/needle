package fyi.nnx.needle.m3e.library

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.lifecycle.repeatOnLifecycle
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.hasCoverAccess
import fyi.nnx.needle.ui.hasMusicAccess
import fyi.nnx.needle.ui.tryOpen

/*
 * The two questions Android asks for Needle, said where they matter (today's ui/Common.kt
 * MusicAccessNotice and FolderCoversAccess, in M3E's card): may Needle read music, and may it see
 * the covers kept beside the songs. Checked again each time Needle comes back to the screen.
 */

private val coverPermissions = arrayOf(android.Manifest.permission.READ_MEDIA_IMAGES, android.Manifest.permission.READ_MEDIA_VIDEO)

/** "Needle may not read your music" with Allow, where the library is empty because of it. */
@Composable
fun MusicAccessCard(modifier: Modifier = Modifier) {
    val context = androidx.compose.ui.platform.LocalContext.current
    var allowed by remember { mutableStateOf(hasMusicAccess(context)) }
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle) {
        lifecycle.repeatOnLifecycle(androidx.lifecycle.Lifecycle.State.RESUMED) {
            val now = hasMusicAccess(context)
            if (now && !allowed) runCatching { core.rescan() }
            allowed = now
        }
    }
    var askedAt by remember { mutableLongStateOf(0L) }
    val ask = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.RequestPermission()) { granted ->
        allowed = granted
        if (granted) runCatching { core.rescan() }
        else if (android.os.SystemClock.uptimeMillis() - askedAt < 500) openAppSettings(context)
    }
    if (allowed) return
    Card(
        "Needle may not read your music",
        "Android asks first. Without it, the music folders look empty.",
        MaterialTheme.colorScheme.errorContainer, MaterialTheme.colorScheme.onErrorContainer, modifier,
    ) {
        askedAt = android.os.SystemClock.uptimeMillis()
        ask.launch(if (android.os.Build.VERSION.SDK_INT >= 33) android.Manifest.permission.READ_MEDIA_AUDIO else android.Manifest.permission.READ_EXTERNAL_STORAGE)
    }
}

/** "Covers beside your songs" with Allow (Android 13 and newer, not the Play build). */
@Composable
fun CoverAccessCard(modifier: Modifier = Modifier) {
    if (android.os.Build.VERSION.SDK_INT < 33 || fyi.nnx.needle.BuildConfig.PLAY) return
    val context = androidx.compose.ui.platform.LocalContext.current
    var allowed by remember { mutableStateOf(hasCoverAccess(context)) }
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle) {
        lifecycle.repeatOnLifecycle(androidx.lifecycle.Lifecycle.State.RESUMED) {
            val now = hasCoverAccess(context)
            if (now && !allowed) runCatching { core.rescan() }
            allowed = now
        }
    }
    var askedAt by remember { mutableLongStateOf(0L) }
    val ask = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.RequestMultiplePermissions()) { _ ->
        allowed = hasCoverAccess(context)
        if (allowed) runCatching { core.rescan() }
        else if (android.os.SystemClock.uptimeMillis() - askedAt < 500) openAppSettings(context)
    }
    if (allowed) return
    Card(
        "Covers beside your songs",
        "Some albums keep their cover in their folder: a picture (cover.jpg) or a short video (cover.mp4). Android asks about pictures and videos apart from music, so Needle needs your yes to show them.",
        MaterialTheme.colorScheme.secondaryContainer, MaterialTheme.colorScheme.onSecondaryContainer, modifier,
    ) {
        askedAt = android.os.SystemClock.uptimeMillis()
        ask.launch(coverPermissions)
    }
}

private fun openAppSettings(context: android.content.Context) = tryOpen("page in Settings for Needle") {
    context.startActivity(
        android.content.Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, android.net.Uri.parse("package:${context.packageName}"))
            .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK),
    )
}

@Composable
private fun Card(title: String, text: String, container: Color, ink: Color, modifier: Modifier, onAllow: () -> Unit) {
    Column(modifier.fillMaxWidth().clip(M3Corners.Card).background(container).padding(20.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(title, style = MaterialTheme.typography.titleMedium, color = ink)
        Text(text, style = MaterialTheme.typography.bodyMedium, color = ink)
        Button(onClick = onAllow, colors = ButtonDefaults.buttonColors(containerColor = ink, contentColor = container)) { Text("Allow") }
    }
}
