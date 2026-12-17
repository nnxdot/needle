# Needle M3E: the feature checklist

This inventory began with the Android 2.1.2 code. A check means the implementation is present,
including shared system services. Runtime coverage is narrower.

The parity pass exercised a muted Android 11 emulator with 32 demo songs. It covered library
navigation, Search, artwork, timed lyrics, queue removal and Undo, the editor, waveform seeking,
switching between Glass and Material, and changing window sizes. Eight regression tests cover
navigation stacks, window breakpoints, saved views, short collection durations and toolbar choices.

Real accounts, video sources, audio hardware, notifications, car integration, alarms, a physical
hinge and 32-bit devices still need device or service testing. The isolated preview cannot pair
with the production watch app. Glass diagnostics remain in Glass. Android TV keeps its existing UI.

How to read a line: **the feature** — where it lives today (paths from
`apps/android/app/src/main/java/fyi/nnx/needle/`) — the drawing that covers it.

Drawings (in `design/m3e/`): **calm2** = `m3e-calm2.html`, **bar** = `m3e-miniplayer.html` plan 1,
**pages** = `m3e-pages-real.html`, **more** = `m3e-more.html`, **wide** = `m3e-wide.html`.
**rules** = not drawn: follow the rules in `M3E.md` and the nearest drawn page.
**(shared)** = no UI work: shared code that must keep working; check it once.

---

## 1. Routes (pages)

All in `ui/Root.kt` (`Route`, `Page()`). 38 kinds, plus 8 settings pages and 2 documents. Each tab keeps
its own stack; the stacks are saved as text and come back after Android stops the app (`StacksSaver`,
`routeJson`/`routeFrom`; old kinds "wrapped" and "yearReview" open History).

- [x] **Home** (`Route.Home`): greeting by hour, Start fast tiles, shelves, artists, December year card, source shelves, empty states — `ui/Pages.kt` `HomeScreen` — pages "Home, at the top"; more "Home, light" — **M3E (pages):** `m3e/home/Home.kt`
- [x] **Library** (`Route.Library`): one page with the kind bar (All, Playlists, Albums, Artists, Songs, Genres, Folders) and each kind in place — `ui/Library.kt` `LibraryScreen` — calm2 Library; pages "Library, scrolled"; more "Library, light" — **M3E (pages):** `m3e/library/Library.kt`; four kinds (Playlists, Albums, Artists, Songs) as the drawing; Favorites, Recently added, History, Genres, Folders and the Explore pages are a fading chip row above them
- [x] **Search** (`Route.Search`) — `ui/Pages.kt` `SearchScreen`, `ui/Search.kt` — pages "Search" — **M3E (pages):** `m3e/search/Search.kt`
- [x] **Settings** (`Route.Settings`): the section list; two panes on a tablet (`TwoPaneSettings`) — `ui/Settings.kt` `SettingsScreen` — pages "Settings › Appearance" (opened from the avatar on Home) — **M3E:** `m3e/settings/Settings.kt` `SettingsScreen` (two panes from 840 dp)
- [x] **Settings section** (`Route.SettingsPage`): Library, Music servers, Playback, Sound, Appearance, Online services, Discord, About — `ui/Settings.kt` `SettingsSectionScreen` — pages "Settings › Appearance"; rules for the rest — **M3E:** `m3e/settings/Settings.kt` `SectionPage` and one file per section
- [x] **Playlists** (`Route.Playlists`): New playlist, New smart playlist, the list — `ui/Screens.kt` `PlaylistsScreen` — rules — **M3E (pages):** `m3e/library/Library.kt` `PlaylistsScreen`
- [x] **Artists** (`Route.Artists`): grid or list, sort menu, A–Z bar — `ui/Screens.kt` `ArtistsScreen`, `ui/Artists.kt` `ArtistGrid` — rules — **Material.** Artist lists and grids use the same alphabet index as Glass.
- [x] **Albums** (`Route.Albums`): every album, grid — `ui/Screens.kt` `AlbumsScreen` — rules — **M3E (pages):** `m3e/library/Library.kt` `AlbumsScreen`
- [x] **Songs** (`Route.Songs`): every song with Play/Shuffle — `ui/Screens.kt` `SongsScreen` — rules — **M3E (pages):** `m3e/library/Library.kt` `SongsScreen`
- [x] **Genres** (`Route.Genres`): genre tiles in their cover colours — `ui/Screens.kt` `GenresScreen` — rules — **M3E (pages):** `m3e/library/Library.kt` `GenresScreen`
- [x] **Genre** (`Route.Genre`): one genre's songs — `ui/Screens.kt` `GenreScreen` — rules — **M3E (pages):** `m3e/pages/SongLists.kt`
- [x] **Album** (`Route.AlbumPage`): cover colours, header, Play/Shuffle, Add to a playlist, songs, More by artist, find a missing cover online, a source album's missing songs — `ui/Pages.kt` `AlbumScreen`/`AlbumPage` — calm2 Album; pages "Album, scrolled"; more "Album, light" — **M3E (pages):** `m3e/pages/Album.kt`, frame in `m3e/pages/Detail.kt`; no heart (the core has no album favourite): Add to a playlist instead
- [x] **Album of a song** (`Route.AlbumOf`): finds the album when it opens; "This song has no album in the library." — `ui/Pages.kt` `AlbumOfScreen` — rules — **M3E (pages):** `m3e/pages/Album.kt`
- [x] **Artist** (`Route.Artist`): hero picture or logo, Play, Shuffle, Artist radio, Blend, Latest release, Top songs, Albums, More from <source>, More menu (pictures, split) — `ui/Pages.kt` `ArtistScreen`/`ArtistLayout` — pages "Artist" — **M3E (pages):** `m3e/pages/Artist.kt`; the head is the photo in a circle (drawing), not the wide picture or logo; those are still chosen in Pictures and name
- [x] **Playlist** (`Route.Playlist`): header, Play/Shuffle, Edit, Put in order, remove rows, smart/read-only/gone/waiting states, menu — `ui/Pages.kt` `PlaylistScreen` — pages "Playlist" — **M3E (pages):** `m3e/pages/Playlist.kt`
- [x] **Source album** (`Route.SourceAlbum`): an Apple Music or plugin album in the app's album page, Add to library, Videos shelf — `ui/Catalogue.kt` `SourceAlbumScreen` — rules (as Album) — **M3E (pages):** `m3e/pages/Album.kt`
- [x] **Source artist** (`Route.SourceArtist`): singles and EPs, Appears on, Videos — `ui/Catalogue.kt` `SourceArtistScreen` — rules (as Artist) — **M3E (pages):** `m3e/pages/Artist.kt`
- [x] **Source playlist** (`Route.SourcePlaylist`): songs and videos in order — `ui/Catalogue.kt` `SourcePlaylistScreen` — rules (as Playlist) — **M3E (pages):** `m3e/pages/Playlist.kt`
- [x] **Rule** (`Route.Rule`): songs a rule finds (Fix my library's "no genre" etc.), first 5,000 — `ui/Screens.kt` `RuleScreen` — rules — **M3E (pages):** `m3e/pages/SongLists.kt`
- [x] **Favorites** (`Route.Favorites`) — `ui/Listening.kt` `FavoritesScreen` — rules — **M3E (pages):** `m3e/library/Collections.kt`
- [x] **Recently added** (`Route.RecentlyAdded`): last 30 days — `ui/Listening.kt` `RecentlyAddedScreen` — rules — **M3E (pages):** `m3e/library/Collections.kt`
- [x] **History** (`Route.History`): year card, Listens | Numbers — `ui/Listening.kt` `HistoryScreen` — pages "History" — **M3E (pages):** `m3e/pages/History.kt`
- [x] **Radio** (`Route.Radio`): your station, quick mixes, stations from favourites — `ui/Radio.kt` `RadioScreen` — pages "Radio" (a tab in M3E; today it sits under Library and in the side bar) — **M3E (pages):** `m3e/radio/Radio.kt`
- [x] **Folders** (`Route.Folder(null)`, `Route.Folder(path)`): music folders, then folders and "Every song in here" — `ui/Listening.kt` `FoldersScreen` — rules — **M3E (pages):** `m3e/library/Folders.kt`
- [x] **Alarm** (`Route.Alarm`) — `ui/AlarmPage.kt` `AlarmScreen` — more "Alarm" — **M3E:** `m3e/extras/Alarm.kt`
- [x] **In numbers** (`Route.Numbers`) — `ui/Explore.kt` `NumbersScreen` — rules — **M3E (pages):** `m3e/extras/Listening.kt`
- [x] **Genre map** (`Route.MoodMap`): Map / Cloud / Bubbles, By songs | By plays, More genres — `ui/Explore.kt` `MoodMapScreen` — rules — **M3E (pages):** `m3e/extras/Listening.kt`
- [x] **Record crate** (`Route.Crate`): flip albums like records, a new order each time — `ui/Explore.kt` `CrateScreen` — rules — **M3E (pages):** `m3e/extras/Listening.kt`
- [x] **Plugins** (`Route.Plugins`) — `ui/Plugins.kt` `PluginsScreen` — more "Sources and plugins" — **M3E:** `m3e/extras/Plugins.kt` `PluginsScreen` (Your music first, then the plugins)
- [x] **Plugin** (`Route.Plugin`): about, On, It may, server section, Account, Commands, lyrics and effects notes — `ui/Plugins.kt` `PluginScreen` — more "Sources and plugins" — **M3E:** `m3e/extras/Plugins.kt` `PluginScreen`
- [x] **Your computer** (`Route.Connect`) — `ui/Connect.kt` `ConnectScreen` — more "Connect to your computer" — **M3E:** `m3e/extras/Connect.kt` `ConnectScreen`
- [x] **Sync** (`Route.Sync`) — `ui/Extras.kt` `SyncScreen` — rules — **M3E:** `m3e/extras/Connect.kt` `SyncScreen`
- [x] **What's new** (`Route.WhatsNew`): newest version open, older ones folded — `ui/Docs.kt` `WhatsNewScreen` — rules — **M3E:** `m3e/extras/Docs.kt` `WhatsNewScreen`
- [x] **Time the lyrics** (`Route.Timing`) — `ui/Timing.kt` `TimingScreen` — rules — **M3E (player):** `m3e/player/Timing.kt`
- [x] **Document** (`Route.Document`): Privacy and Help, read from the website's pages in the app — `ui/Docs.kt` `DocScreen` — rules — **M3E:** `m3e/extras/Docs.kt` `DocScreen`
- [x] **Fix my library** (`Route.FixLibrary`): Overview, Duplicates, Covers, Albums, Tidy — `ui/Tools.kt` `FixLibraryScreen` — rules — **M3E:** `m3e/settings/FixLibrary.kt`
- [x] **Import** (`Route.Import`) — `ui/Tools.kt` `ImportScreen` — rules — **M3E:** `m3e/settings/FixLibrary.kt` `ImportScreen`
- [x] **Theme editor** (`Route.ThemeEditor`): new or edit — `ui/Tools.kt` `ThemeEditorScreen` — rules — **M3E:** `m3e/settings/ThemeEditor.kt`

Not routes, but full-screen layers over everything (`ui/Root.kt` `NeedleRoot`):

- [x] **Full player** (`FullPlayer`) — `ui/Player.kt` — calm2 Player; pages Record/Visual; more video/light — **M3E (player):** `m3e/player/Player.kt` (portrait and landscape, with FoldPlayer for divided screens)
- [x] **Visualizer full screen** (`Ui.fullVisualizer`): light on black, song small, tap shows Close, keeps the screen on — `ui/Visualizer.kt` `FullVisualizer` — rules
- [x] **Video full screen** (`VideoUi.full`): picture on black, bars hidden, tap shows close and name 3 s; opens by itself when the phone turns sideways — `ui/Video.kt` `FullVideo` — more "Music video"
- [x] **Year story** (`YearStoryHost`) — `ui/YearStory.kt`, `ui/YearStoryPages.kt` — more "Year story" — **M3E (pages):** `m3e/extras/Story.kt`
- [x] **Welcome guide** (`WelcomeGuide`): first start with no music, or Settings › About — `ui/Welcome.kt` — rules — **M3E:** `m3e/extras/Welcome.kt` `WelcomeHost`
- [x] **Messages** (snackbar): one at a time, 2.5 s, held up to 30 s while no screen shows, tap or swipe to dismiss, above the bars (over the player: at its top) — `ui/Root.kt`, `ui/Overlays.kt` `Ui.messages` — rules — **M3E:** foundation, `m3e/Plumbing.kt` `MessagesEffect`, `m3e/Root.kt` `Message`
- [x] **Load error bar**: the first failed load's words and Retry (retries all) — `ui/Root.kt` `LoadErrorBar`, `ui/Common.kt` `LoadErrors` — rules — **M3E:** foundation, `m3e/Plumbing.kt` `LoadErrorBar` (above the bar)
- [x] **Chosen-songs bar** (selection) — `ui/Selection.kt` `SelectionBar` — rules — **M3E:** foundation, `m3e/extras/SelectionBar.kt`; pages must start it and toggle rows
- [x] **Navigation**: predictive back with the page sliding under the thumb; tap the open tab again = its first page; a page opened twice by a double tap opens once — `ui/Root.kt` — bar; rules — **M3E:** tap the open tab again and the double-tap guard are done (`m3e/Nav.kt`); **M3E (wide):** predictive back follows the thumb (`m3e/adaptive/PageHost.kt`: the page under it is already there, with its scroll; the full player shrinks with the gesture); sheets use Material's own; not seen on Android 13+ (the test emulator is Android 11, where Back is plain)

## 2. Sheets and dialogs

The 7 sheets of `Ui.sheet` (`ui/Overlays.kt` `Sheet`):

- [x] **Add to a playlist** (`Sheet.AddToPlaylist`): New playlist row, then playlists that take songs (not smart, read-only, or a service that refuses); a whole folder too — opened from song/album menus, the album page, selection, More's Playlist pill, folder menu — `ui/Overlays.kt` `AddToPlaylistSheet` — rules — **M3E (pages):** `m3e/library/LibrarySheets.kt`
- [x] **New playlist** (`Sheet.NewPlaylist`): Name, Description, In Needle / On <account>, Songs I pick | Smart, Rule with live check; from a folder: "Keep it up to date" — opened from Playlists, Library +, side bar +, Add to a playlist, selection "New playlist from these", folder menu — `ui/Overlays.kt` `PlaylistDialog` — rules — **M3E (pages):** `m3e/library/LibrarySheets.kt` (a sheet, not a dialog)
- [x] **Edit playlist** (`Sheet.EditPlaylist`): the same dialog, Save; a change can go to a copy (the page then shows the copy) — playlist page Edit, playlist menu — `ui/Overlays.kt` `PlaylistDialog`, `tellSaved` — pages "Playlist" — **M3E (pages):** `m3e/library/LibrarySheets.kt`
- [x] **Play on** (`Sheet.PlayOn`): This phone, speakers found (Chromecast, DLNA, AirPlay), several at once, Speaker timing sliders, Line them up, Done — player tool, More — `ui/Tools.kt` `SpeakersSheet` — rules (tool sheet look) — **M3E (player):** `m3e/player/Tools.kt` `PlayOnBody`, `PlayerSheets.kt`
- [x] **Edit tags** (`Sheet.EditTags`): one or many songs (Title, Artist, Album, Album artist, Genre, Year, Track number), Find what it is by its sound, Earlier versions › Put back, file-access questions — song menu, More, selection — `ui/Tools.kt` `TagEditorDialog` — rules — **M3E (pages):** `m3e/library/LibrarySheets.kt`; this build is never the Play build, so only the All files access question
- [x] **Sleep timer** (`Sheet.SleepTimer`) — player tool, More, song menu, tile — `ui/PlayTools.kt` `SleepTimerSheet` — more "A tool: Sleep timer" — **M3E (player):** `m3e/player/Tools.kt` `SleepTimerBody`, `PlayerSheets.kt`
- [x] **Speed and pitch** (`Sheet.SpeedPitch`) — player tool, More, song menu — `ui/PlayTools.kt` `SpeedPitchSheet` — calm2 "A tool open: Speed" — **M3E (player):** `m3e/player/Tools.kt` `SpeedPitchBody`, `PlayerSheets.kt`

Other sheets:

- [x] **Song menu**: stars; Play next, Add to queue, Start radio; Add to a playlist, Remove from this playlist, Select; Keep on this phone / Stop keeping / Save to my music / Edit tags; Go to album, Go to artist, Time the lyrics; (playing song) Speed and pitch, Sleep timer; plugin commands — `ui/Design.kt` `SongSheet`/`SongMenuRows` — rules — **M3E (pages):** `m3e/extras/Sheets.kt` `SongMenu`
- [x] **Source song menu** (not in the library): Play, Play next, Add to queue, Add to library, Start radio, Open in <source>, Go to album/artist on the source — `ui/Catalogue.kt` `SourceSongMenuRows` — rules — **M3E (pages):** `m3e/extras/Sheets.kt` `SongMenu` (source rows)
- [x] **Album menu**: Play, Shuffle, Play next, Add to queue, Add to a playlist, Go to album, Go to artist — long press a cover, album page More — `ui/Design.kt` `AlbumSheet` — rules — **M3E (pages):** `m3e/extras/Sheets.kt` `AlbumMenu`
- [x] **Playlist menu**: Play next, Add to queue, Edit, Put in order, Choose a picture, Use its songs' covers, Export as a playlist file, Delete playlist (red) — `ui/Design.kt` `PlaylistSheet` — rules — **M3E (pages):** `m3e/extras/Sheets.kt` `PlaylistMenu`
- [x] **Source album / playlist / artist menus** (Add to library, Add its songs / their songs to library, Open in) — `ui/Catalogue.kt` `SourceAlbumSheet`, `SourcePlaylistSheet`, `SourceArtistSheet` — rules — **M3E (pages):** `m3e/extras/Sheets.kt` `SourceAlbumMenu`, `SourcePlaylistMenu`, `SourceArtistMenu`
- [x] **Artist pictures and name menu**: Split into separate artists / This is one artist / Let Needle decide; for Photo, Wide picture, Logo: Choose picture…, Pick from fanart.tv, Reset — `ui/Artists.kt` `ArtistMenuItems`, `FanartPicker` — rules — **M3E (pages):** `m3e/pages/Artist.kt` `ArtistPictures` (⋯ › Pictures and name)
- [x] **Video row menu**: Play, Add to a playlist — `ui/Video.kt` — rules — **M3E (pages):** `m3e/pages/SourceParts.kt` `SourceVideoShelf` (tap plays, long press adds to a playlist); video rows in lists use the song menu
- [x] **Folder menu**: Add to playlist…, New playlist from this folder — long press a folder row, folder page ⋯ — `ui/FolderPlaylist.kt` `FolderMenu` — rules — **M3E (pages):** `m3e/extras/Sheets.kt` `FolderMenu`
- [x] **Player More** — `ui/Player.kt` `PlayerMoreSheet` (see 4) — **M3E (player):** `m3e/player/More.kt` (one column on wide windows too)
- [x] **Up next** (phone) — `ui/Player.kt` `UpNextSheet` (see 4) — **M3E (player):** `m3e/player/UpNext.kt`
- [x] **Add songs** from the player (search; Play now, Play next, Add to queue; the computer's music while playing there) — `ui/Player.kt` `PlayerSearch` — rules — **M3E (player):** `m3e/player/UpNext.kt` `AddSongsSheet`
- [x] **Lyric card sheet**: the line, Share as a lyric card — long press a lyric line — `ui/Player.kt` `LyricsPanel`, `ui/LyricTools.kt` `shareLyricCard` — rules — **M3E (player):** `m3e/player/Lyrics.kt` `LyricCardSheet`
- [x] **Year card menu**: Play top 50, Make a playlist, Save picture, Other years — long press the year card — `ui/YearCard.kt` — rules — **M3E (pages):** `m3e/extras/YearStory.kt` `YearCard`

Dialogs:

- [x] **Plugin question**: a plugin asks for text (OK/Cancel) or a file (the picker) — `ui/Overlays.kt` `PluginQuestion` — rules — **M3E:** foundation, `m3e/Plumbing.kt` `PluginQuestion` and `PluginNoticesEffect` (also plugin messages and library changes)
- [x] **Stop reading this folder?** — `ui/Settings.kt` `LibrarySettings` — rules — **M3E:** `m3e/settings/LibrarySettings.kt`
- [x] **Save as a preset** (EQ name) — `ui/Settings.kt` `SoundSettingsPage` — rules — **M3E:** `m3e/settings/SoundSettings.kt`
- [x] **Delete <playlist>?** (server note) — `ui/Pages.kt` `PlaylistScreen` — rules — **M3E (pages):** `m3e/pages/Playlist.kt`
- [x] **Refresh everything?** / **Sign out of <server>?** / **Stop keeping N songs?** / **Free <size>?** — `ui/Plugins.kt` — more "Sign in" sheet family — **M3E:** `m3e/extras/Sources.kt`
- [x] **Sign out of Apple Music?** — `ui/AppleMusicRow.kt` — rules — **M3E:** `m3e/extras/Sources.kt`
- [x] **Sign out of <source>?** (web sign-in) — `ui/WebSignIn.kt` `SourceAccount` — rules — **M3E:** `m3e/extras/Sources.kt` `SourceAccount`
- [x] **Alarm time** ("Wake me at", time picker; keys: time input) and **What wakes you** — `ui/AlarmPage.kt` — more "Alarm" — **M3E:** `m3e/extras/Alarm.kt`: Material's time input on the page, What wakes you as a sheet
- [x] **Find it by its sound** (AcoustID key, matches, apply) — `ui/Tools.kt` `IdentifyDialog` — rules — **M3E (pages):** `m3e/library/LibrarySheets.kt` `IdentifyDialog`
- [x] **File access**: "Let Needle change your music files?", "Nothing was changed", Play build's Android question — `ui/Tools.kt` (`rememberFileAccess`) — rules — **M3E:** `m3e/settings/FixLibrary.kt` `rememberFileAccess` (Material dialogs)
- [x] **Forget N songs whose file is gone?** — `ui/Tools.kt` `FixLibraryScreen` — rules — **M3E:** `m3e/settings/FixLibrary.kt`
- [x] **Move the other files to the trash?** (duplicates) — `ui/Tools.kt` `Duplicates` — rules — **M3E:** `m3e/settings/FixLibrary.kt`
- [x] **MusicBrainz release** pick and write — `ui/Tools.kt` `ReleaseDialog` — rules — **M3E:** `m3e/settings/FixLibrary.kt` `ReleaseDialog`
- [x] **Listening history import** (ListenBrainz | Last.fm, user name, Last.fm key) — `ui/Tools.kt` `ImportScreen` — rules — **M3E:** `m3e/settings/FixLibrary.kt` `ImportScreen`
- [x] **Color** (hue, colourfulness, lightness, hex) — `ui/Tools.kt` `ColorDialog` — rules — **M3E:** `m3e/settings/ThemeEditor.kt` `ColorDialog`
- [x] **fanart.tv picture picker** — `ui/Artists.kt` `FanartPicker` — rules — **M3E (pages):** `m3e/pages/Artist.kt` `FanartPicker`
- [x] **Web sign-in window** (its own activity: Finish sign-in, Close) and **Apple's sign-in window** (shared activities; keep them) — `ui/WebSignIn.kt` `WebSignInActivity`, `applemusic/AppleMusicSignInActivity.kt` — more "Sign in"

## 3. Settings

12 sections (`ui/Settings.kt` `SettingsSection`); Discord shows only in builds with Discord's library.
Plugins, Your computer, Sync and What's new open their own pages. Defaults are the core's
(`crates/needle-mobile/src/settings.rs`, `crates/needle-core/src/model.rs`) unless "(phone)" says the
value is kept on the phone only.

### 3.1 Library — `LibrarySettings`
- [x] Notices: "Needle may not read your music" with Allow; "Covers beside your songs" with Allow (Android 13+) — `ui/Common.kt` `MusicAccessNotice`, `FolderCoversAccess` — **M3E:** `m3e/settings/LibrarySettings.kt`
- [x] Music folders: each folder, its path, a bin (Stop reading … dialog). Footer "Needle reads them again each time it starts." — **M3E:** `m3e/settings/LibrarySettings.kt`
- [x] "Add a folder" (file picker; phone or SD card; Downloads has its own row) — **M3E:** `m3e/settings/LibrarySettings.kt`
- [x] "Use the Music folder" (only when missing) — **M3E:** `m3e/settings/LibrarySettings.kt`
- [x] "Use the Downloads folder" (only when missing; Android's picker cannot pick it) — **M3E:** `m3e/settings/LibrarySettings.kt`
- [x] Reading: "N songs in your library" / "Reading your music" with files read and new, wavy progress, "Read again" — **M3E:** `m3e/settings/LibrarySettings.kt`
- [x] "Forget songs that are gone" — default off — reading forgets songs whose file is gone or broken — **M3E:** `m3e/settings/LibrarySettings.kt`
- [x] "What makes an album": Tags (album artist and album) | Folder — default Tags — moves songs between albums at once — **M3E:** `m3e/settings/LibrarySettings.kt`
- [x] "Compilations as one album" — default on — compilation songs with no album artist are one Various Artists album — **M3E:** `m3e/settings/LibrarySettings.kt`
- [x] Tools: "Fix my library", "Import", "Back up the library" (saves `needle-library-<date>.db`) — **M3E:** `m3e/settings/LibrarySettings.kt`
- [x] "Look up lyrics and artists" (LRCLIB, fanart.tv) — default off — plus "What is sent" (explanation) — **M3E:** `m3e/settings/LibrarySettings.kt`
- [x] "Artist pictures" — default on — slow search on Wi-Fi, "N of M artists", "Check all now" (only with lookups on) — **M3E:** `m3e/settings/LibrarySettings.kt`
- [x] "Fewer lookups on mobile data" — default on — the picture search waits for Wi-Fi — **M3E:** `m3e/settings/LibrarySettings.kt`
- [x] "Your own fanart.tv key": Needle's / Yours, Save, Remove your key — **M3E:** `m3e/settings/LibrarySettings.kt`

### 3.2 Music servers — `ui/Plugins.kt` `MusicServers`, `ServerSection`
- [x] Each built-in server (Navidrome / Subsonic; there is no Jellyfin in today's Android app, though more "Sign in" names it): signed out, "Not signed in" row with "Sign in…" opening the server's own fields ("The whole address, with http:// or https://."), Sign in — more "Sign in" sheet — **M3E:** `m3e/extras/Sources.kt`
- [x] Server card: name, dot and state (Connected; Updating the song list… N so far; Can't reach the server; Bringing in covers…) — `ServerCard` — **M3E:** `m3e/extras/Sources.kt`
- [x] Stats tiles: Songs, Albums, Artists, Updated — `ServerStats` — **M3E:** `m3e/extras/Sources.kt`
- [x] "Bring in songs again", "Refresh everything" (question) — **M3E:** `m3e/extras/Sources.kt`
- [x] "On the server": the server's own switches (the core's list) — **M3E:** `m3e/extras/Sources.kt`
- [x] "On this phone": Kept offline (size, "Stop keeping all"), Played lately (size, "Free space") — `PhoneStorage` — **M3E:** `m3e/extras/Sources.kt`
- [x] "Sign out" (question; its songs leave the library) — **M3E:** `m3e/extras/Sources.kt`
- [x] Apple Music row: Sign in… (Apple's window), state ("Signed in · N songs · updated …", "Getting your Apple Music library…", not available lines with Try again), "Update now", the quality note (256 kbps AAC, cannot be kept), "Sign out" (songs stay marked missing) — `ui/AppleMusicRow.kt` — **M3E:** `m3e/extras/Sources.kt`

### 3.3 Playback — `PlaybackSettingsPage`
- [x] "Low data mode" — default off — smaller video pictures (only where videos are offered) — **M3E:** `m3e/settings/PlaybackSettings.kt`
- [x] "Crossfade" 0–12 s slider — default Off — songs overlap; albums stay gapless; resting line for songs that cannot — **M3E:** `m3e/settings/PlaybackSettings.kt`
- [x] "Smart mixes" — default on — fades where the music ends in whole bars (only with crossfade on) — **M3E:** `m3e/settings/PlaybackSettings.kt`
- [x] "Even out loudness": Off | Song | Album — default Off — ReplayGain tags — **M3E:** `m3e/settings/PlaybackSettings.kt`
- [x] "Wake up to music" → Alarm page, shows the time or Off (not on TV) — **M3E:** `m3e/settings/PlaybackSettings.kt`
- [x] "Quick Settings tile": Smart mix | Shuffle all | Sleep 30 min — default Smart mix (phone) (not on TV) — **M3E:** `m3e/settings/PlaybackSettings.kt`
- [x] "Open the player on play" — default off — **M3E:** `m3e/settings/PlaybackSettings.kt`
- [x] "Shuffle stays on" — default off — shuffle becomes a toggle; turning it off also turns shuffle off now — **M3E:** `m3e/settings/PlaybackSettings.kt`
- [x] "When the queue runs out": a search or rule (placeholder `rating >= 4`, live check, Save) — default empty = stop — **M3E:** `m3e/settings/PlaybackSettings.kt`
- [x] "Measure songs for radio" — default on — "N of M measured" — **M3E:** `m3e/settings/PlaybackSettings.kt`

### 3.4 Sound — `SoundSettingsPage`
- [x] "Equalizer" — default off — greyed "Off while Bit-perfect USB is on"; resting line — **M3E:** `m3e/settings/SoundSettings.kt`
- [x] Ten bands | Parametric — default Ten bands — **M3E:** `m3e/settings/SoundSettings.kt`
- [x] Presets as chips: your own (star) first, then Flat (default), Bass boost, Treble boost, Loudness, Vocal, Rock, Electronic, Classical, Spoken word… (the core's `eq_presets`); a change makes it "Custom". (There is no separate bass boost: it is a preset.) — **M3E:** `m3e/settings/SoundSettings.kt`
- [x] Ten band sliders, ±12 dB, drag or tap, half-dB steps; remote: OK holds a band, up/down move it — `EqualizerBands` — **M3E:** `m3e/settings/SoundSettings.kt`
- [x] Parametric bands: kind (Peak, Low shelf, High shelf, Low pass, High pass, Notch), frequency, gain, Q, on, remove, "Add a band" (max 20) — `ParametricBands` — **M3E:** `m3e/settings/SoundSettings.kt`
- [x] "Preamp" −12 to +6 dB — default 0 — **M3E:** `m3e/settings/SoundSettings.kt`
- [x] "Save as a preset", "Delete <preset>" — **M3E:** `m3e/settings/SoundSettings.kt`
- [x] "Load a headphone correction…" (AutoEq / Equalizer APO file), "Save EQ file…" — **M3E:** `m3e/settings/SoundSettings.kt`
- [x] "Crossfeed" — default off — **M3E:** `m3e/settings/SoundSettings.kt`
- [x] "Mono" — default off — **M3E:** `m3e/settings/SoundSettings.kt`
- [x] "Bit-perfect USB" — default off — Needle's own driver to a USB DAC, else Android's bit-perfect mixer; its state lines; "Let go while paused" — default off (phone); "Copy DAC details" — `ui/Usb.kt` `UsbBitPerfect` — **M3E:** `m3e/settings/SoundSettings.kt`
- [x] "Balance" — default Center — snaps to center near the middle — **M3E:** `m3e/settings/SoundSettings.kt`
- [x] "Effects from plugins": each effect on/off with its sliders — `ui/Plugins.kt` `PluginEffects` — **M3E:** `m3e/settings/SoundSettings.kt`

### 3.5 Appearance — `AppearanceSettings`
- [x] Look: theme cards Night (default), Midnight, Day, then your own themes — `ui/SettingsKit.kt` `LookCards` — pages "Settings › Appearance" (the drawing adds "Auto", which does not exist today) — **M3E:** `m3e/settings/AppearanceSettings.kt`: Day | Night | Midnight as a connected group, then your own themes as chips (no Auto)
- [x] Glass and Material are available in Appearance and the first-run guide. Glass is the default. TV keeps its existing interface.
- [x] "New theme", "Add a theme file" (from the desktop or needle.nnx.fyi/themes), "Edit this theme" (own theme only) — **M3E:** `m3e/settings/AppearanceSettings.kt`
- [x] Accent: Wallpaper (Android 12+), Gold (default), Red, Pink, Purple, Blue, Sky blue, Teal, Green, Orange; off with an own theme; line changes with Colors from the music — **M3E:** `m3e/settings/AppearanceSettings.kt`
- [x] "Colors from covers" — default on — album, playlist and artist pages — **M3E:** `m3e/settings/AppearanceSettings.kt`
- [x] "Colors from the music" — default off — the whole app takes the song's colours (`CoverTheme` in `ui/Root.kt`) — **M3E:** `m3e/settings/AppearanceSettings.kt`
- [x] "Mini player in the song's color" — default on — **M3E:** `m3e/settings/AppearanceSettings.kt`
- [x] "Player buttons" editor: the main row's buttons (Shuffle, Previous, Play/Pause, Next, Repeat) in order, the pill's tools (max 4, More always last), the heart; drag, tap to take off or put on, TalkBack move actions — `ui/PlayerButtons.kt` `PlayerButtonsEditor` — defaults: all five buttons; pill Lyrics, Up next, Play on, Sleep timer; heart on — **Material.** The shared editor supports tapping, dragging and TalkBack actions. More is in the player header.
- [x] Material remembers the shared player view and has separate artwork, Play and seek bar preferences.
- [x] "Buttons": Accent, Glass, Wide, Ring, Soft square, Trio — default Accent (old Round/Minimal/Expressive = Accent) — `ui/Player.kt` `ButtonStyles` (M3E's Play is the rule's morphing Play: say what this row becomes) — **Material.** Expressive, Circle, Tonal, Wide, Ring, Square and Grouped are available in Appearance.
- [x] "Beside play": Skip songs | 10 seconds — default Skip songs — **M3E:** `m3e/settings/AppearanceSettings.kt`
- [x] "Seek bar": Wave, Line, Thick, Shape — default Shape — also the mini player's progress (M3E's wavy seek: say what this row becomes) — **Material.** Wave is the default. Line, Thick and Waveform also apply to the folded mini player.
- [x] "Immersive cover" — default on — **Material.** Choose Immersive in Cover shape to fill the player artwork area.
- [x] "Moving covers" (cover.mp4/.webp/.gif, or the server's) — default on; under it "On mobile data" — default off (not on TV) — **M3E:** `m3e/settings/AppearanceSettings.kt`
- [x] "Video glow" — default on (phone) — only where videos are offered — **M3E:** `m3e/settings/AppearanceSettings.kt`
- [x] "Volume slider" — default off (always there while playing on the computer) — **M3E:** `m3e/settings/AppearanceSettings.kt`
- [x] "Song format" (FLAC 24/48 between the times) — default on — **M3E:** `m3e/settings/AppearanceSettings.kt`
- [x] "Swipe the cover to skip" — default on — **M3E:** `m3e/settings/AppearanceSettings.kt`
- [x] "Swipe up for Up next" — default on (phone) — **M3E:** `m3e/settings/AppearanceSettings.kt`
- [x] "Keep the screen on" — default off — then While the player shows | Only with lyrics — **M3E:** `m3e/settings/AppearanceSettings.kt`
- [x] Backdrop: "Cover behind the player" — default on; "Moving cover" — default on; "Softness" 20–120 — default 70; "Grain" 0–100 % — default None — **Material.** The Material background is optional. Softness and motion apply on Android 12 and later. Grain also works on older versions.
- [x] "Glass trial" — test builds only (`BuildConfig.TEST_LOG`, which the preview build has) — **M3E:** hidden in M3E
- [x] Compact, Comfortable and Spacious adjust song, album, artist, playlist and queue rows and library grid spacing.
- [x] "Mark where songs are from" — default on — small mark for server, Apple Music, plugin songs — `ui/Marks.kt` — **M3E:** `m3e/settings/AppearanceSettings.kt`
- [x] "Titles" font: Plain (core default), Poster, Fraunces, Instrument Serif, DM Serif Display, Space Grotesk, Bricolage Grotesque, Outfit, or a font file on the phone — `ui/Type.kt` `TitleFonts` (M3E ships Google Sans Flex: say what this row becomes) — **Material.** Material defaults to Google Sans Flex and includes the bundled heading families and file picker.
- [x] "Text" font: Plain, Inter, Atkinson Hyperlegible, Lexend, IBM Plex Mono, or a font file — default Plain — **Material.** Material defaults to Google Sans Flex and includes the bundled body families and file picker.
- [x] "Text size" 0.85–1.3 (Smaller, Usual, Larger, Largest) — default Usual — **M3E:** `m3e/settings/AppearanceSettings.kt`; `m3e/Theme.kt` scales the text by it
- [x] "Reduce motion" — default off — also follows Android's own setting (`ProvideReduceMotion`) — **M3E:** `m3e/settings/AppearanceSettings.kt`
- [x] "Vibration" — default on — play, pause, long presses, slider stops — **M3E:** `m3e/settings/AppearanceSettings.kt`
- [x] "Live lyrics" — default on — **M3E:** `m3e/settings/AppearanceSettings.kt`
- [x] Optional timed lyrics under the title in the expanded mini player. Without a timed line, show the artist.

### 3.6 Online services — `ScrobblingSettings`
- [x] Last.fm: Connect (browser; on a TV a QR code that signs in by itself; a build without a key asks for API key and shared secret), "I allowed it", "Open the page again" / "New code", Cancel; signed in: switch on/off, "Sign out of Last.fm" — **M3E:** `m3e/settings/OtherSettings.kt`
- [x] ListenBrainz: Connect with a user token, Sign in, Cancel; signed in: switch, "Sign out of ListenBrainz" — **M3E:** `m3e/settings/OtherSettings.kt`
- [x] "Why some listens were not sent" (reasons, latest listens) — `ScrobbleProblems` — **M3E:** `m3e/settings/OtherSettings.kt`
- [x] "Fix artist names" (Apple Music's spelling) — default on — **M3E:** `m3e/settings/OtherSettings.kt`
- [x] "N listens waiting to be sent", the last problem line; footer "Songs count once played past half, or four minutes." — **M3E:** `m3e/settings/OtherSettings.kt`

### 3.7 Discord — `DiscordSettingsPage`
- [x] "Show on Discord" — default on — "Discord is not on this phone" when missing; "How it works" — **M3E:** `m3e/settings/OtherSettings.kt`
- [x] "Listening to …": Song | Artist | Needle — default Song — **M3E:** `m3e/settings/OtherSettings.kt`
- [x] "First line" — default Artist; "Second line" — default Song; "Third line" — default Album (each with None where offered) — **M3E:** `m3e/settings/OtherSettings.kt`
- [x] "Look up covers" (iTunes) — default on; "Show the Needle logo" — default on — **M3E:** `m3e/settings/OtherSettings.kt`
- [x] "Show while paused" — default on; "Clear after" 5 min / 10 min / 30 min / 1 h / Never — default 10 min — **M3E:** `m3e/settings/OtherSettings.kt`

### 3.8 Plugins (page) — `ui/Plugins.kt`, `ui/PluginLink.kt`
- [x] Intro line, "Add Needle's plugins", "Add from a link…" (Look, the offer: name, version, from, permissions, unverified note, Add/Cancel; comes turned off), "Update now" — more "Sources and plugins" — **M3E:** `m3e/extras/Plugins.kt`
- [x] The list: name, Verified mark or "not from the Needle team" label, description or error, switch (moves at once, follows the plugin) — **M3E:** `m3e/extras/Plugins.kt`

### 3.9 Your computer — `ui/Connect.kt` (see 6)
### 3.10 Sync — `ui/Extras.kt` (see 6)
### 3.11 What's new — `ui/Docs.kt`

### 3.12 About — `AboutPage`
- [x] "Needle for Android", version, "no account, no ads, no tracking" — **M3E:** `m3e/settings/OtherSettings.kt`
- [x] In both styles, website builds include Updates. The Play and isolated preview builds omit it.
- [x] "Send crash reports" — default on — **M3E:** `m3e/settings/OtherSettings.kt`
- [x] "Log file" (share sheet), "Copy error report" — **M3E:** `m3e/settings/OtherSettings.kt`
- [x] "Website", "Privacy", "Help", "Welcome guide" (see it again) — **M3E:** `m3e/settings/OtherSettings.kt`

## 4. Player

`ui/Player.kt` unless named. calm2 Player is the base; pages has Record and Visual; more has Video and light.

Bar and mini player:
- [x] Mini player: cover, title, artist ("On your computer · …"), Video sign, Play/Pause, Next; tablet also Previous and Lyrics / Up next buttons; tap opens the player — `MiniPlayer`, `MiniPlayerBody` — bar — **Material.** The expanded mini player shows transport controls as space allows. The navigation cookie retains swipe-to-skip.
- [x] Swipe the mini player sideways to skip (thrown: the new song comes from the other side) — `skipSwipe` — bar ("Swipe the bar to skip") — **M3E:** foundation, `m3e/MorphBar.kt` (no throw-in from the other side yet)
- [x] Mini player progress in the seek style; the lyric line when on ("♪" keeps its room) — `MiniProgress`, `MiniLyrics` — bar — **Material.** The folded bar uses the selected seek style. The navigation cookie has a progress ring.
- [x] Bar keeps its height while a new list starts (1.5 s grace) — `ui/Root.kt` `hasSong` — bar — **M3E:** foundation, `NowPlaying.rememberHasSong`
- [x] Dock tabs today: Home, Library, Search (M3E adds Radio) — `ui/Dock.kt` — bar — **M3E:** foundation: four tabs with Radio

Layouts and motion:
- [x] Phone tall, short window, phone sideways, wide (tablet/open fold, pane beside), tabletop — `PlayerLayout` — calm2; wide — **M3E (player):** `m3e/player/Player.kt`: tall, short (compact), sideways and wide side by side; the pane; **M3E (wide):** `FoldPlayer` separates the media and controls at the hinge.
- [x] Open: slide up; close: Close button, Back, pull down (follows the finger, thrown or past a quarter closes) — `FullPlayer` — calm2 hero motion — **M3E:** foundation: hero motion open, Close, Back, pull down (past 140 dp or thrown)
- [x] Swipe up for Up next: the sheet rises under the finger and opens in place (setting) — `FullPlayer` — rules — **M3E (player):** `m3e/player/Player.kt`: pull up opens the Up next sheet (it does not rise under the finger)
- [x] Swipe the cover (or the immersive cover) sideways to skip (setting) — `PlayerCover`, `SkipSwipe` — rules — **M3E (player):** `m3e/player/Looks.kt` `coverSwipe` (Cover look; Record when the core cannot scratch)
- [x] Paused cover rests a little smaller; Reduce motion: crossfades — `PlayerCover` — calm2 — **M3E (player):** `m3e/player/Looks.kt` `CoverLook`; looks crossfade
- [x] Backdrop: blurred cover under its colour; flat colour on Android 11 or with the setting off — `PlayerBackdrop` — calm2 — **M3E (player):** `m3e/player/Player.kt`: a gradient in the song's colours, no blur (M3E.md Decisions: no glass)
- [x] Immersive cover (phone top; wide: top or left) — `ui/Immersive.kt` `ImmersiveCover` — rules (the cookie replaces it: say how) — **Material.** Immersive fills the available artwork area. The separate header and controls stay legible.
- [x] Moving cover over the still one (player, immersive, album page) — `ui/Immersive.kt` `MovingCover` — rules — **M3E (player):** `m3e/player/Video.kt` `MovingPicture`, in the player's cookie (album page: pages helper)
- [x] Keep the screen on (player / lyrics) — `KeepScreenOn` — rules — **M3E (player):** `m3e/player/PlayerUi.kt` `KeepOn`

The parts:
- [x] Top: Close (not in a fixed pane), Full screen (Video and Visualizer looks), More — `FullPlayer` — calm2 — **M3E (player):** `m3e/player/Player.kt` `PlayerTop`; Full screen sits on the Visual and Video looks
- [x] Title (one line, …), artist (each of several artists its own link; tap opens the artist; the source's artist for a source song), heart (can be hidden) — `SongTitle` — calm2 — **M3E (player):** `m3e/player/PlayerParts.kt` `TitleRow`
- [x] Heart: library favourite, or a like on a signed-in source; "Add the song to your library to keep its heart."; a video's heart is its song's; changes at once, put back on failure — `FullPlayer` — calm2 (toggle goes square) — **M3E (player):** `m3e/player/PlayerParts.kt` `rememberHeart` (SquareToggle)
- [x] Lyric line under the title; tap opens the lyrics — `LyricLine` — rules — **Material.** Tapping a timed lyric opens Lyrics. A wide player has a dedicated lyrics tab.
- [x] Seek bar: thin, thickens while held, time follows the finger, seeks on let go; times; format and bitrate between them ("AAC · 256 kbps"); long press the format badge shows the exact format — `SeekBar`, `ui/NeedleIcons.kt` `QualityBadgeText` — calm2 (speed shows between the times when not 1×) — **M3E (player):** `m3e/player/PlayerParts.kt` `WavySeek`, `Times`
- [x] Stop and network lines over the bar ("No connection. Needle tries again when it is back.", a source's sentence for 8 s) — `FullPlayer` — rules — **M3E (player):** `m3e/player/PlayerParts.kt` `StopLine`
- [x] Main row in the chosen order: Shuffle (toggle with "Shuffle stays on", else shuffles Up next once), Previous / Back 10 s, Play/Pause, Next / Ahead 10 s, Repeat (Off → All songs → This song) — `MainButtons`, `PlayButton` — calm2 — **M3E:** foundation, `m3e/player/PlayerParts.kt` `TransportRow` (also Beside play: 10 seconds)
- [x] Volume row: the phone's music volume in its steps, or the computer's — `VolumeRow` — rules — **M3E (player):** `m3e/player/PlayerParts.kt` `VolumeRow`
- [x] "Playing on your computer" chip; the computer's player and its tools only — `OnComputerChip`, `ui/Remote.kt` — rules — **M3E (player):** `m3e/player/PlayerParts.kt` `OnComputerChip`; tools that do not fit are left out
- [x] Wide card layout: the speaker in use on a pill at the foot — `SpeakerPill` — wide — **Material.** Large players include the current output shortcut. Play on remains available from More.

Looks (`BigLooks`, kept in `LibraryChoices.big_look`, default Cover; chosen in More's Look row):
- [x] **Cover** — `PlayerCover` — calm2 Player (cookie) — **M3E:** foundation: the cookie
- [x] **Record**: black record, cover as the turning label — `Disc`, `PlayerCover` — pages "Record look, with DJ mode" — **M3E (player):** `m3e/player/Looks.kt` `RecordLook`
- [x] **DJ mode** (always on in Record): finger on the record scratches the sound (1 turn = 1.8 s), lets go back to speed; the arm: tap or drag plays/pauses, swings with play/pause; TalkBack "Play"/"Pause"; only turns where the core cannot scratch (video, Apple Music, Bit-perfect USB) — `ui/RecordDeck.kt` `RecordDeckLayer` — pages Record look — **M3E (player):** `m3e/player/Looks.kt` `RecordLook` (scratch, arm tap, TalkBack Play/Pause)
- [x] **Lyrics**: words large and centred, the song small at the top — `BigLyrics`, `LyricsPanel` — calm2 Lyrics look — **M3E (player):** `m3e/player/Lyrics.kt` `LyricsLook`
- [x] **Visualizer**: bars (big look) / light with rays (full screen); Full screen button — `ui/Visualizer.kt` — pages "Visual look" (ring, the cookie breathes) — **M3E (player):** `m3e/player/Looks.kt` `VisualLook` (smooth mirrored ring, the cookie breathes), `FullScreen.kt`
- [x] **Video** (replaces nothing today; first in the Look row while a video plays): picture as card / edge / fill, tap for the whole video or fill again, still shown before the first frame, the paused frame kept, its line when the picture cannot show — `ui/Video.kt` `VideoStage` — more "Music video" (Video replaces Visual in the group) — **Material.** The video look has fit, fill and full screen modes.
- [x] Song | Video switch for an item that has both ("Video" chip, breathing dot while it gets ready, a failed switch goes back) — `ui/Video.kt` `VersionSwitch`, `VideoSign` — more "Music video" — **M3E (player):** `m3e/player/Video.kt` `VersionChoice`
- [x] Video kinds: Official video, Live, Performance, Video — `ui/Video.kt` — more "Music video" — **Material.** Source shelves label each supplied video with its kind. The playing item only exposes the song/video pair.
- [x] Video glow behind the player (setting) — `ui/Video.kt` `VideoGlow` — more "Music video" — **M3E (player):** `m3e/player/Video.kt` `VideoGlow`, switch in the Song or video sheet
- [x] Phone turned sideways opens the video full screen until it stands up again — `FullPlayer`, `VideoUi.fullBySide` — rules — **M3E (player):** `m3e/player/Player.kt`, `FullScreen.kt`
- [x] Video quality in More: Auto (with the height playing, "Low data"), each height — `VideoQualityRows` — rules — **M3E (player):** `m3e/player/Tools.kt` `VideoQuality` (in the Song or video sheet; More opens it)

Lyrics (`LyricsPanel`, `ui/LyricTools.kt`, `ui/LyricClock.kt`):
- [x] Live lyrics: the line sung lit, word by word where timed (karaoke); on the lyrics' clock with the core's shift; plain while the clock is not known — calm2 Lyrics look — **M3E (player):** `m3e/player/Lyrics.kt` `TimedLines`
- [x] Tap a line: play from it; scrolled by hand, stays 3 s then follows — rules — **M3E (player):** `m3e/player/Lyrics.kt`
- [x] Long press a line: lyric card (share as a picture in the cover's colours) — rules — **M3E (player):** `m3e/player/Lyrics.kt`
- [x] Translate / Translated toggle (kept on the phone, default off): each line's translation under it (ML Kit, model on Wi-Fi the first time; "Translating…", failure lines) — rules — **M3E (player):** `m3e/player/Lyrics.kt`
- [x] No lyrics: "Loading lyrics…", "Instrumental" / "No lyrics for this song", "Also look on NetEase", "Add and time them", "Turn on online lookups"; with lyrics: "Time these lyrics" — rules — **M3E (player):** `m3e/player/Lyrics.kt`
- [x] Time the lyrics page: Lines | Words, tap as each line/word starts, −0.2 s / +0.2 s, Line, Undo, Time from this line, paste lyrics, Save — `ui/Timing.kt` — rules — **M3E (player):** `m3e/player/Timing.kt`

Tools (pill: chosen tools, max 4, then More; a tool lights while on; a tool that does not work for this song is left out of the pill or rests with one line, `ui/Resting.kt`):
- [x] Lyrics (Showing / Hidden; on wide: opens/switches/closes the pane) — calm2 — **Material.** Playing, Lyrics and Up next switch the content of the same player.
- [x] Up next — calm2 Up next — **M3E (player):** `m3e/player/UpNext.kt`
- [x] Play on (lit while on a speaker or the computer) — rules — **M3E (player):** `m3e/player/Player.kt` `SongParts`
- [x] Sleep timer (lit while running) — more "A tool: Sleep timer" — **M3E (player):** `m3e/player/Player.kt` `SongParts`
- [x] Speed and pitch — calm2 Speed — **M3E (player):** `m3e/player/Tools.kt`
- [x] Equalizer (today it opens Settings › Sound) — pages "A tool: Equalizer" (a tool sheet in M3E) — **M3E (player):** `m3e/player/Tools.kt` `EqualizerBody`
- [x] A-B loop: first tap marks A, second B (too short: try again), third lets go; "Loop from …", "Looping … to …", "Loop off"; phone only; lights More while on — `FullPlayer` — rules — **M3E (player):** `m3e/player/Tools.kt` `loopStep`, `LoopBody`
- [x] Song | Video — more "Music video" — **M3E (player):** `m3e/player/Tools.kt` `SongOrVideoBody`
- [x] Time the lyrics — rules — **M3E (player):** `m3e/player/Player.kt` (opens the page)

Speed and pitch sheet (`ui/PlayTools.kt` `SpeedPitchSheet`, `ui/SpeedPresets.kt`) — calm2 Speed:
- [x] Speed 0.5×–2× slider and your own speed buttons (default 0.75, 1, 1.25, 1.5, 2; Edit: pick, −/+ 0.05, Remove, +, Done; 2 to 6 buttons, 1× stays) — **M3E (player):** `m3e/player/Tools.kt` `SpeedButtons`
- [x] Pitch −12 to +12 semitones — **M3E (player):** `m3e/player/Tools.kt`
- [x] "Keep the pitch" — default on; "Only for this song" — default off — **M3E (player):** `m3e/player/Tools.kt`
- [x] "Back to normal" (fades, keeps its place); off with Bit-perfect USB — **M3E (player):** `m3e/player/Tools.kt` (Reset)

Sleep timer sheet (`ui/PlayTools.kt` `SleepTimerSheet`) — more Sleep timer:
- [x] 15, 30 (default), 45 min, 1 hour, End of song, End of album — **M3E (player):** `m3e/player/Tools.kt`: 15, 30, 45, 1 h, Song and Album, plus a slider
- [x] "Fade out" over the last minute — default on — **M3E (player):** `m3e/player/Tools.kt`
- [x] "Shake to add 10 minutes" — default off (phone); a firm shake adds 10 min with a buzz — `SleepShake` — **M3E (player):** `m3e/player/Tools.kt`
- [x] Start · stops at <time>; while running: when it stops, Add 10 minutes, Turn off — **M3E (player):** `m3e/player/Tools.kt`

More sheet (`PlayerMoreSheet`; two columns on wide windows) — rules:
- [x] Song head: cover, name, stars (library song) or "Not in your library" — **M3E (player):** `m3e/player/More.kt`
- [x] Pills: Playlist, Radio, the album, the artist (or one pill per artist); source song: Add to library, the source's Radio — **M3E (player):** `m3e/player/More.kt`
- [x] Look row (Video, Cover, Record, Lyrics, Visualizer) — **M3E (player):** `m3e/player/More.kt`
- [x] Rows for tools not in the pill: Lyrics, Up next, Song/Video, A-B loop, Speed and pitch (with the speed), Equalizer, Full screen, Video quality, Sleep timer (minutes left), Play on (speaker in use) — **M3E (player):** `m3e/player/More.kt`
- [x] Rare rows: Edit tags / Keep on this phone / Stop keeping / Save to my music, Time the lyrics, Open in <source> (a video's page too), plugin commands — **M3E (player):** `m3e/player/More.kt` (`SongFileRows`, `songCommands`)

Up next (`UpNextSheet`, `UpNextPanel`, `ui/Reorder.kt`) — calm2 Up next:
- [x] Heading: "Up next", N songs · N videos, length when known; Shuffle (shuffles Up next; "Shuffled what is up next"), Add songs — **M3E (player):** `m3e/player/UpNext.kt` (also Repeat)
- [x] Up next rows jump to the song, mark the current item and respect the source badge setting.
- [x] Drag a handle to reorder (lift, others slide aside, auto-scroll near the edges) — **M3E (player):** `m3e/player/UpNext.kt` (ui/Reorder.kt logic and `DragHandle`)
- [x] Swipe a row away to remove it (no undo today; M3E may add one) — **M3E (player):** `m3e/player/UpNext.kt`: with Undo in the row's place for 5 s
- [x] Long press (or OK held): Move up, Move down, Remove; TalkBack actions the same — **M3E (player):** `m3e/player/UpNext.kt`
- [x] The computer's queue: no swipe, no reorder — **M3E (player):** `m3e/player/UpNext.kt`
- [x] "Nothing up next" — **M3E (player):** `m3e/player/UpNext.kt`

Gestures and hidden ways in (keep every one):
- [x] Pull down to close; swipe up for Up next; swipe cover/mini player to skip; DJ scratch; tap the video for whole/fill; long press a lyric line; long press the format badge; Record arm tap — **M3E (player):** tap to fit or fill added
- [x] Tablet side pane over the pages (Lyrics / Up next) from the floating player — `ui/Player.kt` `SidePane`, `Ui.pane` — wide — **Material.** The floating tablet player opens the selected tab directly. Back returns to the same library page.
- [x] Wide player pane: Up next | Lyrics tabs, Close the side pane; open/closed and tab kept on the phone (open on Up next the first time) — `PlayerPane`, `PaneChoice` — wide — **M3E (player):** `PlayerPane.kt` starts on Playing. Lyrics and Up next have a playback footer. Back returns to Playing.

## 5. Library and pages

Home (`ui/Pages.kt`) — pages "Home, at the top":
- [x] Greeting by hour (morning 5–11, afternoon 12–17, evening 18–21, night) — `greeting`
- [x] Start fast: up to 6 tiles (Favorites shuffled, Your station, two most-played albums, first two playlists with songs, then albums played last); even count; the playing tile marked; long press an album tile = album menu; quiet tiles while loading — `QuickStartGrid`, `QuickTile`, `quickStarts`
- [x] December: the big year card — `ui/YearCard.kt`
- [x] Shelves: Jump back in, New in your library (See all → Recently added), On repeat, On this day (1 and 5 years ago), Favorites; Artists you play most (See all → Artists) — **M3E (pages):** "Recently played" is Jump back in; plus Made from your music (your playlists)
- [x] Each source's Home shelves at the end, "Your own <source> Home, after you sign in" with Sign in…, the source's trouble line and Try again, auto retry when it asks to wait — `ui/Catalogue.kt` `sourceShelves`, `sourceTroubles`
- [x] Empty: "Your music, on your phone" / "Reading your music…" with Choose a music folder; "Add your own music" row when only a source has music — `HomeEmpty`, `AddOwnMusicRow`
- [x] Settings button (today a gear; M3E: the avatar) — pages Home — **M3E (pages):** the avatar

Library (`ui/Library.kt`) — calm2 Library; pages "Library, scrolled":
- [x] Title with "N albums · N artists · N playlists"; Settings gear (not with the side bar)
- [x] Pull down to read the music folders again (`PullToRefreshBox`)
- [x] Kind bar: All, Playlists, Albums, Artists, Songs, Genres, Folders (scrolls, edges fade, sliding light, TalkBack tabs) — `WordBar` — **M3E (pages):** a connected button group of four kinds (drawing); the rest are chips above it
- [x] Under a kind: count, order menu, Grid/List button or + — `KindLine`, `OrderButton`, `ViewToggle`
- [x] All: shelf (Favorites mosaic, History, Radio, then playlists); Recently added with See all; Explore your library tiles (Record crate, Genre map, In numbers, Your year) — `Overview`, `LibraryShelf`, `ExploreLibrary` — **M3E (pages):** no All kind: Favorites, Recently added, History, Radio and the Explore pages are chips above the kinds
- [x] Albums: Recently added / Title / Artist; Grid (3 across a phone) or List (kept on the phone) — `Albums`, `ui/LibraryViews.kt`
- [x] Artists: A–Z, Most played, Most songs, Newest; Only album artists; Hide Various Artists-only; Grid or List; A–Z bar (tap or slide) in name order, else quick scroll — `ui/Artists.kt` — **Material.** Tap or slide the alphabet strip in name order. Other orders use quick scroll.
- [x] Songs can be sorted by title or artist. Quick scroll shows the corresponding initial.
- [x] Playlists: count, +, "No playlists yet. Tap + to make one." — `Playlists`
- [x] Genres tiles; Folders rows (long press = folder menu) — `Genres`, `Folders`

Song rows and lists (`ui/Common.kt` `SongRow`, `ui/Design.kt`) — rules (lists stay lists):
- [x] Tap plays from there; long press or ⋯ opens the song menu; the playing row's title in the accent with the bars; track numbers on album pages (even width); wide pages add album and length; source mark; "Add to library" + for source rows; searched letters lit — **M3E (pages):** `m3e/library/Parts.kt` `SongRow`; the length shows on album pages
- [x] Rows come in one after another only on a page just opened (`entrance`); placeholders and shimmer while loading — **Material.** Album and playlist rows use the shared entrance animation. Placeholders shimmer with motion enabled.
- [x] Covers fly between grid, page and player (shared element) — `ui/Motion.kt` `sharedCover` — **Material.** Album tiles and rows share artwork with album pages. The navigation cookie expands into the player.

Selection (`ui/Selection.kt`) — rules:
- [x] Start from a song's menu "Select"; tap rows to add or take away; long press too; Back stops choosing — **M3E (pages):** rows toggle on tap and long press while choosing
- [x] Bar: count, Stop choosing, Play, Play next, Add to a playlist, More: Add to queue, New playlist from these, Edit tags, Keep on this phone (server songs; "Keeping N…", "N kept for listening offline")

Album, artist, playlist pages (`ui/Pages.kt`, `ui/Catalogue.kt`) — calm2 Album; pages Album/Artist/Playlist:
- [x] Album: cover colours, the header folds into a bar with the name, Back and More; EP or Album · year · length; Play, Shuffle, Add to a playlist; "Released …" foot; More by <artist>; "This album is no longer in your library."; no cover: Cover Art Archive lookup and the folder-cover notice
- [x] Album from a source partly in the library: the whole album in order, missing rows in place, "Add the rest to library", "Getting the rest of this album from …" — `ui/Catalogue.kt` — **Material.** The waiting state is shown while the source returns the rest of the album.
- [x] Artist: hero (wide picture, photo or made-up cover; logo; dark-logo check), Artist · N albums · N top songs; Play, Shuffle, Artist radio, Blend with another artist ("Listening for similar artists…", "No other artists are measured yet."); Latest release with Play; Top songs ranked; Albums; More from <source> with "Add these songs to library"; gone note — **Material.** An artist can have a photo, a wide banner and a wordmark. Downloaded logos inherit the theme foreground.
- [x] Playlist: mosaic or picture, Playlist / Smart playlist, count; Play, Shuffle, Edit; Put in order (handles, Done); remove a row; "Read-only on the server"; waiting account playlist "Loading songs…" with Try again; empty lines (smart, read-only, plain); "This playlist was removed." then back; export (m3u), choose picture, use songs' covers; delete
- [x] Wide pages: cover at the left with name and buttons beside it — `WideDetailHeader` — wide — **M3E (pages):** `m3e/pages/Detail.kt` `DetailHead` (from 700 dp)

Search (`ui/Pages.kt` `SearchScreen`, `ui/Search.kt`) — pages "Search":
- [x] Field "Songs, albums, artists, lyrics", Clear; results as you type; keyboard Search keeps the words in Recent
- [x] Kinds: All, Songs, Albums, Artists, Lyrics with counts (0 dimmed) — **M3E (pages):** a kind with 0 is left out rather than dimmed
- [x] All: top result card (Play, Shuffle or Play next), Songs (5) with All N ›, Albums, Artists, In the lyrics (the line with the words lit) — **M3E (pages):** covers first: the top result, Albums, Artists, then Songs and lyrics
- [x] Songs kind: count and Shuffle
- [x] Rules: rule chips put a rule in the field; while typing a rule, what can come next; a rule's error shown
- [x] Recent: words and opened results, × each, Clear (up to 8; 4 tiles wide) — **M3E (pages):** rows on every width
- [x] Browse: Genres | Decades (kept on the phone), All N ›; a decade puts its rule in the field
- [x] "On your server" results; one group per catalogue source (placeholders after 300 ms, "Nothing on <source> for this.", All N › / Fewer)
- [x] "Nothing for “…”" with tips

Radio (`ui/Radio.kt`) — pages "Radio":
- [x] Your station card (from the song played most lately, or anything), Start a radio station
- [x] Quick mixes: Shuffle all, Favorites, New to you, Your listening (→ History), Genre map
- [x] Stations from your favorites (one per most-played song); empty text — **M3E (pages):** rounded covers, not circles (circles are for artists)
- [x] Start radio from any song (song menu, More) — `ui/Design.kt` `startRadioFrom`; artist radio; a source's radio — `ui/Catalogue.kt` `sourceRadio` — **M3E (pages):** song menu, artist page, source pages

History and numbers (`ui/Listening.kt`, `ui/Explore.kt`) — pages "History":
- [x] Year card (big in December; small replay card for last year the rest of the year)
- [x] Listens: every listen as a song row with when; gone songs as plain rows; "What you play shows here." — **M3E (pages):** by day, the playing one's cover as the cookie
- [x] Numbers: Week / Month / Year / All time; listening time, plays, artists; By hour bars; Top songs, Top artists, Top albums
- [x] In numbers page: songs, albums, artists, hours; Quality (Lossless, Hi-res, Lossy, Low quality); Formats; Decades; Genres; Artists (tap opens); Without a cover; Low quality albums
- [x] Genre map: bubbles placed by sound (Lively/Calm, Dark/Bright), tap plays shuffled, Map / Cloud / Bubbles, By songs / By plays, More genres chips, the measuring note
- [x] Record crate: front album, the ones behind leaning, swipe to flip, tap opens

Year story (`ui/YearStory.kt`, `ui/YearStoryPages.kt`, `ui/YearStoryData.kt`, `YEAR-STORY.md`) — more "Year story":
- [x] Opens out of its card (Home, History, Library's Your year tile) and closes back into it — **Material.** The year card supplies the opening and closing bounds. Reduced motion uses a fade.
- [x] 7 pages: year intro, hours (odometer, day grid), months, top artist, top songs, your sound (bubbles you can throw), share card (Share, Save picture) — **Material.** The seven pages include interactive genre bubbles. Reduced motion keeps the genre chart.
- [x] Tap right two thirds next, left third back; hold pauses; pull down closes; bars, now-playing pill, Close; arrows beside it on wide screens; keys — **Material.** Now playing, touch gestures, wide arrows, arrow keys, Space and Escape are supported.
- [x] Plays the year's top songs only when nothing plays
- [x] Reduce motion version (fades, no confetti, no tilt) — **M3E (pages):** fades only

Fix my library, tags and covers (`ui/Tools.kt`) — rules:
- [x] Overview: "All N songs are in good shape." and a row per problem (extra copies, albums without a cover, albums missing year/tracks/album artist, no genre, no artist, no album, file gone, low quality)
- [x] Duplicates: keep the best copy (plays, stars, playlist places move), Keep this one, move others to trash
- [x] Covers: find N covers online (Cover Art Archive)
- [x] Albums: Look it up on MusicBrainz, Look up all (progress, Stop, tick, Write N albums)
- [x] Tidy (not in the Play build): N files to move, Move the files, Undo the last tidy
- [x] Tag editor with backups and Earlier versions; Find it by its sound (AcoustID) — **M3E (pages):** `m3e/library/LibrarySheets.kt`
- [x] Import: iTunes / Apple Music / MusicBee XML, Spotify data zip, an .m3u/.m3u8, Last.fm or ListenBrainz history
- [x] Back up the library (Settings › Library)
- [x] Theme editor: name, Starts from Night/Midnight/Day, 11 colours (Page, Bars, Cards, Raised cards, Text, Quiet text, Accent, Text on the accent, Lines, Soft lines, Warnings) with Reset, Save and use it, Export…, Delete

Colour and covers — calm2 rules:
- [x] Cover colour schemes for album, artist, playlist pages and the player (`ui/CoverColors.kt` `CoverTheme`, `CoverBackdrop`) — **M3E (pages):** pages done (`CoverTheme`); the player is the player helper's
- [x] Made-up covers (gradient and letter, same hash as desktop), mosaics, video-cover band trimming — `ui/Common.kt` `MadeUpCover`, `Mosaic`; `ui/Trim.kt`
- [x] Wanted covers fetched first for the rows on screen — `ui/Pages.kt` `WantCovers` — **Material.** Playlists and Up next prioritize visible cover requests.

## 6. Sources, plugins and sign-ins

- [x] Local folders: add, remove, Music, Downloads, SD card; rescan at each start and on pull; "Forget songs that are gone" (see 3.1) — more "Sources and plugins" — **M3E:** `m3e/settings/LibrarySettings.kt`
- [x] "Open with Needle" for a music file: plays it and adds it (a copy when it has no path) — `MainActivity.openFrom` (shared, but the M3E root must open the player on `openPlayer`)
- [x] Navidrome / Subsonic (built-in servers): sign in, status, stats, refresh, server switches, phone storage, sign out (see 3.2) — more "Sign in" — **M3E:** `m3e/extras/Sources.kt`
- [x] Server songs: Keep on this phone, Stop keeping, Save to my music (into the first music folder) — `ui/Selection.kt` `keepOffline`, `saveToMusic`; `ui/Resting.kt` `fileRows`
- [x] Server playlists: read-only mark, changes that go to a copy, server delete note
- [x] Apple Music: sign in in Apple's window, library sync, Update now, sign out (see 3.2); its songs play in its web player (shared: `applemusic/`) — **M3E:** `m3e/extras/Sources.kt` `appleMusicItems`
- [x] Plugins: Needle's own, from a link (look first, comes off), Update now, on/off, page, permissions, commands (page and song menus), lyrics finder (NetEase), sound effects, plugin questions (text or file) — `ui/Plugins.kt`, `ui/PluginLink.kt`, `ui/Overlays.kt` — **M3E:** `m3e/extras/Plugins.kt` (the page's part; song-menu commands are the pages' helper)
- [x] Web sign-in (YouTube Music plugin's Google sign-in): Sign in…, the window, Finish sign-in, the Google risk line, "Signed in", Playlists Sync now and sync line, Sign out — `ui/WebSignIn.kt` `SourceAccount`, `WebSignIns` — more "Sign in" — **M3E:** `m3e/extras/Sources.kt` `SourceAccount`; not tried: no real YouTube request was made
- [x] Source music in the app: Home shelves, Search groups, source album/artist/playlist pages, videos, Add to library, "Open in <source>", source radio, likes — `ui/Catalogue.kt`, `ui/Sources.kt`
- [x] Your computer: intro, Scan the QR code (ML Kit scanner), or its address, Connect; connected: what plays, Previous, Play/Pause, Next, volume, Play here, Send to the computer, Search your computer (Play here / Play on the computer), Disconnect; the phone shows the computer's player when it plays — `ui/Connect.kt`, `ui/Remote.kt`, `NeedleApp.remote` — more "Connect to your computer" — **M3E:** `m3e/extras/Connect.kt` (Play here | On the computer as a connected group)
- [x] Sync: passphrase (12+), Save a sync file, Read one, the report line — `ui/Extras.kt` `SyncScreen` — rules — **M3E:** `m3e/extras/Connect.kt` `SyncScreen`
- [x] USB DAC: Bit-perfect USB (see 3.4) — `ui/Usb.kt`, `UsbDriver.kt` (shared) — **M3E:** `m3e/settings/SoundSettings.kt`
- [x] Free space: Played lately → Free space; Kept offline → Stop keeping all (see 3.2) — **M3E:** `m3e/extras/Sources.kt` `PhoneStorage`
- [x] Messages from the core and plugins (`takeNotices`: message, library changed, question) every 0.7 s — `ui/Overlays.kt` (the M3E root must run it)

## 7. System parts that must keep working

Mostly shared code. Check each once under the new app id `fyi.nnx.needle.m3e`.

- [x] Notification and lock screen player, Bluetooth buttons; its custom buttons follow the chosen player buttons (Shuffle, Repeat, Favorite) (shared) — `PlaybackService.kt`
- [x] Android Auto: library browse (Recently added, Albums, Playlists, Favorites…), search, play (shared) — `PlaybackService.kt`, `res/xml/automotive_app_desc.xml`
- [x] Voice search "play X on Needle" (`MEDIA_PLAY_FROM_SEARCH`) (shared) — `MainActivity.openFrom`
- [x] Widgets: Now playing (4 sizes), Recently added, Playlists, My radio, Listening (opens History through the `fyi.nnx.needle.open` extra) (shared; the M3E root must take `Ui.openRoute`) — `Widgets.kt`. Their names say "Needle: …"; beside the normal app both sets show — **M3E:** the root takes `Ui.openRoute` (foundation); widget labels say "Needle M3E: …"; not checked on a device
- [x] Quick Settings tile: Play/Pause, else the tile's choice; long press opens Settings › Playback (`QS_TILE_PREFERENCES` → `Ui.openRoute`) (shared) — `Tile.kt` — **M3E:** the root takes `Ui.openRoute` (foundation); not checked on a device
- [x] Alarm: exact alarm, days, fade in, Snooze 10 min / Stop notification, set again after a restart; page asks to "Allow alarms" (shared; page is UI) — `Alarm.kt`, `ui/AlarmPage.kt`
- [x] Shake to add 10 minutes (shared) — `ui/PlayTools.kt` `SleepShake`
- [ ] Wear OS link: now playing to the watch, watch presses (shared) — `WearLink.kt`, `NeedleWearService`. **The watch app is `fyi.nnx.needle`; Wear's data layer pairs only apps with the same id and key, so Needle M3E will likely not reach the watch. Say so; do not rename the watch app.** — **M3E:** foundation: confirmed from the code (the watch app id is `fyi.nnx.needle`); no fix, as decided
- [x] Discord status (shared) — `Discord.kt`, core `discord.rs`
- [x] Scrobbling to Last.fm and ListenBrainz (shared)
- [x] Audio focus, pause when headphones come out (shared) — `AudioFocus.kt`
- [x] Reading notice (live update on Android 16) (shared) — `ScanNotice.kt`
- [x] Covers for lock screen / Auto (`${applicationId}.artwork`) and the file provider (`${applicationId}.files`) (shared) — **M3E:** foundation: checked in the merged manifest (`fyi.nnx.needle.m3e.artwork`, `.files`)
- [x] Crash reporting: Kotlin crashes written beside the core's, sent next start when on, never from an emulator (shared) — `CrashCatcher.kt`
- [x] Share sheets: lyric card, log file, year picture (shared helpers)
- [x] Permissions asked at start (music, notifications); "All files access" only when editing tags or tidying; pictures and videos for covers beside songs; exact alarms — `MainActivity.askPermissions`, `ui/Common.kt`, `ui/Tools.kt` — **Material.** The welcome guide handles startup permissions. Editing, alarms and cover access use their own prompts.
- [x] First run: the welcome guide (Start, Where is your music? Music / Downloads / another folder / Navidrome or Subsonic / my computer, Make it yours with Colors from the music, Start listening, Skip). M3E has its own data folder, so it starts empty and shows this — `ui/Welcome.kt` — **M3E:** the root shows the welcome host on first start with no music (`rememberWelcoming`); the guide itself is a placeholder; the guide is built in `m3e/extras/Welcome.kt`; finishing or skipping sets `welcomed`
- [x] Splash: the record turns, grows and fades into the app (none with reduce motion) — `MainActivity.onCreate`
- [x] System bars follow the page's light or dark (`lightBars`) — `MainActivity.systemBars` — **M3E:** foundation: `m3e/Theme.kt` sets `lightBars`
- [x] **Update check OFF**: no daily check (`NeedleApp.onCreate`, the non-Play block), no "Needle X is out" message, no Updates group in About (`ui/Extras.kt` `UpdatesRow`), never download or install the normal Needle APK — **M3E:** foundation: NeedleApp daily check and About Updates gated on `BuildConfig.M3E`; the M3E manifest drops `REQUEST_INSTALL_PACKAGES`
- [ ] Test-build extras stay test-only: Glass trial, Video facts on long press, frame log (`BuildConfig.TEST_LOG`, true in `preview`)

## 8. Device kinds

- [x] Phone: the dock and the full player as above — calm2, bar
- [x] Tablet: side bar today (search field; Home, Radio, Songs, Albums, Artists, Folders; Collections: Favorites, Recently added, Listening history; Playlists with +; Add music folder, Fix my library, Import, Settings; folds to icons under 840 dp) — `ui/SideBar.kt` — wide (M3E: the navigation rail, the avatar at its foot; keep every place the side bar reaches) — **M3E (wide):** `m3e/adaptive/Shells.kt` `NavRail`: Fixed rail from 600 dp with direct access to Settings and a Browse menu for additional destinations.
- [x] Tablet: floating player (max 820 dp) and side pane; player pane from about 1000 dp; pages as a sheet beside the bar; grids by width (`gridColumns`); settings in two panes; list headers with Play/Shuffle beside the side bar — `ui/Dock.kt` `FloatingPlayer`, `ui/Adaptive.kt`, `ui/Screens.kt` `ListHeader` — wide — **Material.** Material uses the side rail, floating controls with direct player tabs, a persistent player from 1000 dp, and two-pane Settings.
- [x] Foldable open flat: laid out by width; no restart on fold (the activity takes the size change) — `ui/Root.kt` — wide "Open flat" — **M3E (wide):** Continuous flat displays use the full width. Only bent or separating hinges split the window.
- [x] Foldable half open, book: library left of the crease, player fixed at the right (never closes), Back goes to the pages — `ui/Fold.kt` `rememberHinge`, `ui/Root.kt` `book` — wide — **M3E (wide):** as drawn: the tab's first page left with the morphing bar over it only; a page opened there opens at the right; with nothing opened the right half is the player pane (the bar then hides its cookie); Back closes the right half's pages
- [x] Foldable half open, tabletop: pages above the crease, bar below; player picture up, controls down — `ui/Root.kt` `tabletop`, `PlayerLayout.Tabletop` — wide "Half open on a table" — **M3E (wide):** `TabletopDeck` places playback below the library. `FoldPlayer` uses the upper region for art, lyrics, video or the queue.
- [x] Android TV (stays on today's UI in M3E: `MainActivity` must send a TV to the old root): TV Home (hero album behind, shelves Jump back in, New in your library, On repeat, On this day, Favorites; Play, Shuffle) — `ui/TvHome.kt`; side bar folded, opening over the page; remote focus layers, first focus on Play, rings, held arrows speed up, text boxes open on OK, focus kept under the player — `ui/TvFocus.kt`, `ui/Root.kt`; TV-only: Last.fm QR sign-in, no Alarm and tile group, no moving covers on mobile data, videos play as sound; TV banner and leanback launcher (manifest) — **M3E:** foundation: `MainActivity` sends a TV (leanback) to the old root; not seen on a TV
- [x] Keyboard and remote on phones and tablets: the same focus rules, EQ bands by keys, year story keys — `ui/TvFocus.kt` — **M3E (wide):** Space plays or pauses anywhere (when nothing took the key); the full player takes the keys when it opens: left and right go back or on 10 s, up or down step into its buttons. Up and down adjust focused EQ bands. Left and right change story pages and Escape closes the story.
- [ ] 32-bit (armeabi-v7a, its own APK with `-PneedleAbis=armeabi-v7a`): rule pages capped at 5,000 songs, plugins' heavy work refused under 3 GB, low-RAM phones get solid surfaces — `ui/Screens.kt` `RuleCap`, `NeedleApp` `setDeviceMemory`, `ui/Glass.kt`
