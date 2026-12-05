# Your year in music (the year story)

The owner approved this design on 2026-12-04 ("this is good, go"). It replaces the old year screens
on every app. The drawing is the spec: `design/year-story.html`. Open it in a browser. It runs:
tap the phone to step through, hold to pause, pull down to close, and use the "Worst case" switch.
Where this file and the drawing differ, the drawing wins for looks and motion, and this file wins
for data and behaviour.

## What the person sees

### The History card (entry)
- **Computer (Windows, Linux, Mac):** a wide card at the top of History, 172 px high, radius 20.
  Off-black `#0f0d0c`, a slow aurora in three colours from the year's covers, film grain at 6%,
  a huge outlined "2026" at the right (196 px, 1.5 px stroke at 22% white), three covers fanned in
  the middle, the title "Your 2026 in music", the line "412 hours. Most played: Mara Quinn", and a
  "Play your year" button. A thin amber light runs around the edge once and a light sweep crosses
  "2026" once, when the card first shows in a session and again when the pointer enters. After
  that the card rests: only the aurora drifts (40 to 60 s loops, paused when off screen or when the
  window is not focused). With a mouse, the covers fan out on hover (0.3 s ease-out) and a soft
  light follows the pointer.
- **Phone and tablet:** the same card in 84 to 88 px height: a 2x2 cover mosaic, the title, "412
  hours", and a round play button. No looping motion on it.
- Long press (phone) or right-click (computer) on the card: Play top 50, Make a playlist, Save
  picture, and Other years (when there are older years). These were the old year page's actions.
- Which dates and which card (owner, 2026-12-04): the story counts **1 January to 30 November**
  (`year_story::story_range`), so it stays the same all December while people share it. The
  months chart has 11 bars (January to November) and the day grid covers those 334 or 335 days
  ("Music on 341 of 334 days" is impossible: use `days.len()` for "of N days").
  - **December:** the big card on Home and at the top of History, for this year
    (`home_year`, `year_card_big() == true`).
  - **1 January to 30 November:** no card on Home. History shows a **small replay card** for last
    year's story (`review_year` / `default_year`, `year_card_big() == false`): one row, about
    64 px high, with the 2x2 cover mosaic (or a small outlined "2026"), "Your 2026 in music", and a
    round replay button; tapping it opens the same story (growing out of the small card). Its
    long-press / right-click menu is the same as the big card's. No looping motion on it.

### The story (7 pages)
Opens by growing out of the History card (a shared-element / container transform, 0.45 s,
`cubic-bezier(.32,.72,0,1)`), and closes by shrinking back into it (0.38 s). Full screen on phones.
On a computer it is a column in the window: height = window height minus 64 (at most 900), ratio
9:19.5, a dark scrim behind it with the current page's colours, 44 px arrow buttons beside it.

Top: 7 progress bars, then a now-playing pill (cover, song, artist) on the left and a close X
(44 x 44 hit area) on the right. The year's top songs play under the story (start the story's
own queue only if nothing is playing; if music is playing, leave it alone). The pill shows the
song that plays and changes width with a spring when the song changes.

| # | Page | Main move | Lasts |
|---|------|-----------|-------|
| 1 | "2026" over two rows of the year's covers drifting in opposite directions (30 px/s, turned -8 deg, 35% opacity, faded edges). Caption "Your year in music". | Each digit rises out of a mask (0.8 s, ease-out, delays 80/160/220/260 ms), caption words rise after. | 3.6 s |
| 2 | "You listened for", hours as a big number, "hours of music", "That is 17 days of music.", chips "3,218 plays" and "846 new songs", then a grid of every day of the year (53 x 7 small squares, amber by how much you listened), "Music on 341 of 365 days". | The hours roll like an odometer (right digit spins most, 1.8 s, `cubic-bezier(.16,1,.3,1)`), the day grid fills week by week (8 ms per week). | 4.6 s |
| 3 | "You listened most in August." and 12 month bars, the top month in amber with a tag "54 hours". | Bars reveal with a clip from the bottom (0.7 s ease-out, no overshoot), the top month last, then the tag pops. | 4.4 s |
| 4 | "Your top artist", a round photo inside a ring of turning text "TOP ARTIST 2026 •", the name, "41 hours, 612 plays". | Photo springs in from 60%, the name rises word by word out of masks. Name size 38/28/22 px by length, at most 3 lines. | 4.6 s |
| 5 | "Your top songs", 5 rows. Number 1 is bigger, a record slides 24 px out of its cover and turns (1.8 s per turn), small equaliser bars. Others show their play counts. | Rows fly in from the right with a slight turn, number 1 first and furthest. | 4.8 s |
| 6 | The sound line (from the core, for example "Mostly hardcore, mostly after 11 pm.") over bubbles, one per genre, size by share. Foot line "Your busiest hour was 1 am." | Bubbles float in and settle. You can grab and throw one; the others move away. | 6.5 s |
| 7 | The share picture as a card, with Share and Save picture buttons (48 px high). | The card lands with a spring from a turned position; confetti bursts from behind its top edge on the frame it lands; one light sweep crosses it. It tilts with the device (phones, small range) or the pointer (computers). | stays |

Page colours: each page has three colours from its own cover or artist photo (the core gives
them). The colours change smoothly between pages (0.9 s). The aurora is one layer for the whole
story, not one per page.

### Gestures and the clock
- One clock drives each page: the progress bar's animation. When it finishes, the next page shows.
  The last page stays until closed.
- Tap the right two thirds: next page (on the last page: close). Tap the left third: back.
- Hold (180 ms): pause everything (bar, page animations, physics, confetti, the music keeps
  playing), and fade the bars and the top row out (0.2 s). Let go: everything resumes.
- Pull down: the story follows the finger 1:1 (scale `1 - min(y,400)/2000`, corners round up to
  28 px over the first 120 px), the History page behind un-dims. Close when the pull passes 22%
  of the height or the release speed is above 0.5 px/ms; else spring back (0.35 s, light bounce).
- Bubbles: only a touch on a bubble grabs it (radius + 8 px); any other touch on that page is a
  normal story touch. Grabbing pauses the story quietly; it resumes 1.2 s after release. Keep the
  grab offset, throw speed = average over the last 80 ms, 0 if the finger rested over 50 ms,
  capped at 2.4 px/ms. Physics is time-based (same speed at 60 and 120 Hz).
- Share and Save picture, the close X and the arrow buttons never count as story taps.
- Keys (computers and tablets with keyboards): left/right arrows change pages (no slide motion,
  only the normal page fade), Space pauses, Esc closes.
- Page change: the old page fades and shrinks to 98% (0.2 s), the new page comes in from 103%
  (0.32 s ease-out).

### The share picture
1080 x 1920 PNG, made by the core (`year_story_picture`), so every app shares the same picture:
a cover wall at the top (one big cover, four small, fading down), "2026", the hours in amber,
Top artist, Top song, Sound (with a small genre radar shape at the right when there are 3 or more
genres), the Needle logo and "Needle" at the bottom. Fonts and colours as below. Share opens the
system share sheet with this picture; Save picture saves it (Photos / Downloads / a file dialog).

### Reduce motion
With the system's reduce motion on: pages only fade (0.2 s), text appears without rising, the
odometer shows the final number, the day grid shows at once, bubbles start settled (they can
still be dragged), no confetti, no tilt, no marquee motion, no turning record, the aurora stands
still, and the History card's light does not run.

## Looks
- Fonts: Bricolage Grotesque 800 for titles and numbers, Inter for text (both in `assets/fonts`).
- One accent: Needle amber `#e2b46c`. Text `#f3f1ee` (off-white). Background `#0f0d0c`.
- No blur effects anywhere (GPUI cannot blur its own content; Android blur needs API 31).
- Covers and artist photos come from the library; never real people in pictures we publish.
- Text follows the unslop rules (skill `unslop`): plain words, sentence case, no em dashes,
  straight quotes, no filler. Every visible string is in the drawing; use those words.
- Worst case must hold: a 60-letter artist name, a 70-letter song title, 1 hour, 1 song, 1 genre,
  0 new songs, one day of music. The drawing's "Worst case" switch shows the expected result.

## Native building blocks (motion review, 2026-12-04)
| Effect | SwiftUI | Compose | GPUI |
|---|---|---|---|
| Aurora (slow float) | `TimelineView` + offsets | `rememberInfiniteTransition` + `graphicsLayer` | `with_animation` on blob images |
| Masked rise (year, caption, name) | `.clipped()` + offset | `clipToBounds` + `translationY` | `overflow_hidden` + offset |
| Odometer | per-digit offset (or `.contentTransition(.numericText())`) | per-digit offset | digit column offset, tabular digits |
| Bars (clip reveal) | mask height | `drawBehind` fraction | animated height in a clipped box |
| Bubbles, confetti | `TimelineView` + `Canvas` | `withFrameNanos` + `Canvas` | `canvas` + per-frame request |
| Share card tilt | `rotation3DEffect` | `graphicsLayer rotationX/Y` | no 3D: moving glare only |
| Edge light | `AngularGradient` + rotation | `Brush.sweepGradient` | no conic gradient: arc on a canvas, or leave it out |
| Open / close from the card | `matchedGeometryEffect` / `.navigationTransition(.zoom)` | `SharedTransitionLayout` | animate bounds between the two frames |
| Pull down | `DragGesture` + spring | `draggable` + `Animatable` | mouse drag + offset |

## Core API (needle-core, bridged in needle-mobile)
All apps take their data from one core call, so the numbers and the sentences match everywhere.

```rust
// needle-core/src/year_story.rs
pub struct YearStory {
    pub year: i32,
    pub seconds: f64,              // listening time
    pub plays: u32,
    pub new_songs: u32,            // first heard that year
    pub artists: u32,              // artists heard that year
    pub days: Vec<f32>,            // one per day of the year, 0..=1, relative to the busiest day
    pub days_with_music: u32,
    pub months: Vec<f64>,          // 12 entries, seconds
    pub top_month: u32,            // 0 = January
    pub top_artist: Option<StoryArtist>,
    pub top_songs: Vec<StorySong>, // up to 5, most played first
    pub genres: Vec<StoryGenre>,   // up to 6, share of listening time, most first
    pub peak_hour: Option<u8>,
    pub late_share: f32,           // share of listening from 23:00 to 04:00
    pub sound_line: String,        // page 6 title, for example "Mostly hardcore, mostly after 11 pm."
    pub sound_accent: String,      // the word in sound_line to colour amber, for example "hardcore"
    pub sound_foot: String,        // for example "Your busiest hour was 1 am."
    pub covers: Vec<String>,       // up to 12 artwork paths of the year's most played albums
    pub palettes: Vec<[u32; 3]>,   // 7 entries (one per page), 0xRRGGBB, from that page's image
}
pub struct StoryArtist { pub name: String, pub seconds: f64, pub plays: u32, pub months_at_top: u32, pub image: Option<String> }
pub struct StorySong { pub id: String, pub title: String, pub artist: String, pub plays: u32, pub artwork: Option<String> }
pub struct StoryGenre { pub name: String, pub share: f32 }

impl Library {
    pub fn year_story(&self, year: i32) -> Result<YearStory>;
    /// Writes the 1080 x 1920 share picture as PNG (resvg, fonts from assets/fonts).
    pub fn year_story_picture(&self, story: &YearStory, out: &Path) -> Result<()>;
}
```
Bridge (needle-mobile): `year_story(year) -> YearStory` as a uniffi record (genres and arrays as
records/lists), `year_story_picture(year, path) -> String` (the written path). The desktop app
calls needle-core directly. The existing `wrapped`, `year_in_review` and the desktop picture code
stay until every app has moved, then the coordinator removes them.

## Where the old screens are
- Android: `ui/YearReview.kt`, `ui/Wrapped.kt`, entry points in `Library.kt`, `Pages.kt`, `Root.kt`.
- iPhone and iPad: `apps/ios/Needle/YearReview.swift`, entry points in `Pages.swift`, `Listening.swift`.
- Mac: `apps/macos/Needle/YearReview.swift`, entry points in `Pages.swift`, `Listening.swift`, `Route.swift`, `CommandPalette.swift`.
- Windows and Linux: `crates/needle/src/ui/wrapped.rs`, entry points in `history.rs`, `home.rs`, `palette.rs`.
- Core: `crates/needle-core/src/wrapped.rs`; bridge `crates/needle-mobile/src/core2.rs` (`year_in_review`) and `more.rs` (`wrapped`).
