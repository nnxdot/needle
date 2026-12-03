package fyi.nnx.needle

import android.content.Context
import coil3.request.allowHardware
import fyi.nnx.needle.ui.shownCover
import kotlinx.coroutines.launch
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Paint
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.glance.ColorFilter
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.GlanceTheme
import androidx.glance.Image
import androidx.glance.ImageProvider
import androidx.glance.LocalSize
import androidx.glance.action.ActionParameters
import androidx.glance.action.actionParametersOf
import androidx.glance.action.actionStartActivity
import androidx.glance.action.clickable
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetReceiver
import androidx.glance.appwidget.LinearProgressIndicator
import androidx.glance.appwidget.SizeMode
import androidx.glance.appwidget.action.ActionCallback
import androidx.glance.appwidget.action.actionRunCallback
import androidx.glance.appwidget.cornerRadius
import androidx.glance.appwidget.provideContent
import androidx.glance.appwidget.updateAll
import androidx.glance.background
import androidx.glance.layout.Alignment
import androidx.glance.layout.Box
import androidx.glance.layout.Column
import androidx.glance.layout.ContentScale
import androidx.glance.layout.Row
import androidx.glance.layout.Spacer
import androidx.glance.layout.fillMaxHeight
import androidx.glance.layout.fillMaxSize
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.height
import androidx.glance.layout.padding
import androidx.glance.layout.size
import androidx.glance.layout.width
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextStyle
import androidx.glance.unit.ColorProvider
import fyi.nnx.needle.core.Song

/*
 * Home screen widgets, drawn like the app's player: a deep shade of the cover's colour fills
 * the widget; the cover sits on it; the play button is a pill in the cover's own colour.
 */

/** A cover, small, for a widget (widgets hold pictures in memory, so it stays small). */
private fun cover(path: String?, size: Int = 256): Bitmap? = path?.let {
    runCatching {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(it, bounds)
        val step = maxOf(1, minOf(bounds.outWidth, bounds.outHeight) / size)
        BitmapFactory.decodeFile(it, BitmapFactory.Options().apply { inSampleSize = step })?.let { b -> fyi.nnx.needle.ui.trimBars(b) }
    }.getOrNull()
}

/** A web cover (a source's song), through the app's image loader and its cache. */
private suspend fun webCover(context: Context, link: String, size: Int): Bitmap? = runCatching {
    val request = coil3.request.ImageRequest.Builder(context).data(link).size(size).allowHardware(false).build()
    val image = coil3.SingletonImageLoader.get(context).execute(request).image
    (image as? coil3.BitmapImage)?.bitmap?.let { fyi.nnx.needle.ui.trimBars(it) }
}.getOrNull()

/**
 * The widget's background: a deep shade of the cover's own colour, dark enough for white text;
 * Needle's charcoal without a cover.
 */
private fun deep(art: Bitmap?): Color {
    val palette = art?.let { androidx.palette.graphics.Palette.from(it).generate() }
    val rgb = palette?.darkVibrantSwatch?.rgb ?: palette?.vibrantSwatch?.rgb ?: palette?.darkMutedSwatch?.rgb
        ?: return Color(0xFF1B1918)
    val hct = com.materialkolor.hct.Hct.fromInt(rgb)
    return Color(com.materialkolor.hct.Hct.from(hct.hue, minOf(hct.chroma, 40.0), 18.0).toInt())
}

/** The cover's lively colour for the play button, light enough for a dark icon on it. */
private fun accent(art: Bitmap?): Color {
    val palette = art?.let { androidx.palette.graphics.Palette.from(it).generate() }
    val rgb = palette?.lightVibrantSwatch?.rgb ?: palette?.vibrantSwatch?.rgb ?: palette?.lightMutedSwatch?.rgb
        ?: return Color(0xFFE2B46C)
    val c = Color(rgb)
    // Lifted toward white until a dark icon reads on it.
    return if (c.luminance() < 0.45f) Color(c.red * 0.5f + 0.5f, c.green * 0.5f + 0.5f, c.blue * 0.5f + 0.5f) else c
}

private val White = ColorProvider(Color.White)
private val Soft = ColorProvider(Color(0xCCFFFFFF))
private val Faint = ColorProvider(Color(0x99FFFFFF))
private val Glass = ColorProvider(Color(0x26FFFFFF))
private val DarkIcon = ColorProvider(Color(0xFF1A1714))

/**
 * The widgets drawn again, when what plays changes: Recently added and Playlists only when asked
 * (they show no playing); the week's listening each time, as a song adds to it.
 */
suspend fun updateWidgets(context: Context, recent: Boolean = true) {
    runCatching { NowPlayingWidget().updateAll(context) }
    runCatching { StatsWidget().updateAll(context) }
    if (recent) {
        runCatching { RecentWidget().updateAll(context) }
        runCatching { PlaylistsWidget().updateAll(context) }
    }
}

// ---------- Now playing

private class Now(val song: Song?, val playing: Boolean, val progress: Float, val art: Bitmap?, val back: Color, val accent: Color)

class NowPlayingWidget : GlanceAppWidget() {
    override val sizeMode = SizeMode.Exact

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        // What plays, followed while the widget is on screen: a new song, play or pause, or a
        // step of the progress bar (every 2%) redraws it; nothing else does.
        val shown = NeedleApp.instance.playback
            .map { p ->
                val song = p?.current
                val step = if (song != null && song.duration > 0) ((p.position / song.duration) * 50).toInt() else 0
                Triple(song, p?.playing == true, step)
            }
            .distinctUntilChanged { a, b -> a.first?.id == b.first?.id && a.second == b.second && a.third == b.third }
        provideContent {
            val (song, playing, step) = shown.collectAsState(Triple(null, false, 0)).value
            // The one cover rule (a source's song has a web link): the link is fetched off the main thread.
            val link = song?.shownCover
            val art = androidx.compose.runtime.produceState<Bitmap?>(null, link) {
                value = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { if (link != null && link.startsWith("http")) webCover(context, link, 320) else cover(link, 320) }
            }.value
            val back = androidx.compose.runtime.remember(art) { deep(art) }
            val color = androidx.compose.runtime.remember(art) { accent(art) }
            val now = Now(song, playing, step / 50f, art, back, color)
            GlanceTheme {
                val size = LocalSize.current
                when {
                    size.height < 120.dp -> Strip(now)
                    size.width < 200.dp -> Small(now)
                    size.height < 250.dp -> Wide(now)
                    else -> Large(now)
                }
            }
        }
    }
}

/** The cover's deep colour behind everything. */
@Composable
private fun Backdrop(now: Now, content: @Composable () -> Unit) {
    Box(
        GlanceModifier.fillMaxSize().cornerRadius(28.dp).background(ColorProvider(now.back))
            .clickable(actionStartActivity<MainActivity>()),
    ) { content() }
}

@Composable
private fun CoverImage(now: Now, side: Dp, round: Dp = 18.dp) {
    Box(GlanceModifier.size(side).cornerRadius(round).background(Glass), contentAlignment = Alignment.Center) {
        if (now.art != null) {
            Image(ImageProvider(now.art), contentDescription = now.song?.title, contentScale = ContentScale.Crop, modifier = GlanceModifier.size(side).cornerRadius(round))
        } else {
            Image(ImageProvider(R.drawable.needle_logo), contentDescription = null, modifier = GlanceModifier.size(side * 0.5f).cornerRadius(10.dp))
        }
    }
}

@Composable
private fun Titles(now: Now, big: Boolean) {
    Text(
        now.song?.title ?: "Needle",
        maxLines = if (big) 2 else 1,
        style = TextStyle(color = White, fontSize = if (big) 22.sp else 17.sp, fontWeight = FontWeight.Bold),
    )
    Text(
        now.song?.artist ?: "Tap play for a shuffle of your music",
        maxLines = 1,
        style = TextStyle(color = Soft, fontSize = if (big) 15.sp else 13.sp),
    )
}

@Composable
private fun Progress(now: Now) {
    if (now.song == null) return
    LinearProgressIndicator(
        progress = now.progress,
        color = ColorProvider(now.accent),
        backgroundColor = ColorProvider(Color(0x33FFFFFF)),
        modifier = GlanceModifier.fillMaxWidth().height(4.dp).cornerRadius(2.dp),
    )
}

/** Previous, play, and next; `room` is the width they may take, and they shrink to fit it. */
@Composable
private fun Controls(now: Now, room: Dp, play: Dp = 64.dp) {
    val compact = room < 176.dp
    val round = if (compact) 34.dp else 42.dp
    val gap = if (compact) 6.dp else 10.dp
    val pill = if (compact) minOf(52.dp, room - round * 2 - gap * 2) else play
    Row(verticalAlignment = Alignment.CenterVertically) {
        Round(R.drawable.ic_widget_previous, "Previous", actionRunCallback<Previous>(), round)
        Spacer(GlanceModifier.width(gap))
        PlayPill(now, pill.coerceAtLeast(40.dp), if (compact) 40.dp else 48.dp)
        Spacer(GlanceModifier.width(gap))
        Round(R.drawable.ic_widget_next, "Next", actionRunCallback<Next>(), round)
    }
}

/** Play or pause: a pill in the cover's colour, as the app's player button. */
@Composable
private fun PlayPill(now: Now, width: Dp, height: Dp = 48.dp) {
    Box(
        GlanceModifier.size(width, height).cornerRadius(height / 2).background(ColorProvider(now.accent)).clickable(actionRunCallback<Toggle>()),
        contentAlignment = Alignment.Center,
    ) {
        Image(
            ImageProvider(if (now.playing) R.drawable.ic_widget_pause else R.drawable.ic_widget_play),
            contentDescription = if (now.playing) "Pause" else "Play",
            colorFilter = ColorFilter.tint(DarkIcon),
            modifier = GlanceModifier.size(height * 0.5f),
        )
    }
}

@Composable
private fun Round(icon: Int, label: String, action: androidx.glance.action.Action, size: Dp = 42.dp) {
    Box(GlanceModifier.size(size).cornerRadius(size / 2).background(Glass).clickable(action), contentAlignment = Alignment.Center) {
        Image(ImageProvider(icon), contentDescription = label, colorFilter = ColorFilter.tint(White), modifier = GlanceModifier.size(size * 0.52f))
    }
}

/** The Needle mark and name, small, in a corner. */
@Composable
private fun Mark() {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Image(ImageProvider(R.drawable.needle_logo_small), contentDescription = null, modifier = GlanceModifier.size(18.dp).cornerRadius(5.dp))
        Spacer(GlanceModifier.width(6.dp))
        Text("Needle", style = TextStyle(color = Faint, fontSize = 12.sp, fontWeight = FontWeight.Medium))
    }
}

/**
 * One row (4×1, the size it starts at): a small cover, the song and artist, and the buttons,
 * as a music notification is laid out.
 */
@Composable
private fun Strip(now: Now) {
    val size = LocalSize.current
    val cover = (size.height - 16.dp).coerceIn(36.dp, 56.dp)
    Box(
        GlanceModifier.fillMaxSize().cornerRadius(size.height / 2).background(ColorProvider(now.back))
            .clickable(actionStartActivity<MainActivity>()),
        contentAlignment = Alignment.Center,
    ) {
        Row(GlanceModifier.fillMaxSize().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            // Made narrow, it lets go of the cover, then of Previous: play and Next always fit.
            if (size.width >= 230.dp) {
                CoverImage(now, cover, cover / 2)
                Spacer(GlanceModifier.width(10.dp))
            } else Spacer(GlanceModifier.width(6.dp))
            Column(GlanceModifier.defaultWeight()) {
                Text(now.song?.title ?: "Needle", maxLines = 1, style = TextStyle(color = White, fontSize = 14.sp, fontWeight = FontWeight.Bold))
                Text(now.song?.artist ?: "Tap play for a shuffle", maxLines = 1, style = TextStyle(color = Soft, fontSize = 12.sp))
            }
            if (size.width >= 190.dp) {
                Spacer(GlanceModifier.width(4.dp))
                Round(R.drawable.ic_widget_previous, "Previous", actionRunCallback<Previous>(), 36.dp)
            }
            Spacer(GlanceModifier.width(4.dp))
            PlayPill(now, 44.dp, 36.dp)
            Spacer(GlanceModifier.width(4.dp))
            Round(R.drawable.ic_widget_next, "Next", actionRunCallback<Next>(), 36.dp)
        }
    }
}

/** Small (2×2): the cover fills it, the play pill in a corner, progress along the foot. */
@Composable
private fun Small(now: Now) {
    Backdrop(now) {
        if (now.art != null) {
            Image(ImageProvider(now.art), contentDescription = now.song?.title, contentScale = ContentScale.Crop, modifier = GlanceModifier.fillMaxSize().cornerRadius(28.dp))
        }
        Column(GlanceModifier.fillMaxSize().padding(12.dp), verticalAlignment = Alignment.Bottom, horizontalAlignment = Alignment.End) {
            PlayPill(now, 56.dp, 44.dp)
        }
    }
}

/** Wide and short (4×2): the cover at full height, the song, progress, and the buttons. */
@Composable
private fun Wide(now: Now) {
    val size = LocalSize.current
    // The cover gives way so the buttons (120 dp at their smallest) always fit beside it.
    val side = minOf(size.height - 28.dp, size.width * 0.36f, size.width - 42.dp - 120.dp).coerceAtLeast(48.dp)
    val room = size.width - 28.dp - side - 14.dp
    Backdrop(now) {
        Row(GlanceModifier.fillMaxSize().padding(14.dp), verticalAlignment = Alignment.CenterVertically) {
            CoverImage(now, side)
            Spacer(GlanceModifier.width(14.dp))
            Column(GlanceModifier.defaultWeight().fillMaxHeight(), verticalAlignment = Alignment.CenterVertically) {
                Titles(now, big = false)
                Spacer(GlanceModifier.height(10.dp))
                Progress(now)
                Spacer(GlanceModifier.height(10.dp))
                Controls(now, room)
            }
        }
    }
}

/** Large (4×3 and up): the cover and the mark at the top, the song big, then the controls. */
@Composable
private fun Large(now: Now) {
    Backdrop(now) {
        Column(GlanceModifier.fillMaxSize().padding(18.dp)) {
            Row(GlanceModifier.fillMaxWidth(), verticalAlignment = Alignment.Top) {
                CoverImage(now, 96.dp, 20.dp)
                Spacer(GlanceModifier.defaultWeight())
                Mark()
            }
            Spacer(GlanceModifier.defaultWeight())
            Titles(now, big = true)
            Spacer(GlanceModifier.height(12.dp))
            Progress(now)
            Spacer(GlanceModifier.height(12.dp))
            Row(GlanceModifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) { Controls(now, LocalSize.current.width - 36.dp, 88.dp) }
        }
    }
}

/**
 * A widget's button with Needle closed: the playback service starts too, by connecting to it
 * for a moment, so the song has its notification, lock screen player, and Bluetooth buttons,
 * and Android does not stop it. (A widget's tap may start it, where a background task may not.)
 */
internal fun startPlaybackService(context: Context) {
    // The app's own context: a widget's is a receiver's, which may not connect to a service.
    val app = context.applicationContext
    NeedleApp.instance.scope.launch(kotlinx.coroutines.Dispatchers.Main) {
        runCatching {
            val token = androidx.media3.session.SessionToken(app, android.content.ComponentName(app, PlaybackService::class.java))
            val connecting = androidx.media3.session.MediaController.Builder(app, token).buildAsync()
            // Long enough for the service to see the song start and keep itself running.
            kotlinx.coroutines.delay(5000)
            androidx.media3.session.MediaController.releaseFuture(connecting)
        }
    }
}

class Toggle : ActionCallback {
    override suspend fun onAction(context: Context, glanceId: GlanceId, parameters: ActionParameters) {
        val core = NeedleApp.instance.core
        // Nothing to go on with: shuffle the whole library. Asked of the core itself: just
        // after a start the app has not yet heard of the song it brought back, paused.
        // A library that cannot answer (busy, or broken) leaves the press undone; it does not close Needle.
        runCatching {
            if (!NeedleApp.instance.remoteShown.value && core.playback().current == null) {
                core.play(core.searchSongsPage("shuffle limit 200", 0u, 200u).map { it.id }, 0u)
                fyi.nnx.needle.ui.startedFrom.value = null
            }
            else fyi.nnx.needle.ui.Controls.toggle()
        }
        startPlaybackService(context)
        // The app looks at the player at once, and the widget then shows the press.
        NeedleApp.instance.wake()
        updateWidgets(context)
    }
}

class Next : ActionCallback {
    override suspend fun onAction(context: Context, glanceId: GlanceId, parameters: ActionParameters) {
        fyi.nnx.needle.ui.Controls.next()
        startPlaybackService(context)
        // The app looks at the player at once, and the widget then shows the press.
        NeedleApp.instance.wake()
        updateWidgets(context)
    }
}

class Previous : ActionCallback {
    override suspend fun onAction(context: Context, glanceId: GlanceId, parameters: ActionParameters) {
        fyi.nnx.needle.ui.Controls.previous()
        startPlaybackService(context)
        // The app looks at the player at once, and the widget then shows the press.
        NeedleApp.instance.wake()
        updateWidgets(context)
    }
}

class NowPlayingReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = NowPlayingWidget()
}

// ---------- Recently added: tap an album to play it

private val AlbumKey = ActionParameters.Key<String>("album")

class RecentWidget : GlanceAppWidget() {
    override val sizeMode = SizeMode.Exact

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val albums = runCatching { NeedleApp.instance.core.home().added.take(4) }.getOrDefault(emptyList())
        val items = albums.map { ShelfItem(it.title.ifBlank { "Unknown album" }, it.artist, cover(it.artwork, 192), actionRunCallback<PlayAlbum>(actionParametersOf(AlbumKey to it.key))) }
        provideContent { GlanceTheme { Shelf("Recently added", "Your new albums show here.", items) } }
    }
}

/** One cover on a widget's shelf: its name, a grey line, and what a tap plays. */
private class ShelfItem(val title: String, val detail: String, val art: Bitmap?, val action: androidx.glance.action.Action)

/**
 * A widget of covers to play (Recently added, Playlists): its title and the mark, then as many
 * covers as fit, each with its name under it, on the first cover's deep colour.
 */
@Composable
private fun Shelf(title: String, empty: String, items: List<ShelfItem>) {
    val back = deep(items.firstNotNullOfOrNull { it.art })
    val size = LocalSize.current
    val count = ((size.width - 28.dp) / 84.dp).toInt().coerceIn(1, 4)
    val side = ((size.width - 28.dp - 10.dp * (count - 1)) / count).coerceAtMost(size.height - 76.dp).coerceAtLeast(48.dp)
    Box(GlanceModifier.fillMaxSize().cornerRadius(28.dp).background(ColorProvider(back))) {
        Column(GlanceModifier.fillMaxSize().padding(14.dp)) {
            Row(GlanceModifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(title, style = TextStyle(color = White, fontSize = 16.sp, fontWeight = FontWeight.Bold), modifier = GlanceModifier.defaultWeight())
                Image(ImageProvider(R.drawable.needle_logo_small), contentDescription = null, modifier = GlanceModifier.size(18.dp).cornerRadius(5.dp))
            }
            Spacer(GlanceModifier.height(10.dp))
            if (items.isEmpty()) Text(empty, style = TextStyle(color = Soft, fontSize = 13.sp))
            Row(GlanceModifier.fillMaxWidth()) {
                items.take(count).forEachIndexed { i, item ->
                    if (i > 0) Spacer(GlanceModifier.width(10.dp))
                    Column(GlanceModifier.width(side).clickable(item.action)) {
                        Box(GlanceModifier.size(side).cornerRadius(16.dp).background(Glass), contentAlignment = Alignment.Center) {
                            if (item.art != null) Image(ImageProvider(item.art), contentDescription = item.title, contentScale = ContentScale.Crop, modifier = GlanceModifier.size(side).cornerRadius(16.dp))
                            else Image(ImageProvider(R.drawable.needle_logo), contentDescription = null, modifier = GlanceModifier.size(side * 0.4f))
                        }
                        Spacer(GlanceModifier.height(6.dp))
                        Text(item.title, maxLines = 1, style = TextStyle(color = White, fontSize = 12.sp, fontWeight = FontWeight.Medium))
                        Text(item.detail, maxLines = 1, style = TextStyle(color = Faint, fontSize = 11.sp))
                    }
                }
            }
        }
    }
}

class PlayAlbum : ActionCallback {
    override suspend fun onAction(context: Context, glanceId: GlanceId, parameters: ActionParameters) {
        val key = parameters[AlbumKey] ?: return
        val core = NeedleApp.instance.core
        // A library that cannot answer leaves the press undone; it does not close Needle.
        runCatching { core.play(core.albumSongs(key).map { it.id }, 0u) }.onSuccess { fyi.nnx.needle.ui.startedFrom.value = null }
        startPlaybackService(context)
        // The app looks at the player at once, and the widget then shows the press.
        NeedleApp.instance.wake()
        updateWidgets(context)
    }
}

class RecentReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = RecentWidget()
}

// ---------- Playlists: tap one to play it

private val PlaylistKey = ActionParameters.Key<String>("playlist")

class PlaylistsWidget : GlanceAppWidget() {
    override val sizeMode = SizeMode.Exact

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val playlists = runCatching { NeedleApp.instance.core.playlists().take(4) }.getOrDefault(emptyList())
        val items = playlists.map {
            ShelfItem(
                it.name,
                if (it.songs == 1u) "1 song" else "${it.songs} songs",
                cover(it.artwork ?: it.mosaic.firstOrNull(), 192),
                actionRunCallback<PlayPlaylist>(actionParametersOf(PlaylistKey to it.id)),
            )
        }
        provideContent { GlanceTheme { Shelf("Playlists", "Your playlists show here.", items) } }
    }
}

class PlayPlaylist : ActionCallback {
    override suspend fun onAction(context: Context, glanceId: GlanceId, parameters: ActionParameters) {
        val id = parameters[PlaylistKey] ?: return
        val core = NeedleApp.instance.core
        // A library that cannot answer leaves the press undone; it does not close Needle.
        // By the core, off the main thread: a waiting account playlist is read first.
        kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { runCatching { core.playPlaylist(id, 0u, false) } }
            .onSuccess { fyi.nnx.needle.ui.startedFrom.value = null }
        startPlaybackService(context)
        NeedleApp.instance.wake()
        updateWidgets(context, recent = false)
    }
}

class PlaylistsReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = PlaylistsWidget()
}

// ---------- My radio: one tap starts radio from what you play most

class RadioWidget : GlanceAppWidget() {
    override val sizeMode = SizeMode.Exact

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        provideContent {
            GlanceTheme {
                val size = LocalSize.current
                // Needle's amber, light at the top and deep at the foot, as on the iPhone.
                Box(
                    GlanceModifier.fillMaxSize().cornerRadius(28.dp).background(ImageProvider(R.drawable.widget_radio_back))
                        .clickable(actionRunCallback<StartRadio>()),
                ) {
                    Column(GlanceModifier.fillMaxSize().padding(16.dp)) {
                        Image(ImageProvider(R.drawable.ic_widget_radio), contentDescription = null, colorFilter = ColorFilter.tint(White), modifier = GlanceModifier.size(36.dp))
                        Spacer(GlanceModifier.defaultWeight())
                        Text("My radio", maxLines = 1, style = TextStyle(color = White, fontSize = 17.sp, fontWeight = FontWeight.Bold))
                        if (size.height >= 110.dp) Text("Songs like the ones you love", maxLines = 2, style = TextStyle(color = Soft, fontSize = 12.sp))
                    }
                }
            }
        }
    }
}

class StartRadio : ActionCallback {
    override suspend fun onAction(context: Context, glanceId: GlanceId, parameters: ActionParameters) {
        val core = NeedleApp.instance.core
        // From the song played most of late, or any song when nothing has played yet: the first
        // that can start one (a song whose file is gone cannot).
        runCatching {
            val top = runCatching { core.stats(30u).topSongs.mapNotNull { it.songId } }.getOrDefault(emptyList())
            val any = core.searchSongsPage("shuffle limit 1", 0u, 1u).map { it.id }
            // Your station, as Home's tile starts it: that tile shows the playing mark.
            (top + any).firstOrNull { runCatching { core.startRadio(it) }.isSuccess }
                ?.let { fyi.nnx.needle.ui.startedFrom.value = fyi.nnx.needle.ui.StartStation }
        }
        startPlaybackService(context)
        NeedleApp.instance.wake()
        updateWidgets(context, recent = false)
    }
}

class RadioReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = RadioWidget()
}

// ---------- Listening: this week in numbers; a tap opens the History page

class StatsWidget : GlanceAppWidget() {
    override val sizeMode = SizeMode.Exact

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val week = runCatching { NeedleApp.instance.core.stats(7u) }.getOrNull()
        val minutes = ((week?.seconds ?: 0.0) / 60).toInt()
        val time = if (minutes >= 60) "${minutes / 60} h ${minutes % 60} min" else "$minutes min"
        val songs = week?.songs?.toInt() ?: 0
        val top = week?.topArtists?.firstOrNull()?.artist?.takeIf { it.isNotBlank() }
        val open = android.content.Intent(context, MainActivity::class.java).putExtra(OpenExtra, "history")
        provideContent {
            GlanceTheme {
                Box(GlanceModifier.fillMaxSize().cornerRadius(28.dp).background(ColorProvider(Color(0xFF1B1918))).clickable(androidx.glance.appwidget.action.actionStartActivity(open))) {
                    Column(GlanceModifier.fillMaxSize().padding(16.dp)) {
                        Text("THIS WEEK", style = TextStyle(color = ColorProvider(Color(0xFFE2B46C)), fontSize = 11.sp, fontWeight = FontWeight.Bold))
                        Text(time, maxLines = 1, style = TextStyle(color = White, fontSize = 26.sp, fontWeight = FontWeight.Bold))
                        Text(if (songs == 1) "1 song" else "$songs songs", style = TextStyle(color = Soft, fontSize = 12.sp))
                        Spacer(GlanceModifier.defaultWeight())
                        if (top != null) Text("Most: $top", maxLines = 2, style = TextStyle(color = White, fontSize = 12.sp, fontWeight = FontWeight.Bold))
                    }
                }
            }
        }
    }
}

class StatsReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = StatsWidget()
}

/** The page a widget opens Needle at ("history"), an extra on its intent (MainActivity). */
const val OpenExtra = "fyi.nnx.needle.open"
