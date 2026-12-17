package fyi.nnx.needle.m3e

import androidx.compose.runtime.Composable
import fyi.nnx.needle.m3e.extras.AlarmScreen
import fyi.nnx.needle.m3e.extras.ConnectScreen
import fyi.nnx.needle.m3e.extras.CrateScreen
import fyi.nnx.needle.m3e.extras.DocScreen
import fyi.nnx.needle.m3e.extras.MoodMapScreen
import fyi.nnx.needle.m3e.extras.NumbersScreen
import fyi.nnx.needle.m3e.extras.PluginScreen
import fyi.nnx.needle.m3e.extras.PluginsScreen
import fyi.nnx.needle.m3e.extras.SyncScreen
import fyi.nnx.needle.m3e.extras.WhatsNewScreen
import fyi.nnx.needle.m3e.home.HomeScreen
import fyi.nnx.needle.m3e.library.AlbumsScreen
import fyi.nnx.needle.m3e.library.ArtistsScreen
import fyi.nnx.needle.m3e.library.FavoritesScreen
import fyi.nnx.needle.m3e.library.FoldersScreen
import fyi.nnx.needle.m3e.library.GenresScreen
import fyi.nnx.needle.m3e.library.LibraryScreen
import fyi.nnx.needle.m3e.library.PlaylistsScreen
import fyi.nnx.needle.m3e.library.RecentlyAddedScreen
import fyi.nnx.needle.m3e.library.SongsScreen
import fyi.nnx.needle.m3e.pages.AlbumOfScreen
import fyi.nnx.needle.m3e.pages.AlbumScreen
import fyi.nnx.needle.m3e.pages.ArtistScreen
import fyi.nnx.needle.m3e.pages.GenreScreen
import fyi.nnx.needle.m3e.pages.HistoryScreen
import fyi.nnx.needle.m3e.pages.PlaylistScreen
import fyi.nnx.needle.m3e.pages.RuleScreen
import fyi.nnx.needle.m3e.pages.SourceAlbumScreen
import fyi.nnx.needle.m3e.pages.SourceArtistScreen
import fyi.nnx.needle.m3e.pages.SourcePlaylistScreen
import fyi.nnx.needle.m3e.player.TimingScreen
import fyi.nnx.needle.m3e.radio.RadioScreen
import fyi.nnx.needle.m3e.search.SearchScreen
import fyi.nnx.needle.m3e.settings.FixLibraryScreen
import fyi.nnx.needle.m3e.settings.ImportScreen
import fyi.nnx.needle.m3e.settings.SettingsScreen
import fyi.nnx.needle.m3e.settings.SettingsSectionScreen
import fyi.nnx.needle.m3e.settings.ThemeEditorScreen
import fyi.nnx.needle.ui.Route

/**
 * Every page of Needle, drawn by M3E: one line per route of today's app (ui/Root.kt), each to
 * the screen in its area's folder. The `when` has no `else`, so a route added on main stops the
 * M3E build until it gets its page here. Pages navigate with `LocalNav.current`.
 */
@Composable
fun M3RoutePage(route: Route) {
    when (route) {
        Route.Home -> HomeScreen()
        Route.Library -> LibraryScreen()
        Route.Search -> SearchScreen()
        Route.Radio -> RadioScreen()
        Route.Settings -> SettingsScreen()
        Route.Playlists -> PlaylistsScreen()
        Route.Artists -> ArtistsScreen()
        Route.Albums -> AlbumsScreen()
        Route.Songs -> SongsScreen()
        Route.Genres -> GenresScreen()
        is Route.AlbumPage -> AlbumScreen(route)
        is Route.AlbumOf -> AlbumOfScreen(route)
        is Route.Artist -> ArtistScreen(route)
        is Route.Playlist -> PlaylistScreen(route)
        is Route.SourceAlbum -> SourceAlbumScreen(route)
        is Route.SourceArtist -> SourceArtistScreen(route)
        is Route.SourcePlaylist -> SourcePlaylistScreen(route)
        is Route.Genre -> GenreScreen(route)
        is Route.Rule -> RuleScreen(route)
        is Route.SettingsPage -> SettingsSectionScreen(route)
        Route.Favorites -> FavoritesScreen()
        Route.RecentlyAdded -> RecentlyAddedScreen()
        Route.History -> HistoryScreen()
        is Route.Folder -> FoldersScreen(route)
        Route.Alarm -> AlarmScreen()
        Route.Numbers -> NumbersScreen()
        Route.MoodMap -> MoodMapScreen()
        Route.Crate -> CrateScreen()
        Route.Plugins -> PluginsScreen()
        is Route.Plugin -> PluginScreen(route)
        Route.Connect -> ConnectScreen()
        Route.Sync -> SyncScreen()
        Route.WhatsNew -> WhatsNewScreen()
        is Route.Timing -> TimingScreen(route)
        is Route.Document -> DocScreen(route)
        Route.FixLibrary -> FixLibraryScreen()
        Route.Import -> ImportScreen()
        is Route.ThemeEditor -> ThemeEditorScreen(route)
    }
}
