package fyi.nnx.needle

import android.net.Uri
import android.os.Handler
import android.os.Looper
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.common.SimpleBasePlayer
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.LibraryResult
import androidx.media3.session.MediaLibraryService
import androidx.media3.session.MediaSession
import com.google.common.collect.ImmutableList
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import fyi.nnx.needle.core.Album
import fyi.nnx.needle.core.Needle
import fyi.nnx.needle.core.Playback
import fyi.nnx.needle.core.RepeatMode
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.ui.asPlayback
import fyi.nnx.needle.ui.shownCover
import java.io.File

/**
 * Keeps Needle playing in the background, with the player in the notification, on the lock
 * screen, and for Bluetooth buttons; and offers the library to Android Auto and other
 * browsers. Needle's own core plays the sound; this tells Android what plays and passes its
 * buttons on.
 */
@androidx.annotation.OptIn(markerClass = [UnstableApi::class])
class PlaybackService : MediaLibraryService() {
    private var session: MediaLibrarySession? = null
    private var library: Library? = null
    private var focus: AudioFocus? = null
    private var locks: PlaybackLocks? = null

    @UnstableApi
    override fun onCreate() {
        super.onCreate()
        val core = NeedleApp.instance.core
        // The player's buttons chosen in Settings, in the notification as far as Android allows.
        val player = NeedlePlayer(Looper.getMainLooper(), core, ::refreshButtons)
        val callback = Library(core)
        library = callback
        // Tapping the notification, the lock screen's player, or a TV's "now playing" opens Needle.
        val open = android.app.PendingIntent.getActivity(
            this, 0, android.content.Intent(this, MainActivity::class.java),
            android.app.PendingIntent.FLAG_IMMUTABLE or android.app.PendingIntent.FLAG_UPDATE_CURRENT,
        )
        session = MediaLibrarySession.Builder(this, player, callback).setSessionActivity(open).build()
        focus = AudioFocus(this).also { it.start() }
        locks = PlaybackLocks(this).also { it.start() }
        // Apple Music's player (the hidden player page and its audio focus) lives with this
        // service: the core plays Apple Music songs there, and Android shows them as any song.
        fyi.nnx.needle.applemusic.AppleMusicHost.start(this)
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo) = session

    private val notificationButtons = NotificationButtons()

    /**
     * The notification's buttons (Settings › Appearance › Player buttons): Shuffle, Repeat, and
     * Favorite where chosen, in the chosen order. Where Previous or Next is not chosen, the first
     * of them takes its place; the rest go in the notification's overflow, as Android allows.
     * Previous and Next stay as commands for headphones and cars. Lyrics, the queue, and
     * speakers have no place there.
     */
    private fun refreshButtons(playback: Playback?) {
        val s = session ?: return
        val more = NeedleApp.instance.more.value
        val repeat = playback?.repeat ?: RepeatMode.OFF
        val favorite = (playback?.current?.rating?.toInt() ?: 0) >= 4
        // Lit while shuffle stays on (Settings › Playback › Shuffle stays on).
        val shuffled = playback?.shuffle == true && more.shuffleStays
        val chosen = notificationButtons.changed(more.playerButtons, repeat, favorite, shuffled) ?: return
        // The places Previous and Next leave free, in order.
        val free = ArrayDeque(listOfNotNull(
            androidx.media3.session.CommandButton.SLOT_BACK.takeIf { "previous" !in chosen },
            androidx.media3.session.CommandButton.SLOT_FORWARD.takeIf { "next" !in chosen },
        ))
        val buttons = chosen.mapNotNull { name ->
            when (name) {
                "shuffle" -> androidx.media3.session.CommandButton.Builder(
                    if (shuffled) androidx.media3.session.CommandButton.ICON_SHUFFLE_ON else androidx.media3.session.CommandButton.ICON_SHUFFLE_OFF,
                )
                    .setDisplayName("Shuffle")
                    .setSessionCommand(androidx.media3.session.SessionCommand(SHUFFLE, android.os.Bundle.EMPTY))
                "repeat" -> androidx.media3.session.CommandButton.Builder(
                    when (repeat) {
                        fyi.nnx.needle.core.RepeatMode.ALL -> androidx.media3.session.CommandButton.ICON_REPEAT_ALL
                        fyi.nnx.needle.core.RepeatMode.ONE -> androidx.media3.session.CommandButton.ICON_REPEAT_ONE
                        else -> androidx.media3.session.CommandButton.ICON_REPEAT_OFF
                    },
                ).setDisplayName("Repeat").setSessionCommand(androidx.media3.session.SessionCommand(REPEAT, android.os.Bundle.EMPTY))
                "favorite" -> androidx.media3.session.CommandButton.Builder(
                    if (favorite) androidx.media3.session.CommandButton.ICON_HEART_FILLED else androidx.media3.session.CommandButton.ICON_HEART_UNFILLED,
                ).setDisplayName(if (favorite) "Take out of favorites" else "Add to favorites")
                    .setSessionCommand(androidx.media3.session.SessionCommand(FAVORITE, android.os.Bundle.EMPTY))
                else -> null
            }?.setSlots(free.removeFirstOrNull() ?: androidx.media3.session.CommandButton.SLOT_OVERFLOW)?.build()
        }
        s.setMediaButtonPreferences(buttons)
    }

    override fun onDestroy() {
        fyi.nnx.needle.applemusic.AppleMusicHost.release()
        focus?.stop()
        focus = null
        locks?.stop()
        locks = null
        session?.run {
            player.release()
            release()
        }
        session = null
        library?.close()
        library = null
        super.onDestroy()
    }
}

/** Only filter the saved list when it changes. Equivalent lists still give Android no update. */
internal class NotificationButtons {
    private var stored: List<String>? = null
    private var chosen: List<String> = emptyList()
    private var repeat: RepeatMode? = null
    private var favorite = false
    private var shuffled = false

    fun changed(stored: List<String>, repeat: RepeatMode, favorite: Boolean, shuffled: Boolean): List<String>? {
        val next = if (stored == this.stored) chosen else {
            this.stored = stored.toList()
            fyi.nnx.needle.ui.chosenButtons(stored)
        }
        if (next == chosen && repeat == this.repeat && favorite == this.favorite && shuffled == this.shuffled) return null
        chosen = next
        this.repeat = repeat
        this.favorite = favorite
        this.shuffled = shuffled
        return chosen
    }
}

/** The notification's own buttons (see [PlaybackService.refreshButtons]). */
private const val SHUFFLE = "fyi.nnx.needle.SHUFFLE"
private const val REPEAT = "fyi.nnx.needle.REPEAT"
private const val FAVORITE = "fyi.nnx.needle.FAVORITE"

private const val ROOT = "root"
private const val ALBUMS = "albums"
private const val RECENT = "recent"
private const val PLAYLISTS = "playlists"
private const val FAVORITES = "favorites"

/** Between a song's id and where a car listed it, in the ids the car is given. */
private const val IN = "\u001Fin:"

/** The song a car's id names ("song:<id>", maybe with where it was listed), or `null`. */
private fun songId(mediaId: String): String? = mediaId.substringAfter("song:", "").substringBefore(IN).ifBlank { null }

/** The library as a car shows it: shelves, then albums and playlists, then songs. */
@UnstableApi
private class Library(private val core: Needle) : MediaLibraryService.MediaLibrarySession.Callback {
    private val executor = com.google.common.util.concurrent.MoreExecutors.listeningDecorator(java.util.concurrent.Executors.newSingleThreadExecutor())
    fun close() { executor.shutdownNow() }
    private fun folder(id: String, title: String, subtitle: String? = null, art: String? = null): MediaItem =
        MediaItem.Builder()
            .setMediaId(id)
            .setMediaMetadata(
                MediaMetadata.Builder()
                    .setTitle(title)
                    .setSubtitle(subtitle)
                    .setArtworkUri(ArtworkProvider.uri(art))
                    .setIsBrowsable(true)
                    .setIsPlayable(false)
                    .build(),
            )
            .build()

    private fun album(a: Album) = folder("album:${a.key}", a.title.ifBlank { "Unknown album" }, a.artist, a.artwork)

    /**
     * Songs as a car lists them. Each says where it was listed (`parent`), so a song picked from
     * an album or a playlist plays on into the rest of it (see [onSetMediaItems]).
     */
    private fun songs(list: List<Song>, parent: String? = null, covers: Boolean = true): List<MediaItem> =
        list.map { songItem(it, if (parent == null) "song:${it.id}" else "song:${it.id}$IN$parent", queued = !covers) }

    /**
     * The songs listed under `parent`, from the start, for a song picked there to play on. Read a
     * page (the core gives at most 1000) at a time, up to 5000 songs.
     */
    private fun songsIn(parent: String): List<Song>? {
        val page: (UInt) -> List<Song> = when {
            parent == FAVORITES -> { at -> core.searchSongsPage("rating >= 4 order by title", at, 1000u) }
            parent.startsWith("album:") -> { at -> core.albumSongsPage(parent.removePrefix("album:"), at, 1000u) }
            parent.startsWith("playlist:") -> { at -> core.playlistSongsPage(parent.removePrefix("playlist:"), at, 1000u) }
            else -> return null
        }
        val all = ArrayList<Song>()
        while (all.size < 5000) {
            val next = page(all.size.toUInt())
            all += next
            if (next.size < 1000) break
        }
        return all
    }

    // The notification's (and a watch's) own buttons: Shuffle, Repeat, and Favorite.
    override fun onConnect(session: MediaSession, controller: MediaSession.ControllerInfo): MediaSession.ConnectionResult {
        val commands = MediaSession.ConnectionResult.DEFAULT_SESSION_AND_LIBRARY_COMMANDS.buildUpon()
            .add(androidx.media3.session.SessionCommand(SHUFFLE, android.os.Bundle.EMPTY))
            .add(androidx.media3.session.SessionCommand(REPEAT, android.os.Bundle.EMPTY))
            .add(androidx.media3.session.SessionCommand(FAVORITE, android.os.Bundle.EMPTY))
            .build()
        return MediaSession.ConnectionResult.AcceptedResultBuilder(session).setAvailableSessionCommands(commands).build()
    }

    override fun onCustomCommand(
        session: MediaSession,
        controller: MediaSession.ControllerInfo,
        customCommand: androidx.media3.session.SessionCommand,
        args: android.os.Bundle,
    ): ListenableFuture<androidx.media3.session.SessionResult> {
        val playback = runCatching { core.playback() }.getOrNull()
        when (customCommand.customAction) {
            SHUFFLE -> fyi.nnx.needle.ui.Controls.shuffle()
            REPEAT -> fyi.nnx.needle.ui.Controls.setRepeat(
                when (playback?.repeat) {
                    fyi.nnx.needle.core.RepeatMode.OFF, null -> fyi.nnx.needle.core.RepeatMode.ALL
                    fyi.nnx.needle.core.RepeatMode.ALL -> fyi.nnx.needle.core.RepeatMode.ONE
                    fyi.nnx.needle.core.RepeatMode.ONE -> fyi.nnx.needle.core.RepeatMode.OFF
                },
            )
            FAVORITE -> playback?.current?.let { song ->
                executor.execute {
                    runCatching { core.toggleFavorite(song.id) }
                    NeedleApp.instance.ratingChanged(song)
                }
            }
            else -> return Futures.immediateFuture(androidx.media3.session.SessionResult(androidx.media3.session.SessionError.ERROR_NOT_SUPPORTED))
        }
        NeedleApp.instance.wake()
        return Futures.immediateFuture(androidx.media3.session.SessionResult(androidx.media3.session.SessionResult.RESULT_SUCCESS))
    }

    override fun onGetLibraryRoot(
        session: MediaLibraryService.MediaLibrarySession,
        browser: MediaSession.ControllerInfo,
        params: MediaLibraryService.LibraryParams?,
    ): ListenableFuture<LibraryResult<MediaItem>> =
        Futures.immediateFuture(LibraryResult.ofItem(folder(ROOT, "Needle"), params))

    override fun onGetChildren(
        session: MediaLibraryService.MediaLibrarySession,
        browser: MediaSession.ControllerInfo,
        parentId: String,
        page: Int,
        pageSize: Int,
        params: MediaLibraryService.LibraryParams?,
    ): ListenableFuture<LibraryResult<ImmutableList<MediaItem>>> {
        // Older browsers (Bluetooth, some cars) ask for everything at once; they get a long page.
        val pageSize = pageSize.coerceAtMost(1000)
        if (page < 0 || pageSize < 1 || page.toLong() * pageSize > UInt.MAX_VALUE.toLong()) {
            return Futures.immediateFailedFuture(IllegalArgumentException("Invalid library page"))
        }
        val offset = (page.toLong() * pageSize).toUInt()
        val size = pageSize.toUInt()
        return executor.submit<LibraryResult<ImmutableList<MediaItem>>> {
            val items: List<MediaItem> =
                when {
                    parentId == ROOT -> listOf(
                        folder(RECENT, "Recently added"),
                        folder(ALBUMS, "Albums"),
                        folder(PLAYLISTS, "Playlists"),
                        folder(FAVORITES, "Favorites"),
                    ).drop(offset.toLong().coerceAtMost(4).toInt()).take(pageSize)
                    parentId == RECENT -> core.home().added.drop(offset.toLong().coerceAtMost(20).toInt()).take(pageSize).map(::album)
                    parentId == ALBUMS -> core.albumsPage(offset, size).map(::album)
                    parentId == PLAYLISTS -> core.playlistsPage(offset, size).map { folder("playlist:${it.id}", it.name, null, it.artwork) }
                    parentId == FAVORITES -> songs(core.searchSongsPage("rating >= 4 order by title", offset, size), parentId)
                    parentId.startsWith("album:") -> songs(core.albumSongsPage(parentId.removePrefix("album:"), offset, size), parentId)
                    parentId.startsWith("playlist:") -> {
                        val id = parentId.removePrefix("playlist:")
                        // An account playlist whose songs wait: read now, as opening its page does.
                        if (offset == 0u && core.playlistSongsWaiting(id)) {
                            runCatching { core.readServerPlaylist(id) }
                        }
                        songs(core.playlistSongsPage(id, offset, size), parentId)
                    }
                    else -> emptyList()
                }
            LibraryResult.ofItemList(ImmutableList.copyOf(items), params)
        }
    }

    /** The car picked something: the songs it named are played by Needle. */
    override fun onAddMediaItems(
        mediaSession: MediaSession,
        controller: MediaSession.ControllerInfo,
        mediaItems: MutableList<MediaItem>,
    ): ListenableFuture<MutableList<MediaItem>> = executor.submit<MutableList<MediaItem>> {
        mediaItems.flatMap { item ->
            val query = item.requestMetadata.searchQuery
            if (query == null) listOf(item) else songs(core.searchSongsPage(query, 0u, 300u))
        }.toMutableList()
    }

    /**
     * The car picked one song in an album, a playlist, or Favorites: the whole list plays,
     * from that song, as tapping a song in Needle does. Anything else plays as it was named.
     */
    override fun onSetMediaItems(
        mediaSession: MediaSession,
        controller: MediaSession.ControllerInfo,
        mediaItems: MutableList<MediaItem>,
        startIndex: Int,
        startPositionMs: Long,
    ): ListenableFuture<MediaSession.MediaItemsWithStartPosition> = executor.submit<MediaSession.MediaItemsWithStartPosition> {
        val one = mediaItems.singleOrNull()?.mediaId
        val parent = one?.substringAfter(IN, "")?.ifBlank { null }
        val all = runCatching { parent?.let(::songsIn) }.getOrNull()
        val at = all?.indexOfFirst { it.id == songId(one!!) } ?: -1
        if (all != null && at >= 0) {
            // Only to be played: no covers looked up for thousands of songs.
            MediaSession.MediaItemsWithStartPosition(songs(all, parent, covers = false).toMutableList(), at, startPositionMs)
        } else {
            val items = mediaItems.flatMap { item ->
                val query = item.requestMetadata.searchQuery
                if (query == null) listOf(item) else songs(core.searchSongsPage(query, 0u, 300u))
            }
            MediaSession.MediaItemsWithStartPosition(items.toMutableList(), startIndex, startPositionMs)
        }
    }

    override fun onSearch(
        session: MediaLibraryService.MediaLibrarySession,
        browser: MediaSession.ControllerInfo,
        query: String,
        params: MediaLibraryService.LibraryParams?,
    ): ListenableFuture<LibraryResult<Void>> = executor.submit<LibraryResult<Void>> {
        val count = core.searchSongsCount(query).toInt()
        Handler(session.player.applicationLooper).post {
            session.notifySearchResultChanged(browser, query, count, params)
        }
        LibraryResult.ofVoid(params)
    }

    override fun onGetSearchResult(
        session: MediaLibraryService.MediaLibrarySession,
        browser: MediaSession.ControllerInfo,
        query: String,
        page: Int,
        pageSize: Int,
        params: MediaLibraryService.LibraryParams?,
    ): ListenableFuture<LibraryResult<ImmutableList<MediaItem>>> {
        val pageSize = pageSize.coerceAtMost(1000)
        if (page < 0 || pageSize < 1 || page.toLong() * pageSize > UInt.MAX_VALUE.toLong()) {
            return Futures.immediateFailedFuture(IllegalArgumentException("Invalid search page"))
        }
        return executor.submit<LibraryResult<ImmutableList<MediaItem>>> {
            val found = core.searchSongsPage(query, (page.toLong() * pageSize).toUInt(), pageSize.toUInt())
            LibraryResult.ofItemList(ImmutableList.copyOf(songs(found)), params)
        }
    }
}

/** The playing cover as a small picture, made once per cover. */
@Volatile private var coverBytes: Pair<String, ByteArray?>? = null

/** Covers are made here, never on the main thread: a big one takes a while on a TV box. */
private val coverMaker = java.util.concurrent.Executors.newSingleThreadExecutor()
private val coverWanted = java.util.concurrent.atomic.AtomicReference<String?>(null)

/** Told when a playing cover is made, so the song is handed to Android again with it. */
@Volatile var coverReady: (() -> Unit)? = null

/** The playing cover, small; `null` until it is made (the song is then sent again with it). */
private fun coverData(path: String?): ByteArray? {
    path ?: return null
    coverBytes?.let { (p, bytes) -> if (p == path) return bytes }
    if (coverWanted.getAndSet(path) != path) coverMaker.execute {
        if (coverWanted.get() != path) return@execute
        coverBytes = path to makeCover(path)
        coverReady?.invoke()
    }
    return null
}

/** About 512 pixels on its short side: enough for a lock screen, small to send to a watch. */
private fun makeCover(path: String): ByteArray? = runCatching {
    val bounds = android.graphics.BitmapFactory.Options().apply { inJustDecodeBounds = true }
    android.graphics.BitmapFactory.decodeFile(path, bounds)
    val short = minOf(bounds.outWidth, bounds.outHeight)
    var step = 1
    while (short / (step * 2) >= 512) step *= 2
    var bitmap = android.graphics.BitmapFactory.decodeFile(path, android.graphics.BitmapFactory.Options().apply { inSampleSize = step })
        ?.let { fyi.nnx.needle.ui.trimBars(it) } ?: return@runCatching null
    val side = minOf(bitmap.width, bitmap.height)
    if (side > 600) {
        val k = 512f / side
        bitmap = android.graphics.Bitmap.createScaledBitmap(bitmap, (bitmap.width * k).toInt(), (bitmap.height * k).toInt(), true)
    }
    java.io.ByteArrayOutputStream().also { bitmap.compress(android.graphics.Bitmap.CompressFormat.JPEG, 88, it) }.toByteArray()
}.getOrNull()

/**
 * A song for Android. The one playing carries its cover as a picture, so the lock screen and
 * the notification never have to open a file; songs up next carry none; songs in Android
 * Auto's lists name theirs, which it opens in the background.
 */
fun songItem(song: Song, id: String, queued: Boolean = false, playing: Boolean = false): MediaItem {
    val metadata = MediaMetadata.Builder()
        // A music video of a song shows its song's title.
        .setTitle(song.shownTitle.ifEmpty { song.title })
        .setArtist(song.artist)
        .setAlbumTitle(song.album)
        .apply {
            val art = song.shownCover
            // The computer's covers come over the home network; Android fetches those itself.
            if (art != null && art.startsWith("http")) {
                if (playing || !queued) setArtworkUri(Uri.parse(art))
                return@apply
            }
            val data = if (playing) coverData(art) else null
            if (data != null) setArtworkData(data, MediaMetadata.PICTURE_TYPE_FRONT_COVER)
            else if (!queued) setArtworkUri(ArtworkProvider.uri(art))
        }
        .setIsBrowsable(false)
        .setIsPlayable(true)
        .build()
    return MediaItem.Builder().setMediaId(id).setMediaMetadata(metadata).build()
}

/**
 * On the player looper, pass the local read made during invalidateState to the buttons.
 * The computer's state never supplies the buttons. Media3 can also skip getState during
 * a pending command. In either case the buttons still get their own fresh local read.
 */
internal class NotificationTick(private val readLocal: () -> Playback) {
    companion object {
        fun interval(state: Playback?, backgroundIdle: Boolean, remote: Boolean): Long =
            if (backgroundIdle && !remote && state != null && !state.playing && !state.loading &&
                !state.networkOutput && state.switchState == "none") 2000L else 500L
    }

    private var collecting = false
    private var local: Playback? = null

    fun localPlayback(): Playback = readLocal().also { if (collecting) local = it }

    inline fun refresh(invalidate: () -> Unit): Playback? {
        collecting = true
        try {
            invalidate()
            return local ?: runCatching(readLocal).getOrNull()
        } finally {
            collecting = false
            local = null
        }
    }
}

/**
 * Android's view of Needle's player: the song playing and the songs up next. While the phone
 * shows the computer's player (see [NeedleApp.remoteShown]), that is what Android shows, and
 * its buttons work the computer.
 */
@UnstableApi
private class NeedlePlayer(
    looper: Looper,
    private val core: Needle,
    private val onTick: (Playback?) -> Unit,
) : SimpleBasePlayer(looper) {
    private val handler = Handler(looper)
    private val notification = NotificationTick(core::playback)

    private val tick = object : Runnable {
        override fun run() {
            val readAt = android.os.SystemClock.uptimeMillis()
            val local = notification.refresh { invalidateState() }
            NeedleApp.instance.notificationRead(local, readAt)
            onTick(local)
            handler.postDelayed(this, NotificationTick.interval(local, NeedleApp.instance.backgroundIdle, onComputer()))
        }
    }

    init {
        handler.post(tick)
        // A playing cover made: the song is made again with it, and Android told.
        coverReady = { handler.post { playlistKey = null; invalidateState() } }
    }

    private var playlist: List<MediaItemData> = emptyList()
    private var playlistKey: Pair<String, ULong>? = null

    /** The last state with a song, and when it was made. */
    private var lastSong: State? = null
    private var lastSongAt = 0L

    private fun onComputer() = NeedleApp.instance.remoteShown.value

    private fun playback(): Playback {
        val pc = NeedleApp.instance.remote.value
        return if (onComputer() && pc?.current != null) fyi.nnx.needle.ui.Live.shape(pc).asPlayback()
        else notification.localPlayback()
    }

    private val commands = Player.Commands.Builder().addAll(
        COMMAND_PLAY_PAUSE,
        COMMAND_SEEK_TO_NEXT,
        COMMAND_SEEK_TO_NEXT_MEDIA_ITEM,
        COMMAND_SEEK_TO_PREVIOUS,
        COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM,
        COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM,
        COMMAND_GET_CURRENT_MEDIA_ITEM,
        COMMAND_GET_TIMELINE,
        COMMAND_GET_METADATA,
        COMMAND_SET_MEDIA_ITEM,
        COMMAND_CHANGE_MEDIA_ITEMS,
        COMMAND_PREPARE,
    ).build()

    override fun getState(): State {
        val playback = playback()
        // A change of sound settings closes and reopens the sound for a moment, with no song
        // in between. Android would take the notification away in that moment and might then
        // stop Needle in the background, so the song is kept on show through short gaps.
        if (playback.current == null) {
            val kept = lastSong
            if (kept != null && android.os.SystemClock.uptimeMillis() - lastSongAt < 3000) return kept
        }
        val state = State.Builder()
            .setAvailableCommands(commands)
            .setPlayWhenReady(playback.playing, PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST)
            // Android offers Next on the last song only when the list repeats: as Needle's does.
            .setRepeatMode(
                when (playback.repeat) {
                    fyi.nnx.needle.core.RepeatMode.ALL -> REPEAT_MODE_ALL
                    fyi.nnx.needle.core.RepeatMode.ONE -> REPEAT_MODE_ONE
                    else -> REPEAT_MODE_OFF
                },
            )
        val current = playback.current ?: return state.setPlaybackState(STATE_IDLE).build()
        // The song playing, then a few up next, so Android offers Next. Made again only when
        // the song or the queue changes: the same list each tick tells Android nothing new,
        // where a fresh one would make it redraw the notification and its cover every time.
        val key = playlistKey
        val items = if (key != null && key.first == current.id && key.second == playback.queueVersion) playlist else {
            (listOf(current) + fyi.nnx.needle.ui.Controls.upNextFirst(10)).mapIndexed { i, song ->
                MediaItemData.Builder("$i:${song.id}")
                    .setMediaItem(songItem(song, "$i:${song.id}", queued = true, playing = i == 0))
                    // An unknown length is told as unknown: no time and no knob, never 0:00.
                    .setDurationUs(if (song.duration > 0) (song.duration * 1_000_000).toLong() else androidx.media3.common.C.TIME_UNSET)
                    .build()
            }.also { playlist = it; playlistKey = current.id to playback.queueVersion }
        }
        // Android reads "repeat one" as "no repeat" for Next, so with nothing up next it would
        // offer none; Needle's Next plays the song again then, as a repeating list of one does.
        if (playback.repeat == fyi.nnx.needle.core.RepeatMode.ONE && items.size == 1) state.setRepeatMode(REPEAT_MODE_ALL)
        return state
            .setPlaylist(items)
            .setCurrentMediaItemIndex(0)
            .setContentPositionMs((playback.position * 1000).toLong())
            .setPlaybackState(if (playback.loading) STATE_BUFFERING else STATE_READY)
            .build()
            .also { lastSong = it; lastSongAt = android.os.SystemClock.uptimeMillis() }
    }

    /** When songs were last handed to the core to play (see [handleSetPlayWhenReady]). */
    private var startedAt = 0L

    override fun handleSetPlayWhenReady(playWhenReady: Boolean): ListenableFuture<*> {
        // Android Auto and the Assistant set songs and then say play. The core plays them a
        // moment later, so "not playing yet" would be toggled into a pause; just after a start,
        // play is already on its way.
        if (playWhenReady && android.os.SystemClock.uptimeMillis() - startedAt < 3000) return Futures.immediateVoidFuture()
        if (playWhenReady != playback().playing) fyi.nnx.needle.ui.Controls.toggle()
        return afterCore()
    }

    /**
     * Done a moment after a command: the core takes it on its own thread, and Media3 reads the
     * state again when this is done, so the notification, a car, or a watch shows the press at
     * once rather than at the next tick.
     */
    private fun afterCore(): ListenableFuture<*> {
        val done = com.google.common.util.concurrent.SettableFuture.create<Any?>()
        handler.postDelayed({ done.set(null) }, 150)
        // The app's own view of the player follows at once too (audio focus, the widgets).
        NeedleApp.instance.wake()
        return done
    }

    /** Songs chosen in Android Auto (or another browser): Needle plays them. */
    override fun handleSetMediaItems(mediaItems: MutableList<MediaItem>, startIndex: Int, startPositionMs: Long): ListenableFuture<*> {
        val ids = mediaItems.mapNotNull { songId(it.mediaId) }
        if (ids.isNotEmpty()) {
            // A library that cannot answer says so in the app; it does not close Needle.
            runCatching { core.play(ids, startIndex.coerceAtLeast(0).toUInt()) }
                .onSuccess { fyi.nnx.needle.ui.startedFrom.value = null }
                .onFailure { fyi.nnx.needle.ui.showMessage(it.message ?: "Could not play these songs") }
            startedAt = android.os.SystemClock.uptimeMillis()
            if (startPositionMs > 0) core.seek(startPositionMs / 1000.0)
        }
        return afterCore()
    }

    // Changing the list is offered so songs can be set (above); the rest must not throw, as
    // Media3's own versions do, or a car's queue button would close Needle. Added songs go up
    // next; removing and moving the songs Android shows is not Needle's way, so it does nothing.
    override fun handleAddMediaItems(index: Int, mediaItems: MutableList<MediaItem>): ListenableFuture<*> {
        val ids = mediaItems.mapNotNull { songId(it.mediaId) }
        if (ids.isNotEmpty()) runCatching { core.enqueue(ids) }.onFailure { fyi.nnx.needle.ui.showMessage(it.message ?: "Could not add these songs") }
        return Futures.immediateVoidFuture()
    }

    override fun handleRemoveMediaItems(fromIndex: Int, toIndex: Int): ListenableFuture<*> = Futures.immediateVoidFuture()

    override fun handleMoveMediaItems(fromIndex: Int, toIndex: Int, newIndex: Int): ListenableFuture<*> = Futures.immediateVoidFuture()

    override fun handlePrepare(): ListenableFuture<*> = Futures.immediateVoidFuture()

    override fun handleSeek(mediaItemIndex: Int, positionMs: Long, seekCommand: Int): ListenableFuture<*> {
        when (seekCommand) {
            COMMAND_SEEK_TO_NEXT, COMMAND_SEEK_TO_NEXT_MEDIA_ITEM -> fyi.nnx.needle.ui.Controls.next()
            COMMAND_SEEK_TO_PREVIOUS, COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM -> fyi.nnx.needle.ui.Controls.previous()
            else -> fyi.nnx.needle.ui.Controls.seek(positionMs / 1000.0)
        }
        return afterCore()
    }

    override fun handleRelease(): ListenableFuture<*> {
        handler.removeCallbacks(tick)
        coverReady = null
        return Futures.immediateVoidFuture()
    }
}
