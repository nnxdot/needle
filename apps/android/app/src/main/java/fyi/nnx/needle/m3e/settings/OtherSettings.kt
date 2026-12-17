package fyi.nnx.needle.m3e.settings

import fyi.nnx.needle.BuildConfig
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.HelpOutline
import androidx.compose.material.icons.automirrored.rounded.Logout
import androidx.compose.material.icons.rounded.BugReport
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.Description
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Forum
import androidx.compose.material.icons.rounded.Headphones
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.Language
import androidx.compose.material.icons.rounded.Looks3
import androidx.compose.material.icons.rounded.LooksOne
import androidx.compose.material.icons.rounded.LooksTwo
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.Schedule
import androidx.compose.material.icons.rounded.Shield
import androidx.compose.material.icons.rounded.Timer
import androidx.compose.material.icons.rounded.Title
import androidx.compose.material.icons.rounded.Verified
import androidx.compose.material.icons.rounded.WarningAmber
import androidx.compose.material.icons.rounded.WavingHand
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.Discord
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Accounts
import fyi.nnx.needle.core.DiscordSettings
import fyi.nnx.needle.core.PlaybackSettings
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.kit.SettingsGroup
import fyi.nnx.needle.m3e.kit.SettingsGroupScope
import fyi.nnx.needle.ui.Doc
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.Ui
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.count
import fyi.nnx.needle.ui.rememberLoaded
import fyi.nnx.needle.ui.showMessage
import fyi.nnx.needle.ui.tryOpen
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

// ---------- Online services

/**
 * Settings › Online services: Last.fm (Connect opens Last.fm's page at once with Needle's own
 * key; a build without one asks for an API account first) and ListenBrainz (a user token); each
 * signed in has its switch, Sign out, and why some listens were not sent.
 */
@Composable
internal fun OnlineServicesPage(padding: PaddingValues) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var accounts by remember { mutableStateOf<Accounts?>(null) }
    var message by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    var waitingForBrowser by remember { mutableStateOf(false) }
    var connectingLastfm by remember { mutableStateOf(false) }
    var connectingLb by remember { mutableStateOf(false) }
    var refresh by remember { mutableIntStateOf(0) }
    var playback by remember { mutableStateOf<PlaybackSettings?>(null) }
    var qrPage by remember { mutableStateOf<String?>(null) }
    var key by remember { mutableStateOf("") }
    var secret by remember { mutableStateOf("") }
    var token by remember { mutableStateOf("") }
    LaunchedEffect(refresh) { accounts = withContext(Dispatchers.IO) { runCatching { core.accounts() }.getOrNull() } }
    LaunchedEffect(Unit) { playback = withContext(Dispatchers.IO) { runCatching { core.playbackSettings() }.getOrNull() } }
    fun run(work: () -> String?) {
        busy = true
        scope.launch {
            message = withContext(Dispatchers.IO) { runCatching { work() }.fold({ it }, { it.message }) }
            busy = false
            refresh++
        }
    }
    // Last.fm's page, where Needle is allowed; with no browser, a QR code to open on a phone.
    fun openLastfm() = run {
        val url = core.lastfmBegin(key, secret)
        val opened = runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }.isSuccess
        qrPage = if (opened) null else url
        waitingForBrowser = true
        null
    }
    // With the QR code up, Needle asks Last.fm every few seconds whether it was allowed.
    LaunchedEffect(qrPage) {
        val page = qrPage ?: return@LaunchedEffect
        repeat(200) {
            delay(3000)
            if (qrPage != page) return@LaunchedEffect
            val user = withContext(Dispatchers.IO) { runCatching { core.lastfmComplete() }.getOrNull() } ?: return@repeat
            if (qrPage != page) return@LaunchedEffect
            qrPage = null; waitingForBrowser = false; connectingLastfm = false
            message = if (user.isBlank()) "Signed in to Last.fm." else "Signed in as $user."
            refresh++
            return@LaunchedEffect
        }
    }
    val a = accounts ?: return
    val lastfmProblems by rememberLoaded("lastfm", refresh, cache = false) { org.json.JSONObject(scrobbleProblemsJson("lastfm")) }
    val lbProblems by rememberLoaded("listenbrainz", refresh, cache = false) { org.json.JSONObject(scrobbleProblemsJson("listenbrainz")) }
    SettingsList(padding) {
        item {
            SettingsGroup("Last.fm") {
                val user = a.lastfmUser
                if (user != null) {
                    switchRow(Icons.Rounded.MusicNote, "Last.fm", if (user.isBlank()) "Signed in" else "Signed in as $user", a.lastfmOn) { on -> run { core.setScrobbling(on, null); null } }
                    problemsRow(lastfmProblems)
                    linkRow(Icons.AutoMirrored.Rounded.Logout, "Sign out of Last.fm", null, trailing = {}) { run { core.signOut("lastfm"); "Signed out of Last.fm." } }
                } else {
                    infoRow(Icons.Rounded.MusicNote, "Last.fm", if (waitingForBrowser) "Waiting for Last.fm" else "Not connected", trailing = {
                        if (connectingLastfm || waitingForBrowser) TextButton(onClick = {
                            connectingLastfm = false; waitingForBrowser = false; qrPage = null
                            runCatching { core.lastfmStopWaiting() }
                        }) { Text("Cancel") }
                        else FilledTonalButton(enabled = !busy, onClick = { if (a.lastfmKeyBuiltIn) openLastfm() else connectingLastfm = true }) { Text("Connect") }
                    })
                    if (waitingForBrowser || connectingLastfm) blockRow {
                        if (waitingForBrowser) {
                            val page = qrPage
                            if (page != null) {
                                Text("Scan this with your phone's camera, sign in, and allow Needle. Needle signs in here by itself.")
                                QrCode(page, Modifier.size(220.dp))
                            } else Text("Allow Needle on the Last.fm page, then come back here.")
                            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                Button(enabled = !busy, onClick = {
                                    run {
                                        val u = core.lastfmComplete()
                                        waitingForBrowser = false; connectingLastfm = false; qrPage = null
                                        if (u.isBlank()) "Signed in to Last.fm." else "Signed in as $u."
                                    }
                                }) { Text("I allowed it") }
                                TextButton(enabled = !busy, onClick = { waitingForBrowser = false; qrPage = null; if (a.lastfmKeyBuiltIn) openLastfm() }) {
                                    Text(if (qrPage != null) "New code" else "Open the page again")
                                }
                            }
                        } else {
                            Text("This build needs your own Last.fm API account, from last.fm/api.")
                            TextField(key, { key = it }, label = { Text("API key") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                            TextField(secret, { secret = it }, label = { Text("Shared secret") }, singleLine = true, visualTransformation = PasswordVisualTransformation(), modifier = Modifier.fillMaxWidth())
                            Button(enabled = !busy && key.isNotBlank() && secret.isNotBlank(), onClick = { openLastfm() }) { Text("Sign in with Last.fm") }
                        }
                    }
                }
            }
        }
        item {
            SettingsGroup("ListenBrainz") {
                val user = a.listenbrainzUser
                if (user != null) {
                    switchRow(Icons.Rounded.Headphones, "ListenBrainz", if (user.isBlank()) "Signed in" else "Signed in as $user", a.listenbrainzOn) { on -> run { core.setScrobbling(null, on); null } }
                    problemsRow(lbProblems)
                    linkRow(Icons.AutoMirrored.Rounded.Logout, "Sign out of ListenBrainz", null, trailing = {}) { run { core.signOut("listenbrainz"); "Signed out of ListenBrainz." } }
                } else {
                    infoRow(Icons.Rounded.Headphones, "ListenBrainz", "Not connected", trailing = {
                        if (connectingLb) TextButton(onClick = { connectingLb = false }) { Text("Cancel") }
                        else FilledTonalButton(enabled = !busy, onClick = { connectingLb = true }) { Text("Connect") }
                    })
                    if (connectingLb) blockRow {
                        TextField(
                            token, { token = it }, label = { Text("User token") }, singleLine = true,
                            visualTransformation = PasswordVisualTransformation(),
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                            supportingText = { Text("On listenbrainz.org, under Settings.") },
                            modifier = Modifier.fillMaxWidth(),
                        )
                        Button(enabled = !busy && token.isNotBlank(), onClick = {
                            run {
                                val u = core.listenbrainzSignIn(token.trim())
                                connectingLb = false
                                if (u.isBlank()) "Signed in to ListenBrainz." else "Signed in as $u."
                            }
                        }) { Text("Sign in") }
                    }
                }
            }
        }
        playback?.let { p ->
            item {
                SettingsGroup("Names") {
                    switchRow(Icons.Rounded.Edit, "Fix artist names", "Apple Music's spelling, such as KiiiKiii", p.scrobbleCorrections) { on ->
                        val next = p.copy(scrobbleCorrections = on)
                        playback = next
                        saveInBackground { core.setPlaybackSettings(next) }
                    }
                }
            }
        }
        item {
            val lines = listOfNotNull(
                a.waiting.takeIf { it > 0u }?.let { "${count(it.toInt(), "listen")} waiting to be sent." },
                message ?: a.problem,
                "Songs count once played past half, or four minutes.",
            )
            lines.forEach { GroupNote(it, error = it == (message ?: a.problem) && message == null && a.problem != null) }
        }
    }
}

/**
 * Why listens did not reach a service, when some did not: each reason with how many listens it
 * holds back, then the latest ones held back. Opens under its row; hidden when nothing went wrong.
 */
private fun SettingsGroupScope.problemsRow(json: org.json.JSONObject?) {
    val reasons = json?.optJSONArray("reasons") ?: return
    if (reasons.length() == 0) return
    val recent = json.optJSONArray("recent")
    fun whenText(seconds: Long) = if (seconds <= 0) "some time ago" else
        android.text.format.DateUtils.getRelativeTimeSpanString(seconds * 1000, System.currentTimeMillis(), android.text.format.DateUtils.MINUTE_IN_MILLIS).toString()
    expandRow(Icons.Rounded.WarningAmber, "Why some listens were not sent", count(reasons.length(), "reason")) {
        for (i in 0 until reasons.length()) {
            val r = reasons.getJSONObject(i)
            Column {
                Text(r.optString("error"), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurface)
                Text("${count(r.optInt("listens"), "listen")} · ${if (r.optBoolean("failed")) "refused for good" else "will be tried again"} · last ${whenText(r.optLong("latest"))}", style = MaterialTheme.typography.bodySmall)
            }
        }
        if (recent != null && recent.length() > 0) {
            Text("Latest", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.onSurface)
            for (i in 0 until recent.length()) {
                val item = recent.getJSONObject(i)
                val title = item.optString("title")
                Column {
                    Text(if (title.isEmpty()) "A song no longer in your library" else "$title — ${item.optString("artist")}", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text("${whenText(item.optLong("played"))} · ${if (item.optBoolean("failed")) "refused" else count(item.optInt("attempts"), "attempt") + " so far"} · ${item.optString("error")}", style = MaterialTheme.typography.bodySmall, maxLines = 2)
                }
            }
        }
    }
}

/** A QR code of [text] (a sign-in page to open on a phone), dark on white with a quiet edge. */
@Composable
internal fun QrCode(text: String, modifier: Modifier = Modifier) {
    val code = remember(text) { runCatching { core.qrCode(text) }.getOrNull() } ?: return
    Canvas(modifier.clip(RoundedCornerShape(16.dp)).background(Color.White)) {
        val n = code.width.toInt()
        val cell = size.minDimension / (n + 8)
        val start = (size.minDimension - cell * n) / 2
        for (y in 0 until n) for (x in 0 until n) {
            if (code.dark[y * n + x]) drawRect(Color.Black, androidx.compose.ui.geometry.Offset(start + x * cell, start + y * cell), androidx.compose.ui.geometry.Size(cell + 0.5f, cell + 0.5f))
        }
    }
}

// ---------- Discord

/** Settings › Discord: Show on Discord, and while on: the card's lines, the picture, when nothing plays. */
@Composable
internal fun DiscordPage(padding: PaddingValues) {
    val context = LocalContext.current
    var settings by remember { mutableStateOf<DiscordSettings?>(null) }
    LaunchedEffect(Unit) { settings = withContext(Dispatchers.IO) { runCatching { core.discordSettings() }.getOrNull() } }
    val s = settings ?: return
    val installed = remember { Discord.installed(context) }
    fun save(next: DiscordSettings) {
        settings = next
        saveInBackground {
            core.setDiscordSettings(next)
            // Discord may have come onto the phone since Needle started.
            if (next.on && Discord.installed(context)) core.startDiscord()
        }
    }
    fun <T> choice(icon: androidx.compose.ui.graphics.vector.ImageVector, title: String, subtitle: String?, options: List<Pair<T, String>>, current: T, scope: SettingsGroupScope, set: (T) -> Unit) =
        scope.choiceRow(icon, title, subtitle, options.map { it.second }, options.indexOfFirst { it.first == current }.coerceAtLeast(0)) { set(options[it].first) }
    SettingsList(padding) {
        item {
            SettingsGroup(null) {
                switchRow(Icons.Rounded.Forum, "Show on Discord", if (installed) "What you play, on your profile" else "Discord is not on this phone", s.on) { save(s.copy(on = it)) }
                expandRow(Icons.Rounded.Info, "How it works", "Nothing to sign in to") {
                    Text("Your profile shows what plays and a time bar, through the Discord app on this phone. Needle talks only to the Discord app.")
                    Text("Discord can only show pictures from the web, so Needle finds the cover in Apple's iTunes catalog by artist and song name. Your files never leave this phone. Without a picture, Discord hides the third line.")
                }
            }
        }
        if (s.on) {
            item {
                SettingsGroup("The card") {
                    choice(Icons.Rounded.Title, "Listening to …", "The card's heading", listOf("song" to "Song", "artist" to "Artist", "needle" to "Needle"), s.title, this) { save(s.copy(title = it)) }
                    choice(Icons.Rounded.LooksOne, "First line", null, listOf("artist" to "Artist", "song" to "Song", "album" to "Album"), s.top, this) { save(s.copy(top = it)) }
                    choice(Icons.Rounded.LooksTwo, "Second line", null, listOf("song" to "Song", "artist" to "Artist", "album" to "Album", "none" to "None"), s.middle, this) { save(s.copy(middle = it)) }
                    choice(Icons.Rounded.Looks3, "Third line", null, listOf("album" to "Album", "song" to "Song", "artist" to "Artist", "none" to "None"), s.bottom, this) { save(s.copy(bottom = it)) }
                }
            }
            item {
                SettingsGroup("Picture") {
                    switchRow(Icons.Rounded.Image, "Look up covers", "From Apple's iTunes catalog, by name", s.covers) { save(s.copy(covers = it)) }
                    switchRow(Icons.Rounded.Verified, "Show the Needle logo", "A badge on the cover", s.logo) { save(s.copy(logo = it)) }
                }
            }
            item {
                SettingsGroup("When nothing plays") {
                    switchRow(Icons.Rounded.Pause, "Show while paused", "The song stays, marked Paused", s.paused) { save(s.copy(paused = it)) }
                    choice(Icons.Rounded.Timer, "Clear after", "Then the status goes, until you play", listOf(5u to "5 min", 10u to "10 min", 30u to "30 min", 60u to "1 h", 0u to "Never"), s.idleMinutes, this) { save(s.copy(idleMinutes = it)) }
                }
            }
        }
    }
}

// ---------- About

/** The log file being written, to Android's share sheet: copied where the share sheet may read it. */
private fun shareLog(context: Context) {
    NeedleApp.instance.scope.launch(Dispatchers.Main) {
        val file = withContext(Dispatchers.IO) {
            runCatching {
                val log = File(core.logFile())
                File(context.cacheDir, "logs").apply { mkdirs() }.resolve(log.name.ifBlank { "needle.log" }).also { log.copyTo(it, overwrite = true) }
            }.getOrNull()
        } ?: return@launch showMessage("There is no log yet")
        val uri = androidx.core.content.FileProvider.getUriForFile(context, "${context.packageName}.files", file)
        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_STREAM, uri)
            .putExtra(Intent.EXTRA_SUBJECT, "Needle log").addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        tryOpen("app to share with") { context.startActivity(Intent.createChooser(send, "Share the log file").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
    }
}

/**
 * Settings › About: the version, crash reports, the log and an error report, the website, Privacy,
 * Help, and the Welcome guide. The isolated preview and Play builds never self-update.
 */
@Composable
internal fun AboutPage(padding: PaddingValues) {
    val context = LocalContext.current
    val nav = LocalNav.current
    val version = remember { runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull() ?: "" }
    var crashes by remember { mutableStateOf(runCatching { core.crashReports() }.getOrDefault(true)) }
    val canUpdate = !BuildConfig.M3E && !BuildConfig.PLAY
    var playback by remember { mutableStateOf<PlaybackSettings?>(null) }
    if (canUpdate) LaunchedEffect(Unit) {
        playback = withContext(Dispatchers.IO) { runCatching { core.playbackSettings() }.getOrNull() }
    }
    SettingsList(padding) {
        item {
            SettingsGroup(null) {
                infoRow(Icons.Rounded.Info, "Needle for Android", "Version $version · no account, no ads, no tracking")
                if (BuildConfig.M3E) infoRow(Icons.Rounded.Schedule, "Updates", "This preview does not update itself")
            }
        }
        if (canUpdate) item {
            SettingsGroup("Updates") {
                row { fyi.nnx.needle.ui.UpdatesRow() }
                playback?.let { current ->
                    switchRow(Icons.Rounded.Schedule, "Check once a day", "Check for a newer version of Needle", current.checkUpdates) { on ->
                        val next = current.copy(checkUpdates = on)
                        playback = next
                        saveInBackground { core.setPlaybackSettings(next) }
                    }
                }
            }
        }
        item {
            SettingsGroup("Privacy and help") {
                switchRow(Icons.Rounded.BugReport, "Send crash reports", "Without file paths or names", crashes) { on ->
                    crashes = on
                    saveInBackground { core.setCrashReports(on) }
                }
                linkRow(Icons.Rounded.Description, "Log file", "What Needle does and any errors, kept on this phone", trailing = {}) { shareLog(context) }
                linkRow(Icons.Rounded.ContentCopy, "Copy error report", "Without file paths or your name", trailing = {}) {
                    NeedleApp.instance.scope.launch(Dispatchers.Main) {
                        val report = withContext(Dispatchers.IO) { runCatching { core.errorReport() }.getOrNull() } ?: return@launch showMessage("Could not make an error report")
                        context.getSystemService(android.content.ClipboardManager::class.java)?.setPrimaryClip(android.content.ClipData.newPlainText("Needle error report", report))
                        showMessage("Copied an error report, without file paths or your name. Paste it in an email to dot@nnx.fyi.")
                    }
                }
            }
        }
        item {
            SettingsGroup(null) {
                linkRow(Icons.Rounded.Language, "Website", "needle.nnx.fyi") {
                    tryOpen("web browser") { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://needle.nnx.fyi")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
                }
                linkRow(Icons.Rounded.Shield, "Privacy", "What Needle sends, and when") { nav.open(Route.Document(Doc.Privacy)) }
                linkRow(Icons.AutoMirrored.Rounded.HelpOutline, "Help", "Questions and answers") { nav.open(Route.Document(Doc.Help)) }
                linkRow(Icons.Rounded.WavingHand, "Welcome guide", "See it again") { Ui.welcome.value = true }
            }
        }
    }
}

