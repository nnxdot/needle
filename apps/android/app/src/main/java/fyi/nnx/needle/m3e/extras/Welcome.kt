package fyi.nnx.needle.m3e.extras

import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.Dns
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material3.Button
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.R
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.LocalReduceMotion
import fyi.nnx.needle.m3e.M3Corners
import fyi.nnx.needle.m3e.kit.ConnectedGroup
import fyi.nnx.needle.m3e.kit.SettingsGroup
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.SettingsSection
import fyi.nnx.needle.ui.Ui
import fyi.nnx.needle.ui.UiStyle
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.downloadsPath
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.treePath
import fyi.nnx.needle.ui.tryOpen
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import java.io.File

/**
 * The welcome guide: on the first start with no music, or asked for again from Settings › About
 * (the root decides when, `rememberWelcoming` in Plumbing.kt). Three steps: what Needle is,
 * where your music is, and a look to start with. Finishing or skipping it sets `welcomed`.
 */
@Composable
fun WelcomeHost(showing: Boolean, onClose: () -> Unit) {
    if (!showing) return
    val nav = LocalNav.current
    val app by NeedleApp.instance.app.collectAsState()
    var step by rememberSaveable { mutableIntStateOf(0) }
    // Apply the choice on completion so changing styles cannot restart the guide.
    var style by rememberSaveable { mutableIntStateOf(UiStyle.of(app.uiStyle).ordinal) }
    fun finish() {
        Ui.welcome.value = false
        NeedleApp.instance.updateApp { it.copy(welcomed = true, uiStyle = UiStyle.entries[style].id) }
        step = 0
        onClose()
    }
    fun finishAt(route: Route) {
        val switching = UiStyle.entries[style] != UiStyle.Material
        if (switching) Ui.welcomeDestination = route
        finish()
        if (!switching) nav.open(route)
    }
    fun addFolder(path: String) {
        NeedleApp.instance.scope.launch(Dispatchers.IO) {
            runCatching { core.addFolder(path) }
                .onSuccess { NeedleApp.instance.libraryChanged() }
                .onFailure { showMessage(it.message ?: "Could not add that folder") }
        }
        step = 2
    }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        uri?.let(::treePath)?.let(::addFolder)
    }
    BackHandler { if (step > 0) step-- else finish() }
    val reduce = LocalReduceMotion.current
    CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onBackground) {
        Box(
            Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).clickable(enabled = false) {}
                .statusBarsPadding().navigationBarsPadding()
                .windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))
                .padding(vertical = 24.dp),
        ) {
            AnimatedContent(step, transitionSpec = {
                if (reduce) fadeIn(tween(150)) togetherWith fadeOut(tween(150))
                else (slideInHorizontally { it / 4 } + fadeIn()) togetherWith (slideOutHorizontally { -it / 4 } + fadeOut())
            }, label = "welcome") { page ->
                // Centred where there is room; scrolled where there is not. A phone's width at most.
                BoxWithConstraints(Modifier.fillMaxSize().padding(bottom = 28.dp), contentAlignment = Alignment.TopCenter) {
                    Column(
                        Modifier.widthIn(max = 560.dp).fillMaxWidth().heightIn(min = maxHeight).verticalScroll(rememberScrollState()),
                        verticalArrangement = Arrangement.Center,
                    ) {
                        when (page) {
                            0 -> {
                                Image(painterResource(R.drawable.needle_logo), null, Modifier.padding(horizontal = 24.dp).size(96.dp).clip(M3Corners.Card))
                                Spacer(Modifier.height(28.dp))
                                Text("Welcome to Needle", style = MaterialTheme.typography.displaySmall, modifier = Modifier.padding(horizontal = 24.dp))
                                Text(
                                    "Your music, on your phone: lyrics that follow the song, radio from your own library, and your year told back. No account, no ads, no tracking.",
                                    style = MaterialTheme.typography.bodyLarge,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    modifier = Modifier.padding(start = 24.dp, end = 24.dp, top = 12.dp),
                                )
                                Spacer(Modifier.height(32.dp))
                                Button(onClick = { step = 1 }, modifier = Modifier.padding(horizontal = 16.dp).fillMaxWidth().height(56.dp)) { Text("Start") }
                                TextButton(onClick = ::finish, modifier = Modifier.fillMaxWidth()) { Text("Skip the guide") }
                            }
                            1 -> {
                                Text("Where is your music?", style = MaterialTheme.typography.headlineMedium, modifier = Modifier.padding(horizontal = 24.dp))
                                Text("You can add more places later, in Settings.", style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(start = 24.dp, end = 24.dp, top = 8.dp, bottom = 8.dp))
                                val music = File(android.os.Environment.getExternalStorageDirectory(), android.os.Environment.DIRECTORY_MUSIC).path
                                SettingsGroup("On this phone") {
                                    linkRow(Icons.Rounded.LibraryMusic, "In the Music folder", "The usual place for music files") { addFolder(music) }
                                    // The picker cannot choose the Downloads folder itself (Android 11 and newer).
                                    linkRow(Icons.Rounded.Download, "In the Downloads folder", "Music you downloaded") { addFolder(downloadsPath) }
                                    linkRow(Icons.Rounded.Folder, "In another folder", "On the phone or an SD card") { tryOpen("file picker") { pick.launch(null) } }
                                }
                                SettingsGroup("Somewhere else") {
                                    linkRow(Icons.Rounded.Dns, "On my Navidrome or Subsonic server", "Streamed, with your plays and stars") {
                                        finishAt(Route.SettingsPage(SettingsSection.Servers))
                                    }
                                    linkRow(Icons.Rounded.Computer, "On my computer, in Needle", "Control it from here, or play its music here") {
                                        finishAt(Route.Connect)
                                    }
                                }
                                TextButton(onClick = { step = 2 }, modifier = Modifier.fillMaxWidth().padding(top = 12.dp)) { Text("Skip for now") }
                            }
                            else -> {
                                Text("Make it yours", style = MaterialTheme.typography.headlineMedium, modifier = Modifier.padding(horizontal = 24.dp))
                                Text("All of this, and more, is in Settings › Appearance.", style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(start = 24.dp, end = 24.dp, top = 8.dp, bottom = 8.dp))
                                SettingsGroup("Style") {
                                    row {
                                        ConnectedGroup(UiStyle.entries.map { it.name }, style, { style = it })
                                    }
                                }
                                val looks = listOf("day" to "Day", "night" to "Night", "midnight" to "Midnight")
                                val current = looks.indexOfFirst { it.first == app.theme || (app.theme == "light" && it.first == "day") }
                                SettingsGroup("Theme") {
                                    row { shapes ->
                                        Box(Modifier.fillMaxWidth().clip(shapes.shape).background(MaterialTheme.colorScheme.surfaceContainer).padding(12.dp)) {
                                            ConnectedGroup(looks.map { it.second }, current, { i -> NeedleApp.instance.updateApp { it.copy(theme = looks[i].first) } })
                                        }
                                    }
                                    switchRow(Icons.Rounded.AutoAwesome, "Colours from the music", "The whole app takes the song's colours", app.ambientColors) { on ->
                                        NeedleApp.instance.updateApp { it.copy(ambientColors = on) }
                                    }
                                }
                                Spacer(Modifier.height(24.dp))
                                Button(onClick = ::finish, modifier = Modifier.padding(horizontal = 16.dp).fillMaxWidth().height(56.dp)) { Text("Start listening") }
                            }
                        }
                    }
                }
            }
            // Where you are in the guide: the step's dot grows into a pill.
            Row(Modifier.align(Alignment.BottomCenter), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                repeat(3) { i ->
                    val width by animateDpAsState(if (i == step) 24.dp else 8.dp, label = "dot")
                    Box(Modifier.size(width, 8.dp).clip(CircleShape).background(if (i == step) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant))
                }
            }
        }
    }
}
