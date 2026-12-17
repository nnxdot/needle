package fyi.nnx.needle.m3e.extras

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.AccountCircle
import androidx.compose.material.icons.rounded.Alarm
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.BarChart
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.Build
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.DirectionsCar
import androidx.compose.material.icons.rounded.Dns
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Equalizer
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.Extension
import androidx.compose.material.icons.rounded.Forum
import androidx.compose.material.icons.rounded.Fullscreen
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.Language
import androidx.compose.material.icons.rounded.Lyrics
import androidx.compose.material.icons.rounded.Menu
import androidx.compose.material.icons.rounded.Movie
import androidx.compose.material.icons.rounded.NewReleases
import androidx.compose.material.icons.rounded.Palette
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.PictureInPicture
import androidx.compose.material.icons.rounded.PlayCircle
import androidx.compose.material.icons.rounded.SignalCellularAlt
import androidx.compose.material.icons.rounded.Speed
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material.icons.rounded.TextFields
import androidx.compose.material.icons.rounded.Translate
import androidx.compose.material.icons.rounded.Usb
import androidx.compose.material.icons.rounded.ViewAgenda
import androidx.compose.material.icons.rounded.Watch
import androidx.compose.material.icons.rounded.Waves
import androidx.compose.material.icons.rounded.Widgets
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedListItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.fromHtml
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fyi.nnx.needle.m3e.LocalNav
import fyi.nnx.needle.m3e.kit.M3Page
import fyi.nnx.needle.m3e.kit.SettingsGroup
import fyi.nnx.needle.m3e.kit.SettingsGroupScope
import fyi.nnx.needle.m3e.kit.SettingsIcon
import fyi.nnx.needle.m3e.settings.rowColors
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.core
import fyi.nnx.needle.ui.count

/*
 * Privacy and Help (the website's own pages, shipped inside the app), and What's new (every
 * version's notes: the newest open, the older ones folded, one row each).
 */

// ---------- What's new

/** One line of the release notes: the lead story, a feature with its icon, or a fix. */
private sealed interface NoteLine {
    data class Lead(val title: String, val text: String) : NoteLine
    data class Feature(val icon: ImageVector, val title: String, val text: String) : NoteLine
    data class Fix(val text: String) : NoteLine
}

private data class Release(val version: String, val tagline: String?, val lines: List<NoteLine>)

/** The notes' icon names (the desktop's), as the nearest Material icons. */
private fun noteIcon(name: String): ImageVector = when (name) {
    "globe" -> Icons.Rounded.Language
    "panel" -> Icons.Rounded.ViewAgenda
    "menu" -> Icons.Rounded.Menu
    "chevron-left" -> Icons.AutoMirrored.Rounded.ArrowBack
    "mini" -> Icons.Rounded.PictureInPicture
    "fullscreen" -> Icons.Rounded.Fullscreen
    "lyrics" -> Icons.Rounded.Lyrics
    "playlist" -> Icons.AutoMirrored.Rounded.QueueMusic
    "plugin" -> Icons.Rounded.Extension
    "palette" -> Icons.Rounded.Palette
    "player" -> Icons.Rounded.PlayCircle
    "computer" -> Icons.Rounded.Computer
    "widget" -> Icons.Rounded.Widgets
    "car" -> Icons.Rounded.DirectionsCar
    "sound" -> Icons.Rounded.GraphicEq
    "sync" -> Icons.Rounded.Sync
    "discord" -> Icons.Rounded.Forum
    "video" -> Icons.Rounded.Movie
    "album", "record" -> Icons.Rounded.Album
    "server" -> Icons.Rounded.Dns
    "signal" -> Icons.Rounded.SignalCellularAlt
    "usb" -> Icons.Rounded.Usb
    "account" -> Icons.Rounded.AccountCircle
    "watch" -> Icons.Rounded.Watch
    "wave" -> Icons.Rounded.Waves
    "translate" -> Icons.Rounded.Translate
    "image" -> Icons.Rounded.Image
    "chart" -> Icons.Rounded.BarChart
    "history" -> Icons.Rounded.History
    "eq" -> Icons.Rounded.Equalizer
    "artists" -> Icons.Rounded.Person
    "edit" -> Icons.Rounded.Edit
    "tag" -> Icons.Rounded.TextFields
    "moon" -> Icons.Rounded.Bedtime
    "speed" -> Icons.Rounded.Speed
    "alarm" -> Icons.Rounded.Alarm
    else -> Icons.Rounded.AutoAwesome
}

/** "**Title.** words" → the title and the words. */
private fun split(text: String): Pair<String, String> {
    val m = Regex("^\\*\\*(.+?)\\*\\*\\s*(.*)$").find(text) ?: return "" to text
    return m.groupValues[1].trimEnd('.') to m.groupValues[2]
}

private fun parse(version: String, text: String): Release {
    var tagline: String? = null
    val lines = mutableListOf<NoteLine>()
    text.lines().map { it.trim() }.filter { it.isNotEmpty() }.forEach { line ->
        when {
            line.startsWith("! ") -> split(line.removePrefix("! ")).let { (t, w) -> lines += NoteLine.Lead(t, w) }
            line.startsWith("- [") -> {
                val icon = line.substringAfter("[").substringBefore("]")
                val (t, w) = split(line.substringAfter("]").trim())
                lines += if (t.isEmpty()) NoteLine.Fix(w) else NoteLine.Feature(noteIcon(icon), t, w)
            }
            line.startsWith("- ") -> split(line.removePrefix("- ")).let { (t, w) ->
                lines += if (t.isEmpty()) NoteLine.Fix(w) else NoteLine.Feature(Icons.Rounded.AutoAwesome, t, w)
            }
            tagline == null && lines.isEmpty() -> tagline = line
            else -> lines += NoteLine.Fix(line)
        }
    }
    return Release(version, tagline, lines)
}

/** Route.WhatsNew. On a tablet's Settings the page sits in the pane: no Back there. */
@Composable
fun WhatsNewScreen(onBack: (() -> Unit)? = LocalNav.current.backOrNull()) {
    val releases = remember { runCatching { core.whatsNew() }.getOrDefault(emptyList()).map { parse(it.version, it.text) } }
    M3Page("What's new", onBack = onBack) { padding ->
        LazyColumn(contentPadding = padding) {
            releases.firstOrNull()?.let { newest ->
                item(key = newest.version) {
                    Column(Modifier.padding(horizontal = 20.dp, vertical = 4.dp)) {
                        Text(newest.version, style = MaterialTheme.typography.headlineSmall, modifier = Modifier.semantics { heading() })
                        newest.tagline?.let { Text(it, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant) }
                    }
                    SettingsGroup(null) { changes(newest) }
                }
            }
            if (releases.size > 1) item(key = "earlier-title") {
                Text("Earlier versions", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(start = 20.dp, top = 16.dp))
            }
            releases.drop(1).forEach { release ->
                item(key = release.version) {
                    var open by rememberSaveable(release.version) { mutableStateOf(false) }
                    val turn by animateFloatAsState(if (open) 180f else 0f, label = "open")
                    SettingsGroup(null, Modifier.padding(top = 6.dp)) {
                        row { shapes ->
                            SegmentedListItem(
                                onClick = { open = !open },
                                shapes = shapes,
                                modifier = Modifier.semantics { stateDescription = if (open) "Open" else "Closed" },
                                leadingContent = { SettingsIcon(Icons.Rounded.NewReleases) },
                                supportingContent = release.tagline?.let { { Text(it, maxLines = 2, overflow = TextOverflow.Ellipsis) } },
                                trailingContent = {
                                    Row(verticalAlignment = Alignment.CenterVertically) {
                                        Text(count(release.lines.size, "change"), style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                        Icon(Icons.Rounded.ExpandMore, null, Modifier.rotate(turn))
                                    }
                                },
                                colors = rowColors(),
                            ) { Text(release.version) }
                        }
                        if (open) changes(release)
                    }
                }
            }
        }
    }
}

/** A version's changes, each a row: its icon, its title, its first sentence (More for the rest). */
private fun SettingsGroupScope.changes(release: Release) {
    release.lines.forEach { line ->
        when (line) {
            is NoteLine.Lead -> changeRow(Icons.Rounded.AutoAwesome, line.title, line.text)
            is NoteLine.Feature -> changeRow(line.icon, line.title, line.text)
            is NoteLine.Fix -> changeRow(Icons.Rounded.Build, null, line.text)
        }
    }
}

private fun SettingsGroupScope.changeRow(icon: ImageVector, title: String?, text: String) {
    row { shapes ->
        var more by rememberSaveable(text) { mutableStateOf(false) }
        val cut = Regex("""(?<=[.!?])\s""").find(text)?.range?.first
        val short = if (cut != null && cut < text.length - 1) text.substring(0, cut) else text
        var clipped by remember(text) { mutableStateOf(false) }
        val rest = text.length > short.length || clipped
        SegmentedListItem(
            onClick = { more = !more },
            enabled = rest || more,
            shapes = shapes,
            leadingContent = { SettingsIcon(icon) },
            supportingContent = if (title != null) ({
                Text(
                    if (more) text else short,
                    maxLines = if (more) Int.MAX_VALUE else 2,
                    overflow = TextOverflow.Ellipsis,
                    onTextLayout = { if (!more && it.hasVisualOverflow) clipped = true },
                )
            }) else null,
            trailingContent = if (rest) ({ Text(if (more) "Less" else "More", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }) else null,
            colors = rowColors(),
        ) {
            if (title != null) Text(title)
            else Text(
                if (more) text else short,
                maxLines = if (more) Int.MAX_VALUE else 2,
                overflow = TextOverflow.Ellipsis,
                onTextLayout = { if (!more && it.hasVisualOverflow) clipped = true },
            )
        }
    }
}

// ---------- Privacy and Help, from the website's own pages

private sealed interface DocBlock {
    data class Heading(val text: String) : DocBlock
    data class Sub(val text: String) : DocBlock
    data class Question(val question: String, val answer: String) : DocBlock
    data class Para(val html: String) : DocBlock
    data class Item(val html: String) : DocBlock
}

private fun strip(html: String) = html.replace(Regex("<[^>]+>"), "").replace("&amp;", "&").replace("&nbsp;", " ").trim()

/** Reads the page's article into blocks (Needle's own pages, written by hand: a few tags). */
private fun readDoc(html: String, skip: Set<String>): Pair<String, List<DocBlock>> {
    val body = html.substringAfter("<article", html).substringAfter(">").substringBefore("</article>")
    val title = strip(Regex("<h1[^>]*>(.*?)</h1>", RegexOption.DOT_MATCHES_ALL).find(body)?.groupValues?.get(1) ?: "")
    val blocks = mutableListOf<DocBlock>()
    var skipping = false
    val tag = Regex("<(h2|h3|dt|dd|p|li|td)[^>]*>(.*?)</\\1>", RegexOption.DOT_MATCHES_ALL)
    var question: String? = null
    tag.findAll(body.substringAfter("</h1>")).forEach { m ->
        val (name, inner) = m.destructured
        when (name) {
            "h2" -> {
                skipping = strip(inner) in skip
                if (!skipping) blocks += DocBlock.Heading(strip(inner))
            }
            "h3" -> if (!skipping) blocks += DocBlock.Sub(strip(inner))
            "dt" -> question = strip(inner)
            "dd" -> if (!skipping && question !in skip) blocks += DocBlock.Question(question ?: "", inner.trim()).also { question = null }
            "p", "td" -> if (!skipping) blocks += DocBlock.Para(inner.trim())
            "li" -> if (!skipping) blocks += DocBlock.Item(inner.trim())
        }
    }
    return title to blocks
}

/** The website's words, with its links made whole. */
@Composable
private fun html(text: String): AnnotatedString {
    val link = TextLinkStyles(SpanStyle(color = MaterialTheme.colorScheme.primary, fontWeight = FontWeight.Medium))
    val whole = text
        .replace("href=\"/", "href=\"https://needle.nnx.fyi/")
        .replace("<code>", "<tt>").replace("</code>", "</tt>")
    return AnnotatedString.fromHtml(whole, linkStyles = link)
}

/** Route.Document: Privacy or Help, read from the website's page that ships inside the app. */
@Composable
fun DocScreen(route: Route.Document) {
    val doc = route.doc
    val context = LocalContext.current
    val read = remember(doc) {
        runCatching { context.assets.open("site/${doc.file}").bufferedReader().readText() }.getOrNull()?.let { readDoc(it, doc.skip) }
    }
    val (title, blocks) = read ?: ("" to emptyList())
    M3Page(doc.title, subtitle = title.ifBlank { null }) { padding ->
        LazyColumn(contentPadding = padding) {
            if (read == null) item { Text("This page could not be read.", modifier = Modifier.padding(20.dp), color = MaterialTheme.colorScheme.onSurfaceVariant) }
            itemsIndexed(blocks) { _, block ->
                when (block) {
                    is DocBlock.Heading -> Text(block.text, style = MaterialTheme.typography.headlineSmall, modifier = Modifier.semantics { heading() }.padding(start = 20.dp, end = 20.dp, top = 28.dp, bottom = 8.dp))
                    is DocBlock.Sub -> Text(block.text, style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.primary, modifier = Modifier.semantics { heading() }.padding(start = 20.dp, end = 20.dp, top = 14.dp, bottom = 2.dp))
                    is DocBlock.Para -> Text(html(block.html), style = MaterialTheme.typography.bodyLarge, modifier = Modifier.padding(horizontal = 20.dp, vertical = 6.dp))
                    is DocBlock.Item -> Row(Modifier.padding(horizontal = 20.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Box(Modifier.padding(top = 9.dp).size(6.dp).clip(CircleShape).background(MaterialTheme.colorScheme.primary))
                        Text(html(block.html), style = MaterialTheme.typography.bodyLarge)
                    }
                    is DocBlock.Question -> QuestionRow(block.question, html(block.answer))
                }
            }
        }
    }
}

/** A question in its own rounded card that opens to its answer. */
@Composable
private fun QuestionRow(question: String, answer: AnnotatedString) {
    var open by rememberSaveable(question) { mutableStateOf(false) }
    val turn by animateFloatAsState(if (open) 180f else 0f, label = "open")
    SettingsGroup(null, Modifier.padding(vertical = 4.dp)) {
        row { shapes ->
            SegmentedListItem(
                onClick = { open = !open },
                shapes = shapes,
                modifier = Modifier.semantics { stateDescription = if (open) "Open" else "Closed" },
                trailingContent = { Icon(Icons.Rounded.ExpandMore, null, Modifier.rotate(turn)) },
                supportingContent = if (open) ({ Text(answer, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.padding(top = 6.dp)) }) else null,
                colors = rowColors(),
            ) { Text(question, style = MaterialTheme.typography.titleMedium) }
        }
    }
}
