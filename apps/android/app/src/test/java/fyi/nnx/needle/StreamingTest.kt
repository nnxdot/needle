package fyi.nnx.needle

import fyi.nnx.needle.ui.SourceIndex
import fyi.nnx.needle.ui.verifiedAlbumTracks
import fyi.nnx.needle.m3e.pages.isAlbumRun
import fyi.nnx.needle.ui.loadSourceHomes
import fyi.nnx.needle.ui.hasAny
import kotlinx.coroutines.runBlocking
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import fyi.nnx.needle.applemusic.AppleMusicToken
import fyi.nnx.needle.applemusic.TokenAnswer
import fyi.nnx.needle.applemusic.TokenCache
import fyi.nnx.needle.applemusic.TokenState
import fyi.nnx.needle.core.CatalogueGroup
import fyi.nnx.needle.core.CatalogueShelf
import fyi.nnx.needle.core.CataloguePlaylist
import fyi.nnx.needle.core.CataloguePlaylistPage
import fyi.nnx.needle.core.CataloguePlaylistRow
import fyi.nnx.needle.core.CatalogueVideo
import fyi.nnx.needle.core.CatalogueSong
import fyi.nnx.needle.core.CatalogueSource
import fyi.nnx.needle.core.SongAbilities
import fyi.nnx.needle.core.SongSource
import fyi.nnx.needle.ui.SourceAnswers
import fyi.nnx.needle.ui.asSong
import fyi.nnx.needle.ui.shownCover
import fyi.nnx.needle.ui.songsAndLength
import fyi.nnx.needle.ui.folderAddedLine
import fyi.nnx.needle.ui.folderName
import fyi.nnx.needle.ui.WebSignIns
import fyi.nnx.needle.ui.hasCookie
import fyi.nnx.needle.ui.upNextLine
import fyi.nnx.needle.ui.isSyncingLine
import fyi.nnx.needle.ui.syncSummary
import fyi.nnx.needle.ui.items
import fyi.nnx.needle.ui.playlistItemsLine
import fyi.nnx.needle.ui.restLineFor
import fyi.nnx.needle.ui.asRow
import fyi.nnx.needle.ui.SourceHomeKeep
import fyi.nnx.needle.ui.SourceTrouble
import fyi.nnx.needle.ui.homeTroubleLine
import fyi.nnx.needle.ui.isRestError
import fyi.nnx.needle.ui.shownText
import fyi.nnx.needle.ui.registrableDomain
import fyi.nnx.needle.ui.trustedNewWindow
import fyi.nnx.needle.ui.nextToDone
import fyi.nnx.needle.ui.pageValuesScript
import fyi.nnx.needle.ui.parsePageValues
import fyi.nnx.needle.ui.usablePageValues
import fyi.nnx.needle.ui.signInLine
import fyi.nnx.needle.ui.Sources
import fyi.nnx.needle.ui.Tool
import fyi.nnx.needle.ui.fileRows
import fyi.nnx.needle.ui.playableFrom
import fyi.nnx.needle.ui.plainSourceError
import fyi.nnx.needle.ui.restLine
import fyi.nnx.needle.ui.rests
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Streaming in the Android app (PHONES.md): what the app decides, with no device and no network. */
class StreamingTest {
    private val am = SongSource("apple-music", "Apple Music", null, "built_in")
    private val lantern = SongSource("lantern", "Lantern", "M3 2l10 6-10 6z", "catalogue")

    private fun source(s: SongSource, builtIn: Boolean) = CatalogueSource(
        id = s.id, name = s.name, streamOnly = true, signIn = if (builtIn) "web_page" else "none",
        canSearch = true, canAlbum = true, canArtist = true, canPlaylist = true, canHome = true,
        canRadio = false, canSong = true, canLibrary = builtIn, builtIn = builtIn, source = s,
    )

    private fun group(s: CatalogueSource, vararg titles: String) = CatalogueGroup(
        s,
        titles.map { song(s.source, it) },
        emptyList(), emptyList(), emptyList(), false, null,
    )

    private fun song(s: SongSource, title: String, playable: Boolean = true, duration: Double = 100.0) = CatalogueSong(
        key = "${s.id}:$title", source = s, id = title, title = title, artist = "A", artistId = "", album = "B", albumId = "",
        duration = duration, cover = "", year = 0, track = 0, disc = 0, format = "", explicit = false, libraryId = null,
        playable = playable,
    )

    @Test fun namesakeReleaseCannotReplaceLibrarySongs() {
        val original = song(lantern, "original").copy(albumId = "album", libraryId = "saved")
        val saved = original.asSong()
        val tribute = song(lantern, "tribute").copy(albumId = "tribute-album")
        assertNull(verifiedAlbumTracks(lantern.id, listOf(saved), "tribute-album", listOf(tribute)))
        assertNull(verifiedAlbumTracks(lantern.id, listOf(saved.copy(sourceAlbumId = "")), "album", listOf(tribute)))
        assertNull(verifiedAlbumTracks(lantern.id, listOf(saved), "album", listOf(original.copy(source = am))))
        val page = listOf(original.copy(libraryId = null), song(lantern, "another"))
        assertEquals(listOf("saved", null), verifiedAlbumTracks(lantern.id, listOf(saved), "album", page)?.map { it.libraryId })
        assertNull(verifiedAlbumTracks(lantern.id, listOf(saved, song(lantern, "missing").asSong()), "album", page))
    }

    // ---- No request to Apple and no pass asked when not signed in

    @Test
    fun notSignedInAsksAppleNothingAndAsksForNoPass() {
        var asked = 0
        AppleMusicToken.ask = { asked++; TokenAnswer.Token("made-up", Long.MAX_VALUE) }
        try {
            AppleMusicToken.gate.signedIn = false
            AppleMusicToken.gate.signingIn = false
            // The core's Apple Music client sends nothing without a pass: the provider gives none.
            assertNull(AppleMusicToken.developerToken(false))
            assertNull(AppleMusicToken.developerToken(true))
            assertEquals("the token service was not asked", 0, asked)
        } finally {
            AppleMusicToken.ask = null
        }
        // Search and Home do not ask Apple Music at all while not signed in; plugins they do.
        val apple = source(am, builtIn = true)
        val plugin = source(lantern, builtIn = false)
        assertFalse(Sources.mayAsk(apple, appleSignedIn = false))
        assertTrue(Sources.mayAsk(plugin, appleSignedIn = false))
        assertTrue(Sources.mayAsk(apple, appleSignedIn = true))
        Sources.appleSignedIn.value = false
        assertEquals(listOf("lantern"), Sources.searching(listOf(apple, plugin)).map { it.id })
        Sources.appleSignedIn.value = true
        assertEquals(listOf("apple-music", "lantern"), Sources.searching(listOf(apple, plugin)).map { it.id })
        Sources.appleSignedIn.value = false
    }

    @Test
    fun thePassIsKeptRenewedAndAskedAtMostOnceAMinute() {
        val cache = TokenCache()
        assertEquals("a", cache.get(false, 0, 0) { TokenAnswer.Token("a", 6 * 3600) })
        // Plenty left: not asked again.
        assertEquals("a", cache.get(false, 3600, 3_600_000) { TokenAnswer.Token("b", 0) })
        assertEquals(1, cache.asks)
        // Under 30 minutes left: asked again.
        val late = 6 * 3600L - 20 * 60
        assertEquals("c", cache.get(false, late, late * 1000) { TokenAnswer.Token("c", late + 6 * 3600) })
        // Refused by Apple: dropped, but the service is not asked twice in one minute.
        assertNull(cache.get(true, late + 10, late * 1000 + 10_000) { TokenAnswer.Token("d", late + 9999) })
        assertEquals(2, cache.asks)
        assertEquals("e", cache.get(true, late + 61, late * 1000 + 61_000) { TokenAnswer.Token("e", late + 7 * 3600) })
        assertEquals(3, cache.asks)
    }

    @Test
    fun theServiceAnswersAreReadPlainly() {
        val cache = TokenCache()
        assertNull(cache.get(false, 0, 0) { TokenAnswer.NotSetUp })
        assertEquals(TokenState.NotSetUp, cache.state)
        val offline = TokenCache()
        assertNull(offline.get(false, 0, 0) { TokenAnswer.NoNetwork })
        assertEquals(TokenState.NoNetwork, offline.state)
        // A pass near its end still works while the service cannot be reached.
        val near = TokenCache()
        near.get(false, 0, 0) { TokenAnswer.Token("a", 1000) }
        assertEquals("a", near.get(false, 900, 120_000) { TokenAnswer.NoNetwork })
        assertTrue(AppleMusicToken.readAnswer("""{"token":"x","expires":12}""") is TokenAnswer.Token)
        assertTrue(AppleMusicToken.readAnswer("""{"nope":1}""") is TokenAnswer.Failed)
        // The pass never shows in a printed answer.
        assertFalse(TokenAnswer.Token("secret-pass", 1).toString().contains("secret-pass"))
    }

    // ---- Search: each source on its own; an answer for an older text is dropped

    @Test
    fun backRestoresAppleResultsAndExpandedPartsAndResumesOnlyMissingSources() {
        val session = fyi.nnx.needle.ui.SearchSession()
        val apple = source(am, true)
        val slow = source(lantern, false)
        val accounts = listOf(apple.id to 1uL, slow.id to 0uL)
        val first = session.select("Sky", accounts, true)
        first.arrive(first.begin(listOf(apple, slow), 0), group(apple, "Sky"))
        session.ui.expanded.add("apple-music/songs")
        val back = session.select("Sky", accounts, true)
        back.begin(listOf(apple, slow), 100, resume = true)
        assertEquals("Sky", back.shown.single().songs.single().title)
        assertEquals(listOf(slow), back.waiting)
        assertEquals(listOf("apple-music/songs"), session.ui.expanded.toList())
        assertTrue(session.select("Sky", accounts, false).shown.isEmpty())
        assertTrue(session.ui.expanded.isEmpty())
        assertFalse(session.select("New", accounts, true) === first)
        assertFalse(session.select("Sky", listOf(apple.id to 2uL), true) === first)
    }

    @Test
    fun customTidyNamesRequireSafeRelativeFoldersAndKnownTags() {
        fun valid(value: String) = fyi.nnx.needle.m3e.settings.validTidyPattern(value)
        assertTrue(valid("{album_artist}/{year} {album}/{disc-}{track} {title}"))
        for (pattern in listOf("/bad/{title}", "../{title}", "{missing}/{title}", "{title}/", "{artist}")) {
            assertFalse(valid(pattern))
        }
    }

    @Test
    fun aLateSearchAnswerForAnOlderTextIsDropped() {
        val apple = source(am, builtIn = true)
        val plugin = source(lantern, builtIn = false)
        val answers = SourceAnswers()
        val older = answers.begin(listOf(apple, plugin), now = 0)
        val newer = answers.begin(listOf(apple, plugin), now = 100)
        // Apple's answer for the older text comes late: never shown.
        assertFalse(answers.arrive(older, group(apple, "Old")))
        assertTrue(answers.shown.isEmpty())
        assertEquals(2, answers.waiting.size)
        // The newer text's answers come one at a time; the first stays where it is.
        assertTrue(answers.arrive(newer, group(plugin, "New 1")))
        assertTrue(answers.arrive(newer, group(apple, "New 2")))
        assertEquals(listOf("lantern", "apple-music"), answers.shown.map { it.source.id })
        // The next text: what is shown stays in its place until each answers again.
        val next = answers.begin(listOf(apple, plugin), now = 200)
        assertTrue(answers.arrive(next, group(apple, "Next")))
        assertEquals(listOf("lantern", "apple-music"), answers.shown.map { it.source.id })
        assertEquals("Next", answers.shown[1].songs.single().title)
        assertFalse(answers.arrive(newer, group(plugin, "Too late")))
        assertEquals("New 1", answers.shown[0].songs.single().title)
    }

    @Test
    fun placeholdersShowOnlyAfter300Ms() {
        val answers = SourceAnswers()
        answers.begin(listOf(source(lantern, builtIn = false)), now = 1000)
        assertTrue(answers.placeholders(now = 1299).isEmpty())
        assertEquals(1, answers.placeholders(now = 1300).size)
        // A source turned off since its group showed: its group goes.
        val g = answers.begin(listOf(source(lantern, builtIn = false)), now = 2000)
        answers.arrive(g, group(source(lantern, builtIn = false), "x"))
        answers.begin(emptyList(), now = 3000)
        assertTrue(answers.shown.isEmpty())
    }

    // ---- Stream-only refusals come from the core

    @Test
    fun keepAndSaveRowsFollowOnlyTheCoresAnswer() {
        // The same kind of song, different answers from the core: the rows follow the answer.
        assertEquals(listOf("Keep on this phone", "Save to my music"), fileRows(keep = true, save = true, kept = false))
        assertEquals(emptyList<String>(), fileRows(keep = false, save = false, kept = false))
        // A song kept before may always be let go.
        assertEquals(listOf("Stop keeping on this phone"), fileRows(keep = false, save = false, kept = true))
    }

    @Test
    fun aToolRestsOnlyWhereTheCoreSaysAndSaysItOneWay() {
        val outside = SongAbilities(
            eqAndEffects = false, crossfade = false, gapless = false, speed = false, pitch = false, stems = false,
            realVisualizer = false, abLoop = true, needleSpeakers = false, save = false, keep = false,
            lyricsTimingEditor = true, needleVolume = false,
        )
        assertTrue(rests(outside, Tool.Eq))
        assertTrue(rests(outside, Tool.Speakers))
        assertFalse(rests(outside, Tool.AbLoop))
        // Nothing plays: nothing rests.
        assertFalse(rests(null, Tool.Eq))
        assertEquals("Not for Apple Music songs. It comes back with the next song that can use it.", restLine("Apple Music"))
    }

    // ---- Pages and errors

    @Test
    fun songsNotOutYetNeverPlay() {
        val songs = listOf(song(am, "a"), song(am, "soon", playable = false), song(am, "b"))
        assertNull(playableFrom(songs, 1))
        val (list, at) = playableFrom(songs, 2)!!
        assertEquals(listOf("a", "b"), list.map { it.title })
        assertEquals(1, at)
    }

    @Test
    fun aSourcesOwnSentenceShowsAlone() {
        assertEquals("Lantern has no such album.", plainSourceError("Lantern", "Lantern has no such album."))
        assertEquals("Lantern cannot be reached. Check the network.", plainSourceError("Lantern", "could not reach the server"))
    }

    // ---- One rule for a small cover: the song's own cover, else the core's link as it is, else none

    @Test
    fun theSmallCoverFollowsOneRule() {
        val row = song(am, "Copper Wire").asSong().copy(artwork = null)
        assertNull(row.shownCover) // the letter tile
        val restored = row.copy(coverUrl = "https://example.invalid/a/600x600bb.jpg")
        assertEquals("https://example.invalid/a/600x600bb.jpg", restored.shownCover) // as it is, no size asked
        assertEquals("/covers/x.jpg", restored.copy(artwork = "/covers/x.jpg").shownCover) // its own cover first
    }

    // ---- No false zero: a source that gives no lengths (YouTube Music's artist pages)

    @Test
    fun anUnknownLengthIsNoFalseZero() {
        val none = listOf(song(am, "One", duration = 0.0), song(am, "Two", duration = 0.0)).map { it.asSong() }
        assertEquals("2 songs", songsAndLength(none))
        val some = listOf(song(am, "One"), song(am, "Two", duration = 0.0)).map { it.asSong() }
        assertEquals("2 songs", songsAndLength(some))
        val all = listOf(song(am, "One", duration = 1800.0), song(am, "Two", duration = 1200.0)).map { it.asSong() }
        assertEquals("2 songs, 50 minutes", songsAndLength(all))
    }

    // ---- A whole folder into a playlist: one plain line, the counts only when not 0

    @Test
    fun aFolderAddSaysOnlyWhatHappened() {
        assertEquals("Added 240 songs to Mix.", folderAddedLine(240, 0, 0, "Mix"))
        assertEquals("Added 240 songs to Mix, 12 were already in it, 3 files are missing.", folderAddedLine(240, 12, 3, "Mix"))
        assertEquals("Added 1 song to Mix, 1 was already in it, 1 file is missing.", folderAddedLine(1, 1, 1, "Mix"))
        assertEquals("Added no songs to Mix, 5 were already in it.", folderAddedLine(0, 5, 0, "Mix"))
        assertEquals("Jazz", folderName("/storage/emulated/0/Music/Jazz/"))
    }

    // ---- A web sign-in is done only with the service's own session cookie (done_cookie)

    @Test
    fun aSignInWaitsForItsSessionCookie() {
        // YouTube Music's Home reached while it is not signed in: no SAPISID, not done.
        assertFalse(hasCookie("YSC=abc; VISITOR_INFO1_LIVE=xyz", "SAPISID"))
        assertFalse(hasCookie("SAPISID=; YSC=abc", "SAPISID")) // a name without a value
        assertFalse(hasCookie("__Secure-3PAPISID=abc", "SAPISID")) // another cookie's name holds it
        assertTrue(hasCookie("YSC=abc; SAPISID=made-up/123", "SAPISID"))
        // No done_cookie: the address alone says done (any cookie text).
        assertTrue(hasCookie("YSC=abc", ""))
        assertFalse(hasCookie(null, ""))
        assertFalse(hasCookie("", "SAPISID"))
    }

    // ---- Accounts with several channels: new windows, the page next to the done page, page values

    @Test
    fun aChannelPickerMayOpenOnlyTheServicesOwnPages() {
        val start = "https://accounts.google.com/ServiceLogin?continue=https%3A%2F%2Fmusic.youtube.com"
        val site = "https://music.youtube.com"
        assertEquals("google.com", registrableDomain("accounts.google.com"))
        assertEquals("youtube.com", registrableDomain("www.youtube.com"))
        assertEquals("example.co.uk", registrableDomain("a.example.co.uk"))
        assertEquals("127.0.0.1", registrableDomain("127.0.0.1"))
        assertTrue(trustedNewWindow("https://www.youtube.com/channel_switcher?next=x", start, site))
        assertTrue(trustedNewWindow("https://myaccount.google.com/brandaccounts", start, site))
        assertFalse(trustedNewWindow("http://www.youtube.com/", start, site)) // not https
        assertFalse(trustedNewWindow("https://youtube.com.evil.example/", start, site))
        assertFalse(trustedNewWindow("https://evil.example.org/steal", start, site))
        assertFalse(trustedNewWindow(null, start, site))
        // A channel's own page rests next to the done page; Google's pages do not.
        assertTrue(nextToDone("https://www.youtube.com/channel/UCx", site))
        assertFalse(nextToDone("https://accounts.google.com/x", site))
    }

    @Test
    fun theDonePagesValuesAreReadByNameOnly() {
        val yt = mapOf("data_sync_id" to "yt.config_.DATASYNC_ID", "auth_user" to "yt.config_.SESSION_INDEX")
        val script = pageValuesScript(yt)!!
        assertTrue(script.contains("['data_sync_id','yt.config_.DATASYNC_ID']"))
        assertTrue(script.contains("['auth_user','yt.config_.SESSION_INDEX']"))
        // Never a call, a bracket or a quote: such a name is not read at all.
        assertNull(pageValuesScript(mapOf("x" to "alert(1)", "y" to "a['b']", "z" to "a.b'c")))
        assertEquals(1, usablePageValues(mapOf("ok" to "a.b", "bad field" to "a.b")).size)
        assertEquals(4, usablePageValues((1..6).associate { "f$it" to "a.b$it" }).size)
        assertNull(pageValuesScript(emptyMap()))
        // The answer: a brand channel's id with its session, and the account's number.
        assertEquals(
            mapOf("data_sync_id" to "PAGE123||SESSION9", "auth_user" to "1"),
            parsePageValues("\"data_sync_id=PAGE123||SESSION9,auth_user=1\""),
        )
        assertEquals(emptyMap<String, String>(), parsePageValues("null"))
        assertEquals(emptyMap<String, String>(), parsePageValues("\"\""))
        assertEquals(mapOf("a" to "1"), parsePageValues("\"a=1,b=<x>,=2\""))
    }

    @Test
    fun aRefusedSignInSaysWhyUntilTheNextTry() {
        val tube = source(lantern, builtIn = false)
        assertNull(signInLine(tube, null))
        val refused = tube.copy(signInError = "These cookies have no account in them")
        assertEquals("These cookies have no account in them", signInLine(refused, null))
        assertEquals("Needle's own line", signInLine(refused, WebSignIns.State(line = "Needle's own line")))
        assertNull(signInLine(refused, WebSignIns.State(signingIn = true))) // the next try is under way
    }

    // ---- Home keeps a source's last good shelves; a rest or a failure is one plain line

    @Test
    fun aFailedOrEmptyHomeKeepsTheLastGoodShelves() {
        val tube = source(lantern, builtIn = false).copy(id = "keep-test", accountChanges = 3u)
        val shelf = CatalogueShelf("Quick picks", listOf(song(tube.source, "One")), emptyList(), emptyList(), emptyList())
        SourceHomeKeep.keep(tube, listOf(shelf))
        assertEquals(listOf("Quick picks"), SourceHomeKeep.of(tube)?.map { it.title })
        assertEquals(1, SourceHomeKeep.kept(listOf(tube)).size)
        // A sign-in or a sign-out (account_changes) throws them away: not the old account's Home.
        assertNull(SourceHomeKeep.of(tube.copy(accountChanges = 4u)))
        assertNull(SourceHomeKeep.of(tube.copy(signedIn = !tube.signedIn)))
    }

    @Test
    fun aRestIsALineAndAFailureSaysSo() {
        assertTrue(isRestError("Too many requests. Try in a while."))
        assertTrue(isRestError("HTTP 429"))
        assertFalse(isRestError("The service answered 500"))
        val tube = source(lantern, builtIn = false)
        assertEquals("Lantern asked Needle to wait. Home loads again by itself.", homeTroubleLine("Lantern", "Too many requests"))
        assertTrue(SourceTrouble(tube, "Too many requests").rest)
        assertEquals("Lantern's Home did not load.", homeTroubleLine("Lantern", "The service answered 500"))
        assertFalse(SourceTrouble(tube, "The service answered 500").rest)
        assertEquals("Lantern cannot be reached. Check the network.", homeTroubleLine("Lantern", "could not reach the server"))
    }

    // ---- An unknown number or text shows nothing: never a dash

    @Test
    fun aDashIsNoText() {
        listOf("-", "—", " – ", "•", "", "  ", null).forEach { assertNull(it, shownText(it)) }
        assertEquals("Made-up Band", shownText(" Made-up Band "))
        assertEquals("-5 dB", shownText("-5 dB"))
    }

    // ---- A source playlist is one list in its own order: songs and videos, counted together

    @Test fun homePublishesFastPluginBeforeSlowPluginAndKeepsProviderOrder() = runBlocking {
        val slow = source(lantern.copy(id = "slow-test"), false)
        val fast = source(lantern.copy(id = "fast-test"), false)
        val release = CountDownLatch(1)
        val frames = mutableListOf<Pair<List<String>, Boolean>>()
        loadSourceHomes(listOf(slow, fast), true, { id ->
            if (id == slow.id) release.await(5, TimeUnit.SECONDS)
            val empty = CatalogueShelf("Picks", emptyList(), emptyList(), emptyList(), emptyList())
            List(5) { empty } + empty.copy(songs = listOf(song(lantern, id)))
        }, { 0 }) { shelves, errors, loading ->
            assertTrue(errors.isEmpty())
            frames += shelves.map { it.first.id } to loading
            release.countDown()
        }
        assertEquals(listOf(listOf(fast.id) to true, listOf(slow.id, fast.id) to false), frames)
    }

    @Test fun homeRespectsBackoffAndDoesNotLeakThePreviousAccount() = runBlocking {
        val plugin = source(lantern.copy(id = "backoff-test"), false)
        val shelf = CatalogueShelf("Picks", listOf(song(lantern, "Moon")), emptyList(), emptyList(), emptyList())
        SourceHomeKeep.keep(plugin, listOf(shelf))
        var calls = 0
        loadSourceHomes(listOf(plugin), true, { calls++; emptyList() }, { 30 }) { shelves, errors, pending ->
            assertEquals(listOf(plugin to shelf), shelves)
            assertEquals(30, errors.single().seconds)
            assertFalse(pending)
        }
        assertEquals(0, calls)
        loadSourceHomes(listOf(plugin.copy(accountChanges = 1u)), true, { error("offline") }, { 0 }) { shelves, errors, _ ->
            assertTrue(shelves.isEmpty())
            assertEquals(1, errors.size)
        }
    }

    @Test fun cachedRecommendationsUseTheSavedSongFromTheSameSource() {
        val pick = song(lantern, "Shore")
        val saved = pick.copy(libraryId = "saved-one").asSong()
        val projected = fyi.nnx.needle.core.SourceSongRow(
            saved.id, saved.sourceItemId, saved.artist, saved.album, "Album artist", requireNotNull(saved.source),
        )
        val index = SourceIndex.of(listOf(projected))
        assertEquals(lantern.id, index.album(saved.album, "Album artist", 1)?.id)
        assertNull(index.album(saved.album, "Album artist", 2))
        val mixed = SourceIndex.of(listOf(projected, projected.copy(id = "other", source = am)))
        assertNull(mixed.album(saved.album, "Album artist", 2))
        assertNull(mixed.artist(saved.artist, 2))
        assertEquals(saved.id, index.resolve(pick).libraryId)
        assertNull(index.resolve(song(am, "Shore")).libraryId)
        assertNull(SourceIndex.Empty.resolve(pick).libraryId)
    }

    @Test fun onlyGroupTracksWhenTheyShareASourceAndRelease() {
        val first = song(lantern, "First").copy(albumId = "42")
        val next = song(lantern, "Next").copy(albumId = "42")
        val shelf = CatalogueShelf("Tracks", listOf(first, next), emptyList(), emptyList(), emptyList())
        assertTrue(shelf.isAlbumRun())
        assertFalse(shelf.copy(songs = listOf(first, next.copy(source = am))).isAlbumRun())
        assertFalse(shelf.copy(songs = listOf(first, next.copy(albumId = "43"))).isAlbumRun())
        assertFalse(shelf.copy(videos = listOf(video(lantern, "Clip"))).isAlbumRun())
    }

    @Test fun homeAcceptsVideoOnlyShelvesOnCapableDevices() {
        val shelf = CatalogueShelf("Films", emptyList(), emptyList(), emptyList(), emptyList(), listOf(video(lantern, "Shore")))
        assertTrue(shelf.hasAny(true))
        assertFalse(shelf.hasAny(false))
    }

    private fun video(s: SongSource, title: String) = CatalogueVideo(
        key = "${s.id}:v:$title", source = s, id = "v-$title", title = title, artist = "A", artistId = "",
        duration = 200.0, cover = "", songId = "", songDuration = 0.0, kind = "upload", explicit = false,
    )

    @Test
    fun aMixedPlaylistIsOneListCountedWhole() {
        val rows = listOf(
            CataloguePlaylistRow.Song(song(lantern, "One")),
            CataloguePlaylistRow.Video(video(lantern, "Clip")),
            CataloguePlaylistRow.Song(song(lantern, "Two")),
        )
        assertEquals("2 songs · 1 video", playlistItemsLine(rows))
        assertEquals("1 song", playlistItemsLine(rows.take(1)))
        assertEquals("36 videos", playlistItemsLine((1..36).map { CataloguePlaylistRow.Video(video(lantern, "v$it")) }))
        assertNull(playlistItemsLine(emptyList()))
        // The page's own order; an older core without rows: its songs, then its videos.
        val list = CataloguePlaylist(key = "k", source = lantern, id = "p", title = "Mix", owner = "", cover = "", count = 0)
        val page = CataloguePlaylistPage(list, listOf(song(lantern, "One")), false, listOf(video(lantern, "Clip")), rows, 2u)
        assertEquals(listOf("One", "Clip", "Two"), page.items().map { (it as? CataloguePlaylistRow.Song)?.song?.title ?: (it as CataloguePlaylistRow.Video).video.title })
        val old = CataloguePlaylistPage(list, listOf(song(lantern, "One")), false, listOf(video(lantern, "Clip")), emptyList(), 0u)
        assertEquals(2, old.items().size)
        // A video's row: like a song's, marked as a video.
        val row = video(lantern, "Clip").asRow()
        assertTrue(row.isVideo)
        assertEquals("Clip", row.title)
        assertEquals(200.0, row.duration, 0.0)
    }

    @Test
    fun aRestSaysHowLong() {
        val tube = source(lantern, builtIn = false)
        assertEquals("Lantern asked Needle to wait. Try again in 42 s.", restLineFor("Lantern", 42))
        val t = SourceTrouble(tube, "", 42)
        assertTrue(t.rest)
        assertEquals("Lantern asked Needle to wait. Try again in 42 s.", t.line)
        assertEquals(42_500L, t.againMs)
        assertEquals(60_000L, SourceTrouble(tube, "Too many requests").againMs)
    }

    // ---- The account's playlist sync: read again quickly only while it syncs

    @Test
    fun onlyASyncUnderWayIsReadQuickly() {
        assertTrue(isSyncingLine("Syncing playlists…"))
        assertFalse(isSyncingLine("Playlists synced 2 min ago · 30 playlists"))
        assertFalse(isSyncingLine("Playlist sync failed: The service answered 503. Needle tries again in 5 min."))
        assertFalse(isSyncingLine(""))
        // The row's short line; a failure's reason and its next try under the group.
        assertEquals("Playlist sync failed" to "The service answered 503. Needle tries again in 1 min.",
            syncSummary("Playlist sync failed: The service answered 503. Needle tries again in 1 min."))
        assertEquals("Playlists synced 2 min ago · 30 playlists" to null, syncSummary("Playlists synced 2 min ago · 30 playlists"))
        assertEquals(null to null, syncSummary(""))
    }

    // ---- Up next counts its videos as videos, in the playlist header's words

    @Test
    fun upNextCountsVideosAsVideos() {
        val clip = video(lantern, "Clip").asRow().copy(duration = 210.0)
        val tune = song(lantern, "Tune").asSong().copy(duration = 100.0)
        assertEquals("2 videos · 7 minutes", upNextLine(2, listOf(clip, clip)))
        assertEquals("3 songs · 2 videos · 12 minutes", upNextLine(5, listOf(tune, tune, tune, clip, clip)))
        assertEquals("1 song · 2 minutes", upNextLine(1, listOf(tune)))
        // Not all read yet (past the first 200): no length; the rest count as songs.
        assertEquals("249 songs · 1 video", upNextLine(250, listOf(clip, tune)))
        // A length not known: no length.
        assertEquals("1 song", upNextLine(1, listOf(tune.copy(duration = 0.0))))
    }
}
