package fyi.nnx.needle.ui

import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.os.Build
import android.provider.MediaStore
import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color
import androidx.core.content.FileProvider
import fyi.nnx.needle.BuildConfig
import fyi.nnx.needle.NeedleApp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

/*
 * The year story's data (YEAR-STORY.md). The numbers and sentences come from one core call
 * (`year_story`), so every app says the same thing.
 */

@Immutable
class StoryArtist(val name: String, val seconds: Double, val plays: Int, val image: String?)

@Immutable
class StorySong(val id: String, val title: String, val artist: String, val plays: Int, val artwork: String?)

@Immutable
class StoryGenre(val name: String, val share: Float)

@Immutable
class StoryData(
    val year: Int,
    val seconds: Double,
    val plays: Int,
    val newSongs: Int,
    /** One per day from 1 January to 30 November (334 or 335), 0..1 against the busiest day. */
    val days: List<Float>,
    val daysWithMusic: Int,
    /** January to November (11 entries), in seconds. */
    val months: List<Double>,
    /** 0 is January. */
    val topMonth: Int,
    val topArtist: StoryArtist?,
    /** Up to 5, most played first. */
    val topSongs: List<StorySong>,
    /** Up to 6, most first. */
    val genres: List<StoryGenre>,
    val soundLine: String,
    val soundAccent: String,
    val soundFoot: String,
    /** Up to 12 artwork paths of the year's most played albums. */
    val covers: List<String>,
    /** Seven pages, three colours each. */
    val palettes: List<List<Color>>,
    /** The year's 50 most played songs: Play top 50 and Make a playlist. */
    val topSongIds: List<String> = emptyList(),
    /** Made-up data: nothing to play, no picture to make. */
    val demo: Boolean = false,
) {
    /** Whole hours, at least 1 once anything played. */
    val hours: Int get() = if (seconds <= 0.0) 0 else maxOf(1, (seconds / 3600).toInt())
}

/** "1 hour", "412 hours". */
fun hoursWord(n: Int) = if (n == 1) "1 hour" else "${number(n.toLong())} hours"

/** The year's story, from the core. */
fun loadStory(year: Int): StoryData {
    // Test builds: the drawing's data, from files in the app's files (adb shell run-as
    // fyi.nnx.needle touch files/story-demo, or files/story-worst for its "Worst case").
    if (BuildConfig.DEBUG) {
        val files = NeedleApp.instance.filesDir
        if (File(files, "story-worst").exists()) return worstStory(year)
        if (File(files, "story-demo").exists()) return demoStory(year)
    }
    return core.yearStory(year).toUi()
}

private fun fyi.nnx.needle.core.YearStory.toUi() = StoryData(
    year = year,
    seconds = seconds,
    plays = plays.toInt(),
    newSongs = newSongs.toInt(),
    days = days,
    daysWithMusic = daysWithMusic.toInt(),
    months = months,
    topMonth = topMonth.toInt(),
    topArtist = topArtist?.let { StoryArtist(it.name, it.seconds, it.plays.toInt(), it.image) },
    topSongs = topSongs.map { StorySong(it.id, it.title, it.artist, it.plays.toInt(), it.artwork) },
    topSongIds = topSongIds,
    genres = genres.map { StoryGenre(it.name, it.share) },
    soundLine = soundLine,
    soundAccent = soundAccent,
    soundFoot = soundFoot,
    covers = covers,
    // Three colours a page, whatever comes.
    palettes = palettes.map { p ->
        val colors = p.colors.map { hex(it.toLong()) }
        List(3) { colors.getOrElse(it) { colors.lastOrNull() ?: StoryInk } }
    },
)

private fun hex(v: Long) = Color(0xFF000000 or v)

/** The drawing's page colours. */
private val DemoPalettes = listOf(
    listOf(0xc4512f, 0x1f6f6a, 0xe2b46c), listOf(0xe2b46c, 0xc4512f, 0x3a1f14), listOf(0x2a8c88, 0x1d3b5a, 0xe2b46c),
    listOf(0x4f7d6b, 0x22313a, 0xc9a27a), listOf(0xc43d4b, 0x2a1420, 0xe08a3a), listOf(0x3d5a9e, 0xb0466a, 0x141018),
    listOf(0xe2b46c, 0x1f6f6a, 0xc4512f),
).map { p -> p.map { hex(it.toLong()) } }

/** The drawing's "Demo data". */
fun demoStory(year: Int): StoryData {
    var s = 7L
    fun r(): Double { s = (s * 16807) % 2147483647; return s.toDouble() / 2147483647 }
    val days = (0 until 334).map { d ->
        if (r() < .93) { var v = .25 + .75 * r(); if (d in 212..242) v = minOf(1.0, v + .35); v.toFloat() } else 0f
    }
    val monthShare = listOf(22, 30, 26, 35, 41, 38, 47, 100, 58, 44, 37)
    return StoryData(
        year = year, seconds = 412 * 3600.0 + 1200, plays = 3218, newSongs = 846, days = days, daysWithMusic = 312,
        months = monthShare.map { it * 54 * 36.0 }, topMonth = 7,
        topArtist = StoryArtist("Mara Quinn", 41 * 3600.0, 612, null),
        topSongs = listOf(
            StorySong("demo-1", "Harbor Lights", "Mara Quinn", 96, null), StorySong("demo-2", "Last Crossing", "Oda Lind", 88, null),
            StorySong("demo-3", "Neon Quarry", "The Long Halls", 71, null), StorySong("demo-4", "Static Bloom", "Vela Park", 64, null),
            StorySong("demo-5", "Glasshouse", "Mara Quinn", 59, null),
        ),
        genres = listOf("Hardcore" to 31, "Dream pop" to 18, "Jazz" to 12, "Ambient" to 9, "Folk" to 6, "Breakcore" to 5).map { StoryGenre(it.first, it.second / 100f) },
        soundLine = "Mostly hardcore, mostly after 11 pm.", soundAccent = "hardcore", soundFoot = "Your busiest hour was 1 am.",
        covers = emptyList(), palettes = DemoPalettes, demo = true,
    )
}

/** The drawing's "Worst case": a 60-letter artist, a 70-letter song, 1 hour, 1 song, 1 genre, one day. */
fun worstStory(year: Int): StoryData = StoryData(
    year = year, seconds = 3600.0, plays = 3, newSongs = 0, days = List(334) { if (it == 30) 1f else 0f }, daysWithMusic = 1,
    months = List(11) { if (it == 0) 3600.0 else 0.0 }, topMonth = 0,
    topArtist = StoryArtist("Orquesta Sinfónica Nacional de Radio y Televisión Española", 3600.0, 3, null),
    topSongs = listOf(StorySong("demo-w", "Piano Concerto No. 2 in C minor, Op. 18: II. Adagio sostenuto", "Orquesta Sinfónica Nacional de Radio y Televisión Española", 3, null)),
    genres = listOf(StoryGenre("Classical", 1f)),
    soundLine = "All classical.", soundAccent = "classical", soundFoot = "You listened on one day.",
    covers = emptyList(), palettes = DemoPalettes, demo = true,
)

/** Which card shows, and for which year. */
class StoryCard(val year: Int, val big: Boolean)

/**
 * The card (YEAR-STORY.md, "Which dates and which card"). December: the big card for this year
 * on Home and History. 1 January to 30 November: no card on Home; History has the small replay
 * card for last year. Nothing while there is no listening.
 */
fun storyCard(home: Boolean): StoryCard? = runCatching {
    val files = NeedleApp.instance.filesDir
    // Test builds: story-small in the app's files shows the small card in December too;
    // story-demo shows a card with no listening.
    val big = core.yearCardBig() && !(BuildConfig.DEBUG && File(files, "story-small").exists())
    if (home && !big) return@runCatching null
    if (BuildConfig.DEBUG && File(files, "story-demo").exists()) return@runCatching StoryCard(java.time.Year.now().value - if (big) 0 else 1, big)
    val year = when {
        core.listeningYears().isEmpty() -> null
        big -> core.homeReviewYear() ?: core.reviewYear()
        else -> core.reviewYear()
    }
    year?.let { StoryCard(it, big) }
}.getOrNull()

/** The year History's card shows: the Library's "Your year" tile opens the same. */
fun storyYear(): Int? = storyCard(false)?.year

/**
 * The year's songs under the story, only when nothing plays: music already playing is left
 * alone. The player does not open; the pill at the top shows the song.
 */
fun playUnderStory(story: StoryData) {
    if (story.demo || story.topSongs.isEmpty()) return
    if (NeedleApp.instance.playback.value?.playing == true) return
    NeedleApp.instance.scope.launch(Dispatchers.IO) {
        runCatching { core.play(story.topSongIds.ifEmpty { story.topSongs.map { it.id } }, 0u) }
    }
}

/** Play top 50, as the old year page did: the year's 50 most played songs, the player opening. */
fun playYearTop(story: StoryData) {
    if (story.demo || story.topSongIds.isEmpty()) showMessage("Nothing to play yet") else playSongs(story.topSongIds)
}

/** Make a playlist: "Top songs of 2026", the year's 50 most played songs. */
fun saveYearPlaylist(story: StoryData) {
    if (story.demo || story.topSongIds.isEmpty()) return showMessage("Nothing to play yet")
    val year = story.year
    libraryWrite({ core.createPlaylist("Top songs of $year", "Your most played songs of $year.", story.topSongIds, null) }) {
        showMessage("Saved as \"Top songs of $year\"")
    }
}

/**
 * The 1080 x 1920 share picture, made by the core so every app shares the same one, in the
 * cache's cards folder (shared through the FileProvider).
 */
private fun storyPicture(context: Context, year: Int): File {
    val dir = File(context.cacheDir, "cards").apply { mkdirs() }
    val file = File(dir, "year-$year.png")
    pictureFromCore(year, file)
    return file
}

private fun pictureFromCore(year: Int, out: File) {
    core.yearStoryPicture(year, out.path)
}

/** Share: the system share sheet with the picture. */
fun shareStory(context: Context, year: Int) {
    NeedleApp.instance.scope.launch(Dispatchers.Main) {
        val file = runCatching { withContext(Dispatchers.IO) { storyPicture(context, year) } }
            .getOrElse { showMessage("Could not make the picture"); return@launch }
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
        val send = Intent(Intent.ACTION_SEND)
            .setType("image/png")
            .putExtra(Intent.EXTRA_STREAM, uri)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        tryOpen("app to share with") {
            context.startActivity(Intent.createChooser(send, "Share your year").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        }
    }
}

/**
 * Save picture: into Pictures/Needle through the MediaStore (Android 10 and newer need no
 * permission; before that the old storage permission, asked for by the caller).
 */
fun saveStoryPicture(context: Context, year: Int) {
    NeedleApp.instance.scope.launch(Dispatchers.Main) {
        val saved = runCatching {
            withContext(Dispatchers.IO) {
                val file = storyPicture(context, year)
                val name = "Needle $year.png"
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    val values = ContentValues().apply {
                        put(MediaStore.Images.Media.DISPLAY_NAME, name)
                        put(MediaStore.Images.Media.MIME_TYPE, "image/png")
                        put(MediaStore.Images.Media.RELATIVE_PATH, "Pictures/Needle")
                        put(MediaStore.Images.Media.IS_PENDING, 1)
                    }
                    val resolver = context.contentResolver
                    val uri = resolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values) ?: error("no room")
                    resolver.openOutputStream(uri)?.use { out -> file.inputStream().use { it.copyTo(out) } } ?: error("no stream")
                    values.clear()
                    values.put(MediaStore.Images.Media.IS_PENDING, 0)
                    resolver.update(uri, values, null, null)
                } else {
                    @Suppress("DEPRECATION")
                    val dir = File(android.os.Environment.getExternalStoragePublicDirectory(android.os.Environment.DIRECTORY_PICTURES), "Needle").apply { mkdirs() }
                    val target = File(dir, name)
                    file.copyTo(target, overwrite = true)
                    android.media.MediaScannerConnection.scanFile(context, arrayOf(target.path), arrayOf("image/png"), null)
                }
            }
        }
        if (saved.isSuccess) showMessage("Saved to Pictures") else showMessage("Could not save the picture")
    }
}
