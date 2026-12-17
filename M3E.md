# Needle M3E

Material is a style inside Needle on phones, tablets and foldables. Glass remains the default.
The welcome guide and Settings › Appearance › Style choose the interface. The isolated preview
uses the previous M3E test package so it can update that app without touching production.
The owner approved the drawings in `design/m3e/` (open the
`.html` files in a browser; the PNGs are the same pages).

Branch `m3e` (from `origin/main` at 2.1.2). Never merged into `main` or a release branch unless the owner
says so. No push, no publish, no Play or website upload.

## The drawings

| File | What |
|---|---|
| `m3e-calm2.html` (`needle-m3e-calm2-1..3.png`) | The base look: Home, Library, Album, Player (Cover), Speed sheet, Lyrics look, Up next, Player light, the hero motion, and the list of polish rules |
| `m3e-miniplayer.html` (`needle-m3e-mini-1.png`) | Plan 1, the **morphing bar** (picked). Ignore plans 2-4 |
| `m3e-pages-real.html` (`needle-m3e-pages-real-1..3.png`, `needle-m3e-polish-player.png`) | The 12 main pages with a real-looking library: Home, Library scrolled, Search, Radio, Album scrolled, Artist, Playlist, History, Record look, Visual look, EQ sheet, Settings › Appearance |
| `m3e-more.html` (`needle-m3e-more-1..3.png`) | Music video, year story (hours, top artist), Sleep timer sheet, Alarm, Connect, Sources and plugins, Sign-in sheet, light Home / Library / Album / Player |
| `m3e-wide.html` (`needle-m3e-wide-1..2.png`) | Tablet landscape, foldable open flat, foldable half open |

Where the drawings and this file differ, the later drawing wins (`m3e-pages-real` and `m3e-more` over
`m3e-calm2`). Pages not drawn follow the same rules and the nearest drawn page.

## The rules (the owner rejected everything louder; keep them)

1. **One family of shapes.** Rounded rectangles on Material's corner scale (16-18 dp small covers, 28 dp
   cards and big covers), circles for artists and round buttons. No decorative `MaterialShapes` on content.
2. **The cookie means "what's playing".** Only the playing song's cover is ever drawn as a cookie (12-lobe
   cookie): in the bar, the player, Up next, History, the Record look's label, the Visual look. Nothing else.
3. **Shapes move only when touched**, except the Visual look (the cookie's lobes breathe with the bass).
   Buttons squash about 4 % on press. Play is a rounded square while playing and round when paused. Toggles
   (heart, shuffle, repeat, day chips, DJ) go square when on. The open tab's pill grows from the middle.
4. **Colour from the music.** Each album, artist and playlist page takes its cover's colours as a full tonal
   scheme (materialkolor is already a dependency). The bar and the cookie keep the playing song's colours.
   One strong colour per area, usually Play. Light and dark are both designed (Expressive's colour is richest
   in light); no pure white surfaces in light.
5. **Type.** Google Sans Flex (OFL, ship it in the app), one title per page at 30 sp, tabular numbers for times
   and counts. The year story's big numbers use the font's wide axis.
6. **Lists stay lists.** Settings are short groups of segmented rows, each row with the same round icon;
   switches show a check when on.
7. **The morphing bar.** A floating toolbar (Home, Library, Search, Radio) with the playing cookie and its wavy
   progress ring beside it. When a page scrolls down, the tabs fold into the open tab's icon and the cookie
   stretches into a mini player (cookie, name, artist, Play, wave). Scroll up or tap the icon to unfold. Swipe
   the bar to skip. It changes shape only when scrolling starts, never mid-tap, at most once per scroll.
   Settings open from the avatar on Home.
8. **Player.** The cover in the cookie. A small connected group Cover / Record / Lyrics / Visual at the top
   (Video replaces Visual when the song has a video). The same title row on every look (title, artist ·
   album, heart). Wavy seek with times under it (the speed shows between the times when not 1×). Big
   morphing Play with prev/next. A tools bar (lyrics, Up next, speed, EQ, sleep, speakers): a tool lights up
   (filled, rounded square) while it is on (speed not 1×, EQ on, timer running). Every tool opens the same
   sheet: title and switch, one big value, Reset at the top, then the control.
9. **One hero motion.** Tapping the cookie grows it into the player's cover (spring, slight turn, small
   overshoot); swipe down runs it back. Everything else moves quietly; colours never bounce. Reduce motion =
   crossfades.

Polish rules from the drawings: haptic ticks on toggles and slider stops; row press = soft rounded fill, not
an edge-to-edge ripple; pages fade out under the toolbar; the playing item in grids and lists is marked
(accent edge, bars badge, accent title); chip rows that do not fit fade out at the edge (never a cut-off
sliver); connected button groups always fit their width; every control at least 48 dp; Play 104 × 76 dp.

## Bigger screens

- A fixed rail from 600 dp keeps the four tabs and Settings visible. Browse opens a menu of shortcuts.
  On medium windows the floating player opens a single player. From 1000 dp the player stays beside
  the page. Playing, Lyrics and Up next share one area with a single set of playback controls.
- A fully open, continuous display follows the same width rules. A separating vertical hinge puts
  navigation and browsing on the left, and detail or playback on the right. The expanded player
  keeps the artwork and controls on opposite sides.
- In tabletop posture the library sits above the hinge with playback below. Expanding the player
  replaces the library with artwork, video, lyrics or the queue. The controls stay below.
- Android TV: **not decided by the owner.** Until they do, the TV keeps today's TV UI in this build
  (`TvHome.kt`, `TvFocus.kt`), unchanged.

## Isolated preview identity

- Installs beside Needle: application id `fyi.nnx.needle.m3e`, name "Needle M3E", its own launcher icon
  tint, version name `<current>-m3e`.
- In `apps/android`, build the isolated test APK with
  `./gradlew :app:assemblePreview -PneedleM3e=true`. It uses the debug key. Without the flag,
  the regular Needle identity applies. Both identities use the same style switch.
- **Self-update off**: it must never offer, download or install the normal Needle APK.
- Wear, widgets, the notification, Android Auto, Discord and scrobbling keep working through the shared
  code. If one cannot work under another application id (for example Wear's data layer), say so; do not
  rename the other app.

## Architecture

- MainActivity selects the UI from the saved style. The Material screens live in
  `fyi.nnx.needle.m3e`. The original Material components remain available to Android TV.
- Reuse the non-visual code: `NeedleApp` state, `PlaybackService`, the core bridge, the lyrics clock, cover
  colours, year-story data, sources and plugins, the Reorder logic.
- Keep edits to existing files tiny (a switch in `MainActivity`, Gradle identity, the update check), so the
  branch can be rebased onto each new `main` release.
- Material 3 `1.5.0` stable or newer (the app is on `1.5.0-alpha29`). Use the real Expressive components:
  `MaterialExpressiveTheme`, `MotionScheme.expressive()`, button groups, toggle buttons, wavy progress,
  floating toolbars (expand/collapse on scroll), flexible app bars, segmented list items,
  `WideNavigationRail`, the time picker. `MaterialShapes` (for the cookie) and `LoadingIndicator` are
  still experimental; allowed.

## Decisions where the drawings and today's app differ

Made by the coordinator from `M3E-FEATURES.md`; the app's behaviour wins unless written here.

- **Tabs:** four, as drawn (Home, Library, Search, Radio). Today's dock has three; Radio becomes a tab.
- **Theme row:** today's choices (Day, Night, Midnight, your own themes). There is no "Auto"; the drawing's
  Auto is dropped. An own theme's accent and the Accent row give the seed colour of the app's tonal scheme
  (Gold, the default, is the amber of the drawings).
- **Material appearance.** Cookie artwork, the expressive Play button, wave progress and Google Sans Flex
  are the defaults. Material keeps its own selections for cover shape, Play style, seek style,
  title and body fonts, and whether to show background artwork. The editor, button order, moving
  background, softness and grain values are shared. Glass trial stays in the Glass preview.
- **Kept and restyled:** Accent, Colors from covers, Colors from the music, Mini player in the song's color,
  the Player buttons editor (it picks the tools bar's tools and the main row), Player view (Cover, Record, Lyrics or Visual), Beside play, Moving covers, Video glow, Volume slider, Song format, the swipe
  settings, Keep the screen on, Rows, Mark where songs are from. Every other setting stays as it is.
- **DJ mode** stays as today: always on in the Record look, no switch. The drawing's DJ chip is dropped.
- **Equalizer:** no separate Bass boost slider (bass boost is a preset). The presets are the core's list
  (your own first, then Flat, Bass boost, Treble boost, Loudness, Vocal, ...) as a chip row that fades at the
  edge; a change makes it "Custom". The rest of the sheet is as drawn.
- **Sign-in:** Navidrome and Subsonic (there is no Jellyfin; the drawing's caption is wrong).
- **Up next:** swiping a song away gets an Undo (new, UI only), as drawn.
- **The M3E root takes over the current root's plumbing:** pages asked for from outside (the Listening widget,
  the tile's long press), opening the player for "Open with", plugin questions and messages, the error bar,
  selection mode, and restoring the page stacks after Android stops the app. Tap the open tab again to go back
  to its first page.
- **Hidden gestures all stay** (see `M3E-FEATURES.md`): long presses on lyric lines, the format badge, Start
  fast albums, folders, Up next rows and the year card; swipe to skip; swipe up for Up next; tap the video for
  whole or fill; sideways for full-screen video; the three-tap A-B loop; shake for 10 more minutes.
- **Known limits of a separate app:** it has its own data folder, so it starts with an empty library and the
  welcome guide; and the Wear app pairs only with `fyi.nnx.needle`, so the watch will not reach Needle M3E.

## The feature checklist

`M3E-FEATURES.md` lists every feature, route, sheet, settings section and player tool of today's Android
UI. Each helper ticks its lines from the code when the M3E UI has them, and names any it could not do.
