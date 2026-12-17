package fyi.nnx.needle.debug

import android.app.Application
import android.os.Handler
import android.os.Looper
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.applemusic.AppleMusicHost
import fyi.nnx.needle.applemusic.AppleMusicToken
import fyi.nnx.needle.applemusic.TokenAnswer
import fyi.nnx.needle.core.AppleMusicStatus
import fyi.nnx.needle.core.AppleMusicTokens
import fyi.nnx.needle.core.CatalogueAlbum
import fyi.nnx.needle.core.CatalogueAlbumPage
import fyi.nnx.needle.core.CatalogueArtist
import fyi.nnx.needle.core.CatalogueArtistPage
import fyi.nnx.needle.core.CatalogueGroup
import fyi.nnx.needle.core.CataloguePlaylist
import fyi.nnx.needle.core.CataloguePlaylistPage
import fyi.nnx.needle.core.CatalogueShelf
import fyi.nnx.needle.core.CatalogueSong
import fyi.nnx.needle.core.CatalogueSource
import fyi.nnx.needle.core.OutsideCan
import fyi.nnx.needle.core.OutsidePlayerHost
import fyi.nnx.needle.core.SongSource
import fyi.nnx.needle.ui.CatalogueApi
import fyi.nnx.needle.ui.CoreCatalogue
import fyi.nnx.needle.ui.Sources
import java.io.File

/**
 * Debug builds only (src/debug): a made-up Apple Music for pictures and tests of a test copy,
 * with no account, no pass and no request to Apple. Turned on by a file in the app's own folder
 * (`files/demo-sources`, written with `adb shell run-as`):
 * - `signed-in`: signed in, with a made-up library, home shelves, catalogue, and a silent
 *   player that only pretends to play (its volume "not applied", so Needle's volume rests);
 * - `signed-out`: Apple Music here, not signed in (Search and Home ask it nothing);
 * - `not-set-up`: the token service has no key;
 * - `no-network`: the token service cannot be reached.
 * Add `stream-only` after `signed-in` to skip seeding library rows.
 * A second line `rows` also adds made-up library rows from a music server, so lists show marks
 * of three sources. Covers come from the made-up test site on this PC (adb reverse tcp:8765 tcp:8765).
 * A release build has none of this.
 */
object DemoSources {
    private const val BASE = "http://127.0.0.1:8765"
    private const val AM = "apple-music"

    @JvmStatic
    fun install(app: Application) {
        // A short live check of a video's picture, when asked for (VideoTest).
        VideoTest.maybe(app)
        LyricsTest.maybe(app)
        // A web sign-in's pages from this PC, for a made-up plugin (WebSignInTest).
        WebSignInTest.maybe(app)
        // A fake LRCLIB for the lyrics checks (DESIGN part 14): its address in the file
        // `test-lyrics`. Only a core built with the `test-hooks` feature takes it; any other
        // refuses with a plain line, which the log shows.
        File(app.filesDir, "test-lyrics").takeIf { it.isFile }?.readText()?.trim()?.takeIf { it.isNotEmpty() }?.let { base ->
            val said = runCatching { NeedleApp.instance.core.setTestLyricsServer(base) }
            android.util.Log.i("NeedleVideo", "test lyrics server $base: " + (said.exceptionOrNull()?.message ?: "set"))
        }
        val lines = File(app.filesDir, "demo-sources").takeIf { it.isFile }?.readLines()?.map { it.trim() } ?: return
        val mode = lines.firstOrNull() ?: return
        val core = NeedleApp.instance.core
        when (mode) {
            "not-set-up", "no-network" -> {
                AppleMusicToken.ask = { if (mode == "not-set-up") TokenAnswer.NotSetUp else TokenAnswer.NoNetwork }
                // Asked once, as a sign-in would, so the row says why.
                AppleMusicToken.gate.signingIn = true
                AppleMusicToken.developerToken(false)
                AppleMusicToken.gate.signingIn = false
                return
            }
            "signed-in", "signed-out" -> Unit
            else -> return
        }
        val signedIn = mode == "signed-in"
        val player = SilentPlayer(core)
        AppleMusicHost.stand = player
        // The core's Apple Music source, with no pass at all: it can never ask Apple.
        runCatching { core.appleMusicStart(object : AppleMusicTokens { override fun developerToken(refused: Boolean): String? = null }) }
        runCatching { core.registerOutsidePlayer(AM, player) }
        val api = DemoApi(signedIn)
        Sources.api = api
        Sources.appleSignedIn.value = signedIn
        AppleMusicToken.gate.signedIn = false
        if (signedIn && "stream-only" !in lines) {
            // The library: two songs of "Paper Comets" (so the album is partly added) and one
            // of "Night Bus", as a sync of the listener's Apple Music library would bring.
            val rows = listOf(api.songs[0], api.songs[2], api.songs[5])
            runCatching { core.catalogueAddToLibrary(rows) }.getOrNull()?.forEachIndexed { i, id -> api.library[rows[i].key] = id }
        }
        if ("rows" in lines) {
            val server = SongSource("subsonic", "Navidrome", null, "server")
            val serverSongs = listOf(
                cat(server, "n1", "Quiet Street", "Ossia Park", "Lamplight", 1, 2, 201.0),
                cat(server, "n2", "Fold of Light", "Ossia Park", "Lamplight", 2, 2, 233.0),
            )
            runCatching { core.catalogueAddToLibrary(serverSongs) }
        }
        NeedleApp.instance.libraryChanged()
    }

    internal fun cover(n: Int) = "$BASE/c$n.png"

    internal fun cat(source: SongSource, id: String, title: String, artist: String, album: String, n: Int, track: Long, len: Double, albumId: String = "", artistId: String = "") =
        CatalogueSong(
            key = "${source.id}:$id", source = source, id = id, title = title, artist = artist, artistId = artistId,
            album = album, albumId = albumId, duration = len, cover = cover(n), year = 2025, track = track, disc = 1,
            format = "", explicit = false, libraryId = null,
        )
}

/** Made-up Apple Music answers; every other source is the core's own. */
private class DemoApi(private val signedIn: Boolean) : CatalogueApi {
    private val am = SongSource("apple-music", "Apple Music", null, "built_in")
    val library = java.util.concurrent.ConcurrentHashMap<String, String>()

    private fun s(id: String, title: String, artist: String, album: String, albumId: String, artistId: String, n: Int, track: Long, len: Double, playable: Boolean = true) =
        DemoSources.cat(am, id, title, artist, album, n, track, len, albumId, artistId).copy(webUrl = "https://music.apple.com/us/song/$id", playable = playable)

    val songs = listOf(
        s("1001", "Open Window", "Nora Vale", "Paper Comets", "901", "801", 1, 1, 203.0),
        s("1002", "Copper Wire", "Nora Vale", "Paper Comets", "901", "801", 1, 2, 188.0),
        s("1003", "Late Ferry", "Nora Vale", "Paper Comets", "901", "801", 1, 3, 241.0),
        s("1004", "Small Hours", "Nora Vale", "Paper Comets", "901", "801", 1, 4, 0.0),
        s("1005", "Coming Soon", "Nora Vale", "Paper Comets", "901", "801", 1, 5, 0.0, playable = false),
        s("1006", "Night Bus", "Nora Vale", "Night Bus", "902", "801", 2, 1, 196.0),
        s("1007", "Harbour Static", "Juno Reyes", "Harbour Static", "903", "802", 5, 1, 230.0),
        s("1008", "Paper Moon Radio", "Juno Reyes", "Harbour Static", "903", "802", 5, 2, 214.0),
    )
    private fun withLibrary(list: List<CatalogueSong>) = list.map { it.copy(libraryId = library[it.key]) }

    private val albums = listOf(
        CatalogueAlbum("apple-music:901", am, "901", "Paper Comets", "Nora Vale", "801", DemoSources.cover(1), 2025, 5, "https://music.apple.com/us/album/901", "album"),
        CatalogueAlbum("apple-music:902", am, "902", "Night Bus", "Nora Vale", "801", DemoSources.cover(2), 2024, 1, "", "single"),
        CatalogueAlbum("apple-music:903", am, "903", "Harbour Static", "Juno Reyes", "802", DemoSources.cover(5), 2023, 2, "", "ep"),
        CatalogueAlbum("apple-music:904", am, "904", "City Lanterns", "Various Artists", "", DemoSources.cover(9), 2022, 12, "", "compilation"),
        // An album whose page fails, for the error sentence.
        CatalogueAlbum("apple-music:905", am, "905", "Fog Signals", "Juno Reyes", "802", DemoSources.cover(8), 2021, 9, "", "album"),
    )
    private val artists = listOf(
        CatalogueArtist("apple-music:801", am, "801", "Nora Vale", DemoSources.cover(4), "https://music.apple.com/us/artist/801"),
        CatalogueArtist("apple-music:802", am, "802", "Juno Reyes", DemoSources.cover(12), ""),
    )
    private val playlists = listOf(
        CataloguePlaylist("apple-music:pl.1", am, "pl.1", "Paper and Light", "Apple Music", DemoSources.cover(11), 6, "https://music.apple.com/us/playlist/pl.1"),
        CataloguePlaylist("apple-music:pl.2", am, "pl.2", "Late Night Drive", "Apple Music", DemoSources.cover(7), 4, ""),
    )
    private val amSource = CatalogueSource(
        id = "apple-music", name = "Apple Music", streamOnly = true, signIn = "web_page", canSearch = true, canAlbum = true,
        canArtist = true, canPlaylist = true, canHome = true, canRadio = false, canSong = true, canLibrary = true,
        builtIn = true, source = am,
    )

    override fun sources(): List<CatalogueSource> = CoreCatalogue.sources().filter { it.id != "apple-music" } + amSource

    override fun search(query: String): List<CatalogueGroup> =
        sources().filter { it.canSearch }.mapNotNull { runCatching { searchSource(it.id, query) }.getOrNull() }

    override fun searchSource(source: String, query: String): CatalogueGroup {
        if (source != "apple-music") return CoreCatalogue.searchSource(source, query)
        // A little slower than the plugin, so a placeholder shows and the answers come one at a time.
        Thread.sleep(2500)
        val words = query.lowercase().split(' ').filter { it.isNotBlank() }
        fun hit(text: String) = words.any { text.lowercase().contains(it) }
        return CatalogueGroup(
            amSource,
            withLibrary(songs.filter { hit(it.title + " " + it.artist + " " + it.album) }),
            albums.filter { hit(it.title + " " + it.artist) },
            artists.filter { hit(it.name) },
            playlists.filter { hit(it.title) },
            false, null,
        )
    }

    override fun queue(songs: List<CatalogueSong>, next: Boolean) = CoreCatalogue.queue(songs, next)

    override fun song(source: String, id: String): CatalogueSong =
        if (source != "apple-music") CoreCatalogue.song(source, id) else songs.first { it.id == id }

    override fun album(source: String, id: String): CatalogueAlbumPage {
        if (source != "apple-music") return CoreCatalogue.album(source, id)
        Thread.sleep(2000)
        if (id == "905") throw IllegalStateException("Apple Music could not reach its server.")
        val album = albums.firstOrNull { it.id == id } ?: throw IllegalStateException("Apple Music did not find this album.")
        return CatalogueAlbumPage(album, withLibrary(songs.filter { it.albumId == id }))
    }

    override fun artist(source: String, id: String): CatalogueArtistPage {
        if (source != "apple-music") return CoreCatalogue.artist(source, id)
        Thread.sleep(2000)
        val artist = artists.firstOrNull { it.id == id } ?: throw IllegalStateException("Apple Music did not find this artist.")
        val own = albums.filter { a -> a.artistId == id }
        return CatalogueArtistPage(
            artist = artist,
            songs = withLibrary(songs.filter { it.artistId == id }),
            albums = own.filter { it.release == "album" },
            singles = own.filter { it.release != "album" },
            related = emptyList(),
            appearsOn = if (id == "801") listOf(albums[3]) else emptyList(),
        )
    }

    override fun artistSongs(source: String, id: String) =
        if (source != "apple-music") CoreCatalogue.artistSongs(source, id) else withLibrary(songs.filter { it.artistId == id })

    override fun playlist(source: String, id: String, page: UInt): CataloguePlaylistPage {
        if (source != "apple-music") return CoreCatalogue.playlist(source, id, page)
        Thread.sleep(2000)
        val p = playlists.firstOrNull { it.id == id } ?: throw IllegalStateException("Apple Music did not find this playlist.")
        return CataloguePlaylistPage(p, withLibrary(songs.take(p.count.toInt())), false)
    }

    override fun home(source: String): List<CatalogueShelf> {
        if (source != "apple-music") return CoreCatalogue.home(source)
        if (!signedIn) throw IllegalStateException("Sign in to Apple Music.")
        return listOf(
            CatalogueShelf("Recently played", withLibrary(songs.take(4)), emptyList(), emptyList(), emptyList()),
            CatalogueShelf("Made for you", emptyList(), albums.take(3), emptyList(), playlists),
        )
    }

    override fun radio(source: String, kind: String, id: String) =
        if (source != "apple-music") CoreCatalogue.radio(source, kind, id) else throw IllegalStateException("Apple Music has no radio in Needle.")

    override fun addToLibrary(songs: List<CatalogueSong>): List<String> =
        CoreCatalogue.addToLibrary(songs).also { ids -> ids.forEachIndexed { i, id -> library[songs[i].key] = id } }

    override fun play(songs: List<CatalogueSong>, start: Int) = CoreCatalogue.play(songs, start)

    override fun appleStatus() = AppleMusicStatus(
        started = true,
        signedIn = signedIn,
        storefront = "us",
        songs = library.size.toUInt(),
        lastSync = if (signedIn) System.currentTimeMillis() / 1000 - 300 else null,
        syncing = false,
        error = null,
        hasPlayer = true,
        mark = "apple-music",
    )
}

/**
 * A silent stand-in for Apple Music's player: it only pretends to play (its clock moves, no
 * sound is made), and it says it cannot set its own volume, as a player whose page reports
 * `volumeApplied: false` would.
 */
private class SilentPlayer(private val core: fyi.nnx.needle.core.Needle) : OutsidePlayerHost {
    private val main = Handler(Looper.getMainLooper())
    private var id: String? = null
    private var position = 0.0
    private var playing = false
    private val length = 200.0

    private val tick = object : Runnable {
        override fun run() {
            val now = id ?: return
            if (!playing) return
            position += 0.25
            if (position >= length) {
                playing = false
                core.outsidePlayerState("apple-music", now, "ended", null, null)
                return
            }
            core.outsidePlayerTime("apple-music", position, length)
            main.postDelayed(this, 250)
        }
    }

    override fun load(id: String, kind: String, startAt: Double) = main.post {
        main.removeCallbacks(tick)
        this.id = id
        position = startAt.coerceAtLeast(0.0)
        playing = false
        core.outsidePlayerState("apple-music", id, "loading", null, null)
        main.postDelayed({ if (this.id == id) core.outsidePlayerState("apple-music", id, "paused", null, null) }, 300)
    }.let {}

    override fun play() = main.post {
        val now = id ?: return@post
        playing = true
        core.outsidePlayerState("apple-music", now, "playing", null, null)
        main.removeCallbacks(tick)
        main.postDelayed(tick, 250)
    }.let {}

    override fun pause() = main.post {
        val now = id ?: return@post
        playing = false
        main.removeCallbacks(tick)
        core.outsidePlayerState("apple-music", now, "paused", null, null)
    }.let {}

    override fun seek(seconds: Double) = main.post { position = seconds.coerceIn(0.0, length) }.let {}

    override fun setVolume(volume: Float) {}

    override fun setRate(rate: Float) {}

    override fun stop() = main.post {
        main.removeCallbacks(tick)
        id = null
        playing = false
    }.let {}

    override fun can() = OutsideCan(seek = true, exactTime = true, rate = false, pitch = false, volume = false)
}
