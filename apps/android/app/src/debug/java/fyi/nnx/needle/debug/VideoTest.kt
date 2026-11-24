package fyi.nnx.needle.debug

import android.app.Application
import android.os.Handler
import android.os.Looper
import android.util.Log
import fyi.nnx.needle.NeedleApp
import java.io.File
import kotlin.concurrent.thread

/**
 * Debug builds only (src/debug): one short live check of a music video's picture, with no tap
 * (the file `files/video-test`: line 1 the plugin's id, line 2 what to search, line 3 how many
 * seconds to play). The plugin must already be in the app's plugins folder. It is turned on, the
 * search is asked once, the first video plays and the full player opens on it; after the time,
 * the music stops and the video's facts go to the log (`adb logcat -s NeedleVideo`). Every
 * request of the picture is counted (and capped by `files/picture-cap`).
 */
object VideoTest {
    private const val TAG = "NeedleVideo"

    fun maybe(app: Application) {
        val lines = File(app.filesDir, "video-test").takeIf { it.isFile }?.readLines()?.map { it.trim() }?.filter { it.isNotEmpty() } ?: return
        val plugin = lines.getOrNull(0) ?: return
        val query = lines.getOrNull(1) ?: return
        val seconds = lines.getOrNull(2)?.toLongOrNull() ?: 60
        // Line 6 "old": the core is told at each capability change, as before the fix.
        // The emulator changes its capabilities seldom: then the test tells the core every 2.5 s,
        // as the owner's phone on 5G did.
        if (lines.getOrNull(5) == "old") {
            fyi.nnx.needle.video.NetworkWatch.tellEachForTest = true
            thread(name = "needle-old-telling", isDaemon = true) {
                repeat(400) {
                    Thread.sleep(2500)
                    Log.i(TAG, "old telling: setMetered(true)")
                    runCatching { NeedleApp.instance.core.setMetered(true) }
                }
            }
        }
        val core = NeedleApp.instance.core
        val main = Handler(Looper.getMainLooper())
        thread(name = "needle-video-test") {
            runCatching {
                Thread.sleep(3000)
                core.setPluginEnabled(plugin, true)
                val source = (1..30).firstNotNullOfOrNull {
                    core.catalogueSources().firstOrNull { it.id == plugin } ?: run { Thread.sleep(500); null }
                } ?: error("the plugin $plugin is not there")
                Log.i(TAG, "video test: searching ${source.name} for \"$query\"")
                val group = core.catalogueSearchSource(source.id, query, 0u)
                group.error?.let { error("the search failed: $it") }
                // Line 4: a word its title must hold (a video with a song pair), else the first.
                val word = lines.getOrNull(3)
                // Line 5 "song": the song of that title (its shape, its pair), else the video.
                val asSong = lines.getOrNull(4) == "song"
                val started = android.os.SystemClock.elapsedRealtime()
                if (asSong) {
                    val song = (word?.let { w -> group.songs.firstOrNull { it.title.contains(w, ignoreCase = true) } } ?: group.songs.firstOrNull()) ?: error("the search gave no song")
                    Log.i(TAG, "video test: playing the song \"${song.title}\" (video id ${song.videoId.ifEmpty { "none" }})")
                    main.post { fyi.nnx.needle.ui.playSourceSongs(listOf(song), 0) }
                } else {
                    val video = (word?.let { w -> group.videos.firstOrNull { it.title.contains(w, ignoreCase = true) } } ?: group.videos.firstOrNull()) ?: error("the search gave no video")
                    Log.i(TAG, "video test: playing \"${video.title}\" (${group.videos.size} videos found)")
                    main.post { core.playCatalogueVideos(listOf(video), 0u) }
                }
                // Line 7 "queue <word>": that song of the search goes next in the queue (a song
                // after a video, for the tests of the player's look).
                lines.getOrNull(6)?.takeIf { it.startsWith("queue ") }?.removePrefix("queue ")?.let { w ->
                    group.songs.firstOrNull { it.title.contains(w, ignoreCase = true) }?.let { s ->
                        Thread.sleep(2000)
                        runCatching { core.queueCatalogueSongs(listOf(s), true) }
                        Log.i(TAG, "video test: queued next \"${s.title}\"")
                    }
                }
                // The search's videos, and one more of them played when the file `video-next`
                // names a word of its title (no new search: a second picture for a test).
                Log.i(TAG, "video test: videos found: " + group.videos.mapIndexed { i, v -> "$i ${v.title}" }.joinToString(" | "))
                thread(name = "needle-video-next", isDaemon = true) {
                    val next = File(app.filesDir, "video-next")
                    repeat(600) {
                        Thread.sleep(500)
                        val w = next.takeIf { it.isFile }?.readText()?.trim()?.ifEmpty { null } ?: return@repeat
                        next.delete()
                        val v = group.videos.firstOrNull { it.title.contains(w, ignoreCase = true) }
                        Log.i(TAG, "video test: next video for \"$w\": ${v?.title ?: "none"}")
                        if (v != null) main.post { core.playCatalogueVideos(listOf(v), 0u) }
                    }
                }
                // Each second: the seek bar's shape as the core knows it, and when the other
                // version (the Song | Video pair) is first there.
                thread(name = "needle-shape-watch") {
                    var pairSeen = false
                    var n = 0
                    // Each change of what the listener sees of the playback, at once (100 ms).
                    var seenWhat = ""
                    var lastPos = -1.0
                    while (android.os.SystemClock.elapsedRealtime() - started < seconds * 1000) {
                        val p = runCatching { core.playback() }.getOrNull()
                        val id = p?.current?.id
                        if (!pairSeen && p?.otherVersion != null) {
                            pairSeen = true
                            Log.i(TAG, "video test: other_version there at ${android.os.SystemClock.elapsedRealtime()} (${android.os.SystemClock.elapsedRealtime() - started} ms after the press)")
                        }
                        if (p != null) {
                            val what = "item=${p.current?.id ?: "NONE"} video=${p.current?.isVideo} other=${p.otherVersion != null} picture=${p.picture != null} switch=${p.switchState} loading=${p.loading} playing=${p.playing} waitingNet=${p.waitingForNetwork} error=${p.error ?: "-"}"
                            if (what != seenWhat) {
                                seenWhat = what
                                Log.i(TAG, "watch: t=${android.os.SystemClock.elapsedRealtime() - started} ms $what at ${"%.2f".format(p.position)}")
                            }
                            if (lastPos >= 0 && p.playing && (p.position < lastPos - 1.0 || p.position > lastPos + 1.5)) Log.i(TAG, "watch: place jumped ${"%.2f".format(lastPos)} -> ${"%.2f".format(p.position)}")
                            lastPos = p.position
                        } else if (seenWhat != "null") { seenWhat = "null"; Log.i(TAG, "watch: playback() failed or null") }
                        if (n++ % 10 == 0 && p != null) {
                            // The sound, each second (part 18's proof): place, playing, loading, error.
                            val t = (android.os.SystemClock.elapsedRealtime() - started) / 1000
                            Log.i(TAG, "video test: t=${t}s item=${p.current?.title} video=${p.current?.isVideo} at ${"%.1f".format(p.position)} playing=${p.playing} loading=${p.loading} waitingNet=${p.waitingForNetwork} error=${p.error ?: "-"}")
                            p.current?.id?.let { id ->
                                val s = runCatching { core.waveformShape(id, 90u) }.getOrNull()
                                Log.i(TAG, "video test: shape at t=${t}s: ${s?.state} until ${"%.2f".format(s?.knownUntil ?: 0.0)} (${s?.heights?.count { it > 0f } ?: 0} bars)")
                            }
                        }
                        Thread.sleep(100)
                    }
                }
                Thread.sleep(1500)
                main.post { fyi.nnx.needle.ui.Ui.showPlayer.tryEmit(Unit) }
                Thread.sleep(seconds * 1000)
                main.post { runCatching { if (core.playback().playing) core.toggle() } }
                Log.i(TAG, "video test: done after ${(android.os.SystemClock.elapsedRealtime() - started) / 1000} s\n" + fyi.nnx.needle.video.PictureEngine.Facts.text())
            }.onFailure { Log.i(TAG, "video test: stopped: ${it.message}") }
        }
    }
}

/**
 * Debug builds only: the lyrics of source songs, asked of the core with no tap (the file
 * `files/lyrics-test`), for a plugin's song and an Apple Music song, in the library and only in
 * the queue. Pair it with `files/test-lyrics` (a fake LRCLIB, test cores only). The answers go to
 * the log (`adb logcat -s NeedleVideo`).
 */
object LyricsTest {
    fun maybe(app: Application) {
        if (!File(app.filesDir, "lyrics-test").isFile) return
        val core = NeedleApp.instance.core
        thread(name = "needle-lyrics-test") {
            Thread.sleep(4000)
            fun ask(case: String, id: String?) {
                if (id == null) { Log.i("NeedleVideo", "lyrics test: $case: no id"); return }
                val answer = runCatching { core.lyrics(id) }
                Log.i("NeedleVideo", "lyrics test: $case: id=$id → " + answer.fold(
                    { l -> if (l == null) "none" else "lines=${l.lines.size} plain=${l.plain.length} timed=${l.timed} source=${l.source} belongs=${l.belongsTo} item=${l.itemId}" },
                    { e -> "error: ${e.message}" },
                ))
            }
            runCatching {
                Log.i("NeedleVideo", "lyrics test: online lookups ${runCatching { core.playbackSettings().onlineMedia }.getOrNull()}")
                val yt = fyi.nnx.needle.core.SongSource("youtube-music-unofficial", "YouTube Music", null, "catalogue")
                val am = fyi.nnx.needle.core.SongSource("apple-music", "Apple Music", null, "built_in")
                val ytIn = DemoSources.cat(yt, "ytA", "Supernova", "aespa", "Armageddon", 1, 1, 178.0)
                val amIn = DemoSources.cat(am, "amA", "Drama", "aespa", "Drama", 2, 1, 214.0)
                val rows = core.catalogueAddToLibrary(listOf(ytIn, amIn))
                ask("plugin song in the library", rows.getOrNull(0))
                ask("Apple Music song in the library", rows.getOrNull(1))
                val ytOut = DemoSources.cat(yt, "ytB", "Whiplash", "aespa", "Whiplash", 3, 1, 183.0)
                val amOut = DemoSources.cat(am, "amB", "Spicy", "aespa", "My World", 4, 1, 197.0)
                // Playing, not in the library (Apple Music's made-up player is silent; the plugin
                // is not there, so its song stops at once, but it is the item for a moment).
                android.os.Handler(android.os.Looper.getMainLooper()).post { fyi.nnx.needle.ui.playSourceSongs(listOf(amOut, ytOut), 0) }
                Thread.sleep(3000)
                core.playback().current.let { ask("Apple Music song playing, not in the library (${it?.title})", it?.id) }
                core.queueCatalogueSongs(listOf(ytOut), true)
                core.next()
                Thread.sleep(1500)
                core.playback().current.let { ask("plugin song playing, not in the library (${it?.title})", it?.id) }
                if (core.playback().playing) core.toggle()
            }.onFailure { Log.i("NeedleVideo", "lyrics test: stopped: ${it.message}") }
        }
    }
}
