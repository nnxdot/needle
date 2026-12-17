package fyi.nnx.needle.m3e.pages

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import fyi.nnx.needle.m3e.CoverTheme
import fyi.nnx.needle.m3e.library.SongsPage
import fyi.nnx.needle.ui.Route
import fyi.nnx.needle.ui.rememberLoaded

/* A genre's songs, and the songs a rule finds (Fix my library's cards): the songs page, a genre in its first cover's colours. */

/** Route.Genre. */
@Composable
fun GenreScreen(route: Route.Genre) {
    val songsLoad = rememberLoaded(route.name) { genreSongs(route.name) }
    val songs by songsLoad
    CoverTheme(songs?.firstNotNullOfOrNull { it.artwork }) {
        SongsPage(route.name.ifBlank { "Unknown genre" }, songs, songsLoad.loading, "No songs in this genre.")
    }
}

/** The most songs a rule's page shows. */
private const val RuleCap = 5_000

/** Route.Rule: every song a rule finds (such as `not exists(genre)`), page after page, up to [RuleCap]. */
@Composable
fun RuleScreen(route: Route.Rule) {
    val songsLoad = rememberLoaded(route.query) {
        // The core gives at most a thousand at a time: ask until a page comes back short, or the
        // cap is reached. One more is asked for, to know if there are more.
        val all = mutableListOf<fyi.nnx.needle.core.Song>()
        while (all.size <= RuleCap) {
            val want = minOf(1000, RuleCap + 1 - all.size)
            val page = searchSongsPage(route.query, all.size.toUInt(), want.toUInt())
            all += page
            if (page.size < want) break
        }
        if (all.size > RuleCap) all.take(RuleCap) to true else all.toList() to false
    }
    val found by songsLoad
    val note = if (found?.second == true) "Showing the first ${"%,d".format(RuleCap)}" else null
    SongsPage(route.title, found?.first, songsLoad.loading, "No songs match.", subtitle = note)
}
