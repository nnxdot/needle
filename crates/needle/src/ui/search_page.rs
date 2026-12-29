//! Search: what a search finds across the whole library (`Library::find`). Before typing:
//! the recent searches, rules, and genres or decades to browse. While typing: chips (All, Songs, Albums,
//! Artists, Lyrics) with their counts, then on All the best match on a card tinted with its
//! cover's colour, songs, albums, artists, and the lines of lyrics that hold the words.
//! Typing on a page that is not a list opens it; on a list page, typing filters the list.
use super::{
    AppView, Event, Page, QueueItem,
    library::{Group, album_groups, artist_groups},
    motion, pal, quote,
    theme::display_font,
    widgets::{
        SidewaysOnly as _, artwork, count, cover, display, faint, glyph, icon, meta, seed_color,
        segmented,
    },
};
use gpui::{prelude::*, *};
use gpui_component::button::{Button, ButtonVariants};
use needle_core::{
    browse::{AlbumSummary, ArtistSummary},
    database::Library,
    find::{Best, Found, LyricMatch, RULE_EXAMPLES, Recent},
    model::Track,
};
use rand::seq::SliceRandom;
use std::{
    ops::Range,
    time::{Duration, Instant},
};

/// The chip Search shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum SearchTab {
    #[default]
    All,
    Songs,
    Albums,
    Artists,
    Lyrics,
}

const CHIPS: [(SearchTab, &str); 5] = [
    (SearchTab::All, "All"),
    (SearchTab::Songs, "Songs"),
    (SearchTab::Albums, "Albums"),
    (SearchTab::Artists, "Artists"),
    (SearchTab::Lyrics, "Lyrics"),
];

/// A genre or a decade to browse: its name ("Jazz", "2020s"), how many songs it has, one of its
/// covers, and the rule that finds its songs.
#[derive(Clone, Debug)]
pub struct BrowseTile {
    pub name: String,
    pub songs: usize,
    pub artwork: Option<String>,
    pub rule: String,
}

/// What Browse can show: the genres with the most songs, and the decades, the newest first.
#[derive(Clone, Debug, Default)]
pub struct BrowseTiles {
    pub genres: Vec<BrowseTile>,
    pub decades: Vec<BrowseTile>,
}

/// Where the library keeps Browse's choice: "decades", or "genres" (the first time).
const BROWSE_BY: &str = "desktop.search_browse_by";

/// Browse shows decades: the choice kept in the library.
pub(super) fn saved_browse_decades(library: &Library) -> bool {
    library
        .get_json::<String>(BROWSE_BY)
        .ok()
        .flatten()
        .is_some_and(|by| by == "decades")
}

/// How many of each All asks for and shows.
const EACH: usize = 8;
const SONGS: usize = 5;
const LYRICS: usize = 3;
/// How many a chip page asks for: lyrics, and songs, albums, or artists.
const LYRICS_ALL: usize = 50;
const ON_A_CHIP: usize = 200;
/// How many recent searches are read (a wide page shows 4 in one line), and genres or decades.
const RECENT: usize = 8;
const RECENT_WIDE: usize = 4;
const GENRES: usize = 8;
/// How long the tiles fade in after the switch changes, in ms.
const BROWSE_FADE: u64 = 180;
/// Content narrower than this is one column.
const WIDE: f32 = 760.;
/// A shelf or grid tile.
const TILE: f32 = 150.;
const ARTIST_TILE: f32 = 104.;
const GAP: f32 = 20.;
const FROM_SEARCH: &str = "From your search";

/// The kind and key `remember_search` keeps for a recent search.
fn recent_key(recent: &Recent) -> (&'static str, String) {
    match recent {
        Recent::Words(words) => ("words", words.clone()),
        Recent::Song(t) => ("song", t.id.clone()),
        Recent::Album(a) => ("album", a.key.clone()),
        Recent::Artist(a) => ("artist", a.name.clone()),
    }
}

fn album_page_of(a: &AlbumSummary) -> Page {
    Page::Album {
        album: a.album.clone(),
        artist: a.artist.clone(),
        query: a.query.clone(),
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{} {many}", count(n))
    }
}

/// The words whose letters are lit in names: none for a rule.
pub(super) fn lit_words(text: &str) -> Vec<String> {
    if text.contains(['=', '<', '>', '(', ')', '"']) {
        return vec![];
    }
    text.split_whitespace().map(|w| w.to_lowercase()).collect()
}

/// Where in `text` the `words` (lowercase) are, whatever the case: sorted, joined where they
/// touch or overlap.
pub(crate) fn lit_ranges(text: &str, words: &[String]) -> Vec<Range<usize>> {
    let mut marks: Vec<Range<usize>> = vec![];
    for word in words.iter().filter(|w| !w.is_empty()) {
        for (start, _) in text.char_indices() {
            let mut rest = text[start..].char_indices();
            let mut end = start;
            let matched = word.chars().all(|w| match rest.next() {
                Some((at, c)) if c.to_lowercase().eq(w.to_lowercase()) => {
                    end = start + at + c.len_utf8();
                    true
                }
                _ => false,
            });
            if matched {
                marks.push(start..end);
            }
        }
    }
    marks.sort_by_key(|r| r.start);
    let mut joined: Vec<Range<usize>> = vec![];
    for mark in marks {
        match joined.last_mut() {
            Some(last) if mark.start <= last.end => last.end = last.end.max(mark.end),
            _ => joined.push(mark),
        }
    }
    joined
}

/// A name with the letters that match the search lit: accent colour, bold.
fn lit(text: &str, words: &[String], accent: Hsla) -> StyledText {
    let style = HighlightStyle {
        color: Some(accent),
        font_weight: Some(FontWeight::BOLD),
        ..Default::default()
    };
    StyledText::new(text.to_string())
        .with_highlights(lit_ranges(text, words).into_iter().map(|r| (r, style)))
}

/// A cover from the songs `rule` finds.
fn cover_of(library: &Library, rule: &str) -> Option<String> {
    library
        .search(rule)
        .unwrap_or_default()
        .into_iter()
        .filter(|t| !t.missing)
        .find_map(|t| t.artwork)
}

/// The genres with the most songs, and the decades, newest first, each with one of its covers.
fn browse_tiles(library: &Library) -> BrowseTiles {
    BrowseTiles {
        genres: genre_tiles(library),
        decades: decade_tiles(library),
    }
}

/// The genres with the most songs, each with one of its covers.
fn genre_tiles(library: &Library) -> Vec<BrowseTile> {
    let mut genres = library.genres().unwrap_or_default();
    genres.sort_by_key(|(_, songs)| std::cmp::Reverse(*songs));
    genres.truncate(GENRES);
    genres
        .into_iter()
        .map(|(name, songs)| {
            let rule = format!("genre = {}", quote(&name));
            BrowseTile {
                artwork: cover_of(library, &format!("{rule} limit 40")),
                name,
                songs,
                rule,
            }
        })
        .collect()
}

/// The decades that have songs, the newest first, each with a cover of its most played songs.
fn decade_tiles(library: &Library) -> Vec<BrowseTile> {
    let mut decades = library.decades().unwrap_or_default();
    decades.truncate(GENRES);
    decades
        .into_iter()
        .map(|(year, songs)| {
            let rule = decade_rule(year);
            BrowseTile {
                name: format!("{year}s"),
                songs,
                artwork: cover_of(
                    library,
                    &format!("{rule} order by play_count desc limit 30"),
                ),
                rule,
            }
        })
        .collect()
}

/// The rule that finds a decade's songs, by its first year.
fn decade_rule(year: i64) -> String {
    format!("year >= {year} and year < {}", year + 10)
}

/// Test builds: the element's top, for the Search arrival run (`e2e::search_arrive_run`).
pub(super) fn place_note(key: &str) -> Option<AnyElement> {
    #[cfg(debug_assertions)]
    if super::e2e::PLACES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_some()
    {
        let key = key.to_string();
        return Some(
            canvas(
                move |b: Bounds<Pixels>, _, _| super::e2e::note_place(&key, f32::from(b.top())),
                |_, _, _, _| {},
            )
            .absolute()
            .size_full()
            .into_any_element(),
        );
    }
    let _ = key;
    None
}

/// Search's tile, the library's and each source's (and Home's source shelves): the picture
/// (lifting on hover with its glow), its play button, the title (centred when round), the line
/// under it. One frame, so a source's tile is the library's, not a look-alike.
#[allow(clippy::too_many_arguments)]
pub(super) fn tile_shell(
    id: ElementId,
    size: f32,
    round: bool,
    art: AnyElement,
    play: Option<AnyElement>,
    glow: Option<Vec<BoxShadow>>,
    title: AnyElement,
    line: Option<AnyElement>,
) -> Stateful<Div> {
    let corner = if round { px(size) } else { px(8.) };
    div()
        .id(id)
        .group("tile")
        .w(px(size))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap_1()
        .cursor_pointer()
        .child(
            div()
                .relative()
                .mb_2()
                .rounded(corner)
                .shadow_md()
                .when_some(glow, |el, glow| {
                    el.group_hover("tile", move |s| s.top(px(-2.)).shadow(glow.clone()))
                })
                .child(div().rounded(corner).overflow_hidden().child(art))
                .children(play),
        )
        .child(
            div()
                .text_size(px(13.5))
                .font_weight(FontWeight::MEDIUM)
                .truncate()
                .when(round, |el| el.text_center())
                .child(title),
        )
        .children(line)
}

impl AppView {
    pub(super) fn reset_search_results(&mut self) {
        self.find_generation += 1;
        self.find_wanted
            .store(self.find_generation, std::sync::atomic::Ordering::Relaxed);
        self.find_text.clear();
        self.select_when_found = false;
        self.found = None;
        self.found_shown = self.find_generation;
        self.cat.request_search("");
        self.found_error = None;
        self.search_tab = SearchTab::All;
    }

    pub(super) fn search_all_music(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.search_text(cx);
        self.navigate(Page::Search, window, cx);
        self.search_tab = Default::default();
        self.search.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    /// Keep only answers matching the current request. Brief edits coalesce before
    /// touching the database, independently of the slower online search timer.
    pub(super) fn run_find(&mut self, cx: &mut Context<Self>) {
        self.search_catalogues(cx);
        self.refresh_source_index();
        self.find_generation += 1;
        let generation = self.find_generation;
        self.find_wanted
            .store(generation, std::sync::atomic::Ordering::Relaxed);
        let text = self.search_text(cx);
        let changed = self.find_text != text;
        self.find_text.clone_from(&text);
        self.select_when_found = false;
        self.found_error = None;
        if changed {
            self.page_scroll.set_offset(point(px(0.), px(0.)));
            self.found = None;
            self.found_tracks();
        }
        if text.is_empty() {
            self.search_tab = SearchTab::All;
            self.found = None;
            self.found_shown = generation;
            if !changed {
                self.found_tracks();
            }
            self.load_search_home(false);
            cx.notify();
            return;
        }
        if self.search_browse.is_none() {
            self.load_search_home(false);
        }
        let tab = self.search_tab;
        let limit = match tab {
            SearchTab::All => EACH,
            SearchTab::Lyrics => LYRICS_ALL,
            _ => ON_A_CHIP,
        };
        let (library, sender) = (self.library.clone(), self.sender.clone());
        let wanted = self.find_wanted.clone();
        cx.spawn(async move |this, cx| {
            if changed {
                cx.background_executor()
                    .timer(Duration::from_millis(70))
                    .await;
            }
            if !this
                .update(cx, |view, _| {
                    view.find_generation == generation && view.page == Page::Search
                })
                .unwrap_or(false)
            {
                return;
            }
            std::thread::spawn(move || {
                let library = library.with_cancel(wanted.clone(), generation);
                let found = library.find_while(&text, limit, || {
                    wanted.load(std::sync::atomic::Ordering::Relaxed) == generation
                });
                let found = match found {
                    Ok(None) => return,
                    Ok(Some(found)) => Ok(Box::new(found)),
                    Err(_) if wanted.load(std::sync::atomic::Ordering::Relaxed) != generation => {
                        return;
                    }
                    Err(e) => Err(format!("{e:#}")),
                };
                let _ = sender.send(Event::Found(generation, tab, found));
            });
        })
        .detach();
    }

    /// An answer came: kept when it is the newest.
    pub(super) fn found(
        &mut self,
        generation: u64,
        tab: SearchTab,
        found: Result<Box<Found>, String>,
        cx: &mut Context<Self>,
    ) {
        if generation != self.find_generation || self.page != Page::Search {
            return;
        }
        self.found_shown = generation;
        match found {
            Ok(mut found) => {
                // Filter once, before pairing artist cards with their search keys.
                let before = found.artists.len();
                found
                    .artists
                    .retain(|a| !super::artist::placeholder(&a.name));
                found.artist_count = found
                    .artist_count
                    .saturating_sub(before - found.artists.len());
                if matches!(&found.best, Some(Best::Artist(a)) if super::artist::placeholder(&a.name))
                {
                    found.best = None;
                }
                let names: Vec<String> = found
                    .artists
                    .iter()
                    .map(|a| a.name.clone())
                    .chain(match &found.best {
                        Some(Best::Artist(a)) => Some(a.name.clone()),
                        _ => None,
                    })
                    .collect();
                for name in names {
                    self.request_artist_image(&name, false);
                }
                // The card's colour: measured once, in the background.
                if let Some(path) = found.best.as_ref().and_then(Self::best_art) {
                    let _ = self.look(&path);
                }
                self.found = Some(found);
                self.found_for = tab;
                self.found_error = None;
            }
            Err(error) => {
                self.found = None;
                self.found_error = Some(error);
            }
        }
        self.found_tracks();
        if self.select_when_found && !self.tracks.is_empty() {
            self.select_single(0, cx);
        }
        self.select_when_found = false;
    }

    /// The songs on the page are the list the keys work on: Enter in the field takes the
    /// first, the arrows move, Enter plays (as on the Songs page).
    pub(super) fn found_tracks(&mut self) {
        if self.page != super::Page::Search {
            return;
        }
        self.tracks = match (&self.found, self.search_tab) {
            (Some(found), SearchTab::All) => found
                .songs
                .iter()
                .take(SONGS)
                .cloned()
                .map(Into::into)
                .collect(),
            (Some(found), SearchTab::Songs) => {
                found.songs.iter().cloned().map(Into::into).collect()
            }
            _ => vec![],
        };
        self.tracks_changed();
        self.matched_total = self.tracks.len();
        // Another list: nothing of the old one stays chosen (a row kept by its place would be
        // another song, and the song in Details would not be the chosen one).
        self.selection = Default::default();
    }

    /// Plays a song found and the songs found after it: a press on its row, or Enter on it.
    pub(super) fn play_found(&mut self, id: &str) {
        let Some(list) = self.found.as_ref().and_then(|found| {
            let at = found.songs.iter().position(|t| t.id == id)?;
            Some(found.songs[at..].to_vec())
        }) else {
            return;
        };
        self.remember_search("song", id);
        self.play_tracks(list, FROM_SEARCH);
    }

    /// Reads the recent searches, and the genres and decades: the first time, and `again`
    /// each time the page opens (the library may have changed; the old tiles stay until the
    /// new ones come).
    pub(super) fn load_search_home(&mut self, again: bool) {
        let browse = again || self.search_browse.is_none();
        if self.search_browse.is_none() {
            self.search_browse = Some(Default::default());
        }
        let (library, sender) = (self.library.clone(), self.sender.clone());
        std::thread::spawn(move || {
            let recent = library.recent_searches(RECENT).unwrap_or_default();
            let browse = browse.then(|| browse_tiles(&library));
            let _ = sender.send(Event::SearchHome(recent, browse));
        });
    }

    pub(super) fn search_home(&mut self, mut recent: Vec<Recent>, browse: Option<BrowseTiles>) {
        recent.retain(
            |item| !matches!(item, Recent::Artist(a) if super::artist::placeholder(&a.name)),
        );
        for item in &recent {
            if let Recent::Artist(a) = item {
                self.request_artist_image(&a.name.clone(), false);
            }
        }
        self.search_recent = recent;
        if let Some(browse) = browse {
            // Only measure artwork used by the two visible sets.
            for path in browse
                .decades
                .iter()
                .take(8)
                .chain(browse.genres.iter().take(8))
                .filter_map(|d| d.artwork.as_deref())
            {
                let _ = self.look(path);
            }
            self.search_browse = Some(std::rc::Rc::new(browse));
        }
    }

    /// The switch on Browse's title line: genres or decades, kept in the library.
    fn browse_by(&mut self, decades: bool, cx: &mut Context<Self>) {
        if self.browse_decades == decades {
            return;
        }
        self.browse_decades = decades;
        self.browse_switched = (self.browse_switched.0 + 1, Some(Instant::now()));
        let library = self.library.clone();
        std::thread::spawn(move || {
            let by = if decades { "decades" } else { "genres" };
            let _ = library.set_json(BROWSE_BY, &by);
        });
        cx.notify();
    }

    /// Keeps something looked for (see `Library::remember_search`).
    pub(super) fn remember_search(&mut self, kind: &'static str, key: &str) {
        let (library, key) = (self.library.clone(), key.to_string());
        std::thread::spawn(move || {
            let _ = library.remember_search(kind, &key);
        });
    }

    /// The ×: drops one recent search; the next one moves up.
    fn forget_search(&mut self, kind: &'static str, key: String, cx: &mut Context<Self>) {
        self.search_recent
            .retain(|r| recent_key(r) != (kind, key.clone()));
        let (library, sender) = (self.library.clone(), self.sender.clone());
        std::thread::spawn(move || {
            let _ = library.forget_search(kind, &key);
            let recent = library.recent_searches(RECENT).unwrap_or_default();
            let _ = sender.send(Event::SearchHome(recent, None));
        });
        cx.notify();
    }

    /// Clear: every recent search goes, with no question.
    fn clear_searches(&mut self, cx: &mut Context<Self>) {
        self.search_recent.clear();
        let library = self.library.clone();
        std::thread::spawn(move || {
            let _ = library.clear_searches();
        });
        cx.notify();
    }

    /// The search, on another page that shows it (Songs, Albums, Artists), as typing there
    /// does: the text stays.
    fn search_on(&mut self, page: Page, cx: &mut Context<Self>) {
        self.back.push(self.page.clone());
        self.forward.clear();
        self.reset_search_results();
        self.page = page;
        self.refresh(cx);
        self.search_servers(cx);
        cx.notify();
    }

    /// Puts `text` in the search field and looks for it, on All.
    fn search_for(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |s, cx| s.set_value(text.to_string(), window, cx));
        self.search_tab = SearchTab::All;
        self.page_scroll.set_offset(point(px(0.), px(0.)));
        self.run_find(cx);
    }

    fn choose_tab(&mut self, tab: SearchTab, cx: &mut Context<Self>) {
        if self.search_tab == tab {
            return;
        }
        self.search_tab = tab;
        self.found_tracks();
        self.page_scroll.set_offset(point(px(0.), px(0.)));
        self.run_find(cx);
        cx.notify();
    }

    pub(super) fn search_view(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        self.cat.search_width.set(width);
        let text = self.search_text(cx);
        let typing = !text.is_empty();
        let content = (width - 64.).max(200.);
        let inline = typing && content >= 845.;
        let pending = typing && self.find_generation != self.found_shown;
        let head = div()
            .px_8()
            .pt(px(if typing { 20. } else { 26. }))
            .pb(px(if typing { 18. } else { 22. }))
            .flex()
            .gap(px(14.))
            .when(inline, |el| el.items_center())
            .when(!inline, |el| el.flex_col())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .when(inline, |el| el.flex_1())
                    .when(!typing, |el| el.child(display("Search", 36.)))
                    .when(typing, |el| {
                        el.child(
                            display(
                                format!("Results for “{text}”"),
                                if inline { 28. } else { 25. },
                            )
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                        )
                    }),
            )
            .when(typing, |el| el.child(self.chip_row(cx)));
        let body: AnyElement = if !typing {
            self.before_typing(content, cx)
        } else if pending {
            let p = pal(cx);
            // Quiet shapes at the final row height. An earlier song cannot be clicked
            // while the search box and results refer to different queries.
            div()
                .px_8()
                .flex()
                .flex_col()
                .gap_3()
                .children((0..5).map(|i| {
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(div().size(px(44.)).rounded(px(10.)).bg(p.raised))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(
                                    div()
                                        .h(px(9.))
                                        .w(relative([0.45, 0.34, 0.5, 0.33, 0.41][i]))
                                        .rounded_full()
                                        .bg(p.raised),
                                )
                                .child(
                                    div()
                                        .h(px(7.))
                                        .w(relative(0.23))
                                        .rounded_full()
                                        .bg(p.raised.opacity(0.55)),
                                ),
                        )
                }))
                .into_any_element()
        } else if let Some(error) = &self.found_error {
            div()
                .flex()
                .flex_col()
                .gap_6()
                .child(
                    div()
                        .px_8()
                        .child(meta(error.clone(), cx).text_color(p.danger)),
                )
                .child(self.rules_section(content, cx))
                .into_any_element()
        } else if let Some(found) = &self.found {
            let words = lit_words(&text);
            // What each catalogue source finds, one group for each, after the library's own.
            let sources = (self.search_tab == SearchTab::All)
                .then(|| self.catalogue_groups(cx))
                .flatten();
            let shown = if Self::nothing(found) && sources.is_some() {
                div()
                    .px_8()
                    .child(meta(
                        format!("Nothing in your library matches “{text}”."),
                        cx,
                    ))
                    .into_any_element()
            } else if Self::nothing(found) {
                self.nothing_found(&text, content, cx)
            } else {
                match self.search_tab {
                    SearchTab::All => self.everything_found(&text, &words, found, content, cx),
                    SearchTab::Songs => self.songs_found(&words, found, cx),
                    SearchTab::Albums => self.groups_found(&words, found, false, content, cx),
                    SearchTab::Artists => self.groups_found(&words, found, true, content, cx),
                    SearchTab::Lyrics => self.lyrics_found(&text, &found.lyrics, cx),
                }
            };
            // Each row, tile and title comes in once, when it is new (`arrive`); what stays
            // from the answer before stays still. No fade of the whole page for each letter.
            div().child(shown).children(sources).into_any_element()
        } else {
            div().into_any_element()
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(head)
            .child(
                div()
                    .id("search-page")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.page_scroll)
                    .pb(px(40.) + self.foot_room())
                    .child(body),
            )
            .into_any_element()
    }

    fn nothing(found: &Found) -> bool {
        found.best.is_none()
            && found.song_count == 0
            && found.album_count == 0
            && found.artist_count == 0
            && found.lyric_count == 0
    }

    /// The chips, each but All with its count; one with none is dimmed and does nothing.
    fn chip_row(&self, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        let found = self
            .found
            .as_deref()
            .filter(|_| self.find_generation == self.found_shown);
        div()
            .flex()
            .flex_wrap()
            .flex_none()
            .gap(px(6.))
            .children(CHIPS.iter().enumerate().map(|(i, (tab, name))| {
                let tab = *tab;
                let n = found.map(|f| match tab {
                    SearchTab::All => 0,
                    SearchTab::Songs => f.song_count,
                    SearchTab::Albums => f.album_count,
                    SearchTab::Artists => f.artist_count,
                    SearchTab::Lyrics => f.lyric_count,
                });
                let on = tab == self.search_tab;
                let none = tab != SearchTab::All && n == Some(0) && !on;
                let chip = div()
                    .id(("search-chip", i))
                    .h(px(32.))
                    .flex_none()
                    .px(px(12.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(13.))
                    .when(on, |el| {
                        el.bg(p.accent)
                            .text_color(p.accent_ink)
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!on, |el| {
                        el.bg(p.raised)
                            .text_color(p.ink)
                            .font_weight(FontWeight::MEDIUM)
                    })
                    .child(*name)
                    .when_some(n.filter(|_| tab != SearchTab::All), |el, n| {
                        el.child(div().text_size(px(11.5)).opacity(0.76).child(count(n)))
                    });
                if none {
                    chip.opacity(0.4)
                } else if on {
                    chip
                } else {
                    chip.cursor_pointer()
                        .hover(|s| s.bg(p.raised_hover))
                        .on_click(cx.listener(move |this, _, _, cx| this.choose_tab(tab, cx)))
                }
            }))
    }

    /// A part's title, with "All N ›" at the end when it has a chip of its own.
    fn part_head(
        &self,
        title: &'static str,
        all: Option<(usize, SearchTab)>,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = pal(cx);
        div()
            .pb_2()
            .flex()
            .items_end()
            .justify_between()
            .gap_4()
            .child(display(title, 22.))
            .when_some(all, |el, (n, tab)| {
                el.child(
                    div()
                        .id(SharedString::from(format!("search-all-{title}")))
                        .text_size(px(12.5))
                        .text_color(p.ink_2)
                        .cursor_pointer()
                        .hover(|s| s.text_color(p.ink))
                        .child(format!("All {} ›", count(n)))
                        .on_click(cx.listener(move |this, _, _, cx| this.choose_tab(tab, cx))),
                )
            })
    }

    /// A part's title with an action at the end ("Clear").
    fn part_head_with(
        &self,
        title: &'static str,
        action: &'static str,
        on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = pal(cx);
        div()
            .pb_2()
            .flex()
            .items_end()
            .justify_between()
            .child(display(title, 22.))
            .child(
                div()
                    .id(SharedString::from(format!("search-head-{title}")))
                    .text_size(px(12.5))
                    .text_color(p.ink_2)
                    .cursor_pointer()
                    .hover(|s| s.text_color(p.ink))
                    .child(action)
                    .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx))),
            )
    }

    // ---- Before typing ----

    fn before_typing(&self, content: f32, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_6()
            .children(self.recent_section(content, cx))
            .child(self.rules_section(content, cx))
            .children(self.browse_section(content, cx))
            .into_any_element()
    }

    /// Recent: one line of up to 4 tiles on a wide page, rows on a narrow one.
    fn recent_section(&self, content: f32, cx: &mut Context<Self>) -> Option<Div> {
        if self.search_recent.is_empty() {
            return None;
        }
        let wide = content >= WIDE;
        let head = self.part_head_with(
            "Recent searches",
            "Clear",
            |this, cx| this.clear_searches(cx),
            cx,
        );
        let cols = if wide {
            RECENT_WIDE
        } else if content >= 456. {
            2
        } else {
            1
        };
        let gap = 10.;
        let w = ((content - gap * (cols as f32 - 1.)) / cols as f32).floor();
        let list = div()
            .w(px(content))
            .flex()
            .flex_wrap()
            .gap(px(gap))
            .children(
                self.search_recent
                    .iter()
                    .take(if wide { RECENT_WIDE } else { RECENT })
                    .enumerate()
                    .map(|(i, r)| self.recent_item(i, r, Some(w), cx)),
            );
        Some(div().px_8().flex().flex_col().child(head).child(list))
    }

    /// One recent search: a tile `width` wide, or a row. Its × shows under the pointer.
    fn recent_item(
        &self,
        i: usize,
        recent: &Recent,
        width: Option<f32>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = pal(cx);
        let size = 40.;
        let (picture, name, second): (AnyElement, String, String) = match recent {
            Recent::Words(words) => (
                div()
                    .size(px(size))
                    .flex_shrink_0()
                    .rounded(px(11.))
                    .bg(p.accent_soft)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(glyph("recent").size(px(17.)).text_color(p.accent))
                    .into_any_element(),
                words.clone(),
                "Search".into(),
            ),
            Recent::Song(t) => (
                artwork(Some(&**t), size, cx),
                t.title.clone(),
                format!("Song · {}", t.artist),
            ),
            Recent::Album(a) => (
                cover(a.artwork.as_deref(), &a.key, size, cx),
                a.album.clone(),
                format!("Album · {}", a.artist),
            ),
            Recent::Artist(a) => (
                self.artist_photo(&a.name, size, cx),
                a.name.clone(),
                "Artist".into(),
            ),
        };
        let (kind, key) = recent_key(recent);
        let group = SharedString::from(format!("search-recent-{i}"));
        let press = recent.clone();
        div()
            .id(("search-recent", i))
            .group(group.clone())
            .flex()
            .items_center()
            .gap_3()
            .p(px(8.))
            .rounded(px(12.))
            .cursor_pointer()
            .when_some(width, |el, w| {
                el.w(px(w))
                    .flex_shrink_0()
                    .bg(p.raised.opacity(0.62))
                    .border_1()
                    .border_color(p.line_soft)
            })
            .hover(|s| s.bg(p.raised_hover))
            .child(picture)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(name),
                    )
                    .child(meta(second, cx).truncate()),
            )
            .child(
                div()
                    .id(("search-recent-x", i))
                    .size(px(24.))
                    .flex_shrink_0()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(0.)
                    .group_hover(group, |s| s.opacity(1.))
                    .hover(|s| s.bg(p.raised))
                    .child(glyph("close").size(px(14.)).text_color(p.ink_2))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.forget_search(kind, key.clone(), cx);
                    })),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.open_recent(&press, window, cx)))
    }

    /// A press on a recent search: words go in the field, a song plays, an album or artist
    /// opens.
    fn open_recent(&mut self, recent: &Recent, window: &mut Window, cx: &mut Context<Self>) {
        let (kind, key) = recent_key(recent);
        match recent {
            Recent::Words(words) => {
                self.search_for(words, window, cx);
                return;
            }
            Recent::Song(t) => self.play_tracks(vec![(**t).clone()], FROM_SEARCH),
            Recent::Album(a) => self.navigate(album_page_of(a), window, cx),
            Recent::Artist(a) => self.navigate(Page::Artist(a.name.clone()), window, cx),
        }
        self.remember_search(kind, &key);
    }

    /// Show the top genres or newest decades, adjusting the number of columns to fit.
    /// Only show the switch when both types of tiles are available.
    fn browse_section(&self, content: f32, cx: &mut Context<Self>) -> Option<Div> {
        let browse = self.search_browse.clone()?;
        let both = !browse.genres.is_empty() && !browse.decades.is_empty();
        let decades = if both {
            self.browse_decades
        } else {
            browse.genres.is_empty()
        };
        let tiles = if decades {
            &browse.decades
        } else {
            &browse.genres
        };
        if tiles.is_empty() {
            return None;
        }
        let columns = if content >= 940. {
            4
        } else if content >= 680. {
            3
        } else if content >= 365. {
            2
        } else {
            1
        };
        let tiles = &tiles[..tiles.len().min(GENRES)];
        let gap = 12.;
        let w = (content - gap * (columns as f32 - 1.)) / columns as f32;
        let mut head = self.part_head("Browse", None, cx);
        if both {
            let weak = cx.weak_entity();
            head = head.child(div().flex_shrink_0().child(segmented(
                "search-browse-by",
                &["Genres", "Decades"],
                usize::from(decades),
                cx,
                move |i, _, cx| {
                    let _ = weak.update(cx, |this, cx| this.browse_by(i == 1, cx));
                },
            )));
        }
        // Rows of their own: a wrapped row in a column takes too much height (GPUI).
        let rows: Vec<Div> = tiles
            .chunks(columns)
            .enumerate()
            .map(|(r, row)| {
                div().flex().gap(px(gap)).children(
                    row.iter()
                        .enumerate()
                        .map(|(c, t)| self.browse_tile(r * columns + c, t, decades, w, cx)),
                )
            })
            .collect();
        let grid = div().flex().flex_col().gap(px(gap)).children(rows);
        // Just after the switch changed, the new tiles fade in where the old ones were.
        let (switched, at) = self.browse_switched;
        let grid = if at.is_some_and(|at| at.elapsed() < Duration::from_millis(BROWSE_FADE * 2)) {
            motion::fade(
                grid,
                ("search-browse", switched),
                BROWSE_FADE,
                cx,
                |el, t, _| el.opacity(0.25 + 0.75 * t),
            )
        } else {
            grid.into_any_element()
        };
        Some(div().px_8().flex().flex_col().child(head).child(grid))
    }

    /// Use the artwork of each genre or decade as its own glass tint.
    fn browse_tile(
        &self,
        i: usize,
        tile: &BrowseTile,
        decade: bool,
        w: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let look = tile.artwork.as_deref().and_then(|a| self.cached_look(a));
        let hue = look
            .map(|l| l.vivid.h)
            .unwrap_or_else(|| seed_color(&tile.name.to_lowercase()).h);
        let shade = hsla(hue, 0.40, 0.145, 1.);
        let rule = tile.rule.clone();
        let mix = format!("{rule} shuffle");
        let reason = format!("{} mix", tile.name);
        let tile_name = tile.name.clone();
        let picture = tile
            .artwork
            .as_deref()
            .and_then(|path| super::thumbs::for_size(path, 300.));
        let large = w >= 215.;
        div()
            .id((
                if decade {
                    "search-decade"
                } else {
                    "search-genre"
                },
                i,
            ))
            .relative()
            .overflow_hidden()
            .w(px(w))
            .h(px(if large { 134. } else { 112. }))
            .flex_shrink_0()
            .rounded(px(15.))
            .bg(hsla(hue, 0.34, 0.40, 1.))
            .cursor_pointer()
            .children(picture.map(|path| {
                img(path)
                    .absolute()
                    .right_0()
                    .top_0()
                    .w(relative(0.81))
                    .h_full()
                    .object_fit(ObjectFit::Cover)
            }))
            .child(div().absolute().inset_0().bg(linear_gradient(
                90.,
                linear_color_stop(shade, 0.19),
                linear_color_stop(shade.opacity(0.18), 0.98),
            )))
            .child(div().absolute().inset_0().bg(linear_gradient(
                180.,
                linear_color_stop(gpui::black().opacity(0.32), 0.),
                linear_color_stop(gpui::black().opacity(0.02), 0.95),
            )))
            .child(
                div()
                    .relative()
                    .size_full()
                    .p(px(if large { 16. } else { 11. }))
                    .flex()
                    .flex_col()
                    .items_start()
                    .border_1()
                    .border_color(white().opacity(0.15))
                    .rounded(px(15.))
                    .hover(|s| s.border_color(white().opacity(0.5)))
                    .child(
                        display(tile.name.clone(), if large { 22. } else { 18. })
                            .w_full()
                            .text_color(white())
                            .truncate(),
                    )
                    .child(
                        div()
                            .mt_1()
                            .text_size(px(12.))
                            .text_color(white().opacity(0.84))
                            .child(plural(tile.songs, "song", "songs")),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .id(("browse-shuffle", i))
                            .size(px(32.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(white().opacity(0.16))
                            .border_1()
                            .border_color(white().opacity(0.27))
                            .hover(|s| s.bg(white().opacity(0.32)))
                            .child(glyph("shuffle").size(px(16.)).text_color(white()))
                            .tooltip(move |w, cx| {
                                gpui_component::tooltip::Tooltip::new(format!(
                                    "Shuffle {tile_name}"
                                ))
                                .build(w, cx)
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.play_rule(mix.clone(), reason.clone());
                            })),
                    ),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                // The genre's or decade's songs: the Songs page with its rule.
                this.search
                    .update(cx, |s, cx| s.set_value(rule.clone(), window, cx));
                this.search_on(Page::Songs, cx);
            }))
    }

    /// Rules: one line of chips that scrolls sideways when it does not fit (the wheel's up and
    /// down still move the page). Each chip puts its rule in the search field; a wide page
    /// shows the rule too.
    fn rules_section(&self, content: f32, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        let wide = content >= 1260.;
        div()
            .px_8()
            .flex()
            .flex_col()
            .child(self.part_head("Quick filters", None, cx))
            .child(
                div()
                    .id("search-rules")
                    .overflow_x_scroll()
                    .sideways_only()
                    .flex()
                    .gap_2()
                    .children(RULE_EXAMPLES.iter().enumerate().map(|(i, (name, rule))| {
                        let rule = *rule;
                        div()
                            .id(("search-rule", i))
                            .flex_shrink_0()
                            .h(px(32.))
                            .px(px(13.))
                            .rounded_full()
                            .border_1()
                            .border_color(p.line)
                            .text_size(px(13.))
                            .cursor_pointer()
                            .hover(|s| s.bg(p.raised).border_color(p.accent.opacity(0.4)))
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                glyph(match i {
                                    0 => "heart",
                                    1 => "history",
                                    2 => "play",
                                    3 => "signal",
                                    _ => "recent",
                                })
                                .size(px(14.))
                                .text_color(p.accent),
                            )
                            .child(div().child(*name))
                            .when(wide, |el| {
                                el.child(
                                    faint(rule, cx).font_family("Consolas").text_size(px(11.5)),
                                )
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.search_for(rule, window, cx)
                            }))
                    })),
            )
    }

    // ---- While typing ----

    /// Nothing matches: a round icon, what to try, then Rules and Recent.
    fn nothing_found(&self, _text: &str, content: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        div()
            .flex()
            .flex_col()
            .gap_6()
            .child(
                div()
                    .px_8()
                    .pt_8()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .size(px(64.))
                            .mb_3()
                            .rounded_full()
                            .bg(p.raised)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(glyph("search").size(px(28.)).text_color(p.accent)),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .text_size(px(18.))
                            .font_weight(FontWeight::BOLD)
                            .child("No matches in your library"),
                    )
                    .child(
                        meta(
                            "Try a shorter title, an artist’s name or a quick filter.",
                            cx,
                        )
                        .w_full()
                        .text_center(),
                    )
                    .child(
                        div().mt_3().child(
                            super::widgets::small_button("clear-failed-search", "Clear search")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.search.update(cx, |s, cx| {
                                        s.set_value("", window, cx);
                                        s.focus(window, cx);
                                    });
                                    this.search_tab = SearchTab::All;
                                    cx.notify();
                                })),
                        ),
                    ),
            )
            .child(self.rules_section(content, cx))
            .children(self.recent_section(content, cx))
            .into_any_element()
    }

    fn everything_found(
        &self,
        text: &str,
        words: &[String],
        found: &Found,
        content: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let wide = content >= WIDE;
        let best = found.best.as_ref().map(|b| {
            let key = match b {
                Best::Song(t) => format!("song:{}", t.id),
                Best::Album(a) => format!("album:{}", a.key),
                Best::Artist(a) => format!("artist:{}", a.name),
            };
            super::catalogue_ui::arrive(
                div().child(self.best_card(
                    b,
                    if wide && !found.songs.is_empty() {
                        (content * 0.41).min(456.)
                    } else {
                        content
                    },
                    wide && !found.songs.is_empty(),
                    found.songs.len().min(SONGS),
                    cx,
                )),
                ("found-best", key),
                cx,
            )
        });
        let songs = (!found.songs.is_empty()).then(|| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(super::catalogue_ui::arrive(
                    self.part_head("Songs", Some((found.song_count, SearchTab::Songs)), cx),
                    "found-part-songs",
                    cx,
                ))
                .children(
                    found
                        .songs
                        .iter()
                        .take(SONGS)
                        .enumerate()
                        .map(|(i, t)| self.song_row(i, t, words, false, cx)),
                )
        });
        let top = div()
            .px_8()
            .flex()
            .when(wide, |el| el.flex_row().items_start().gap(px(28.)))
            .when(!wide, |el| el.flex_col().gap_4())
            .children(best)
            .children(songs);
        let albums = (!found.albums.is_empty()).then(|| {
            let tiles: Vec<AnyElement> = album_groups(found.albums.clone())
                .iter()
                .zip(&found.albums)
                .enumerate()
                .map(|(j, (g, a))| {
                    let tile = self.search_tile(
                        9_000 + j,
                        g,
                        false,
                        words,
                        ("album", a.key.clone()),
                        TILE,
                        cx,
                    );
                    super::catalogue_ui::arrive(tile, ("found-album", &a.key), cx)
                })
                .collect();
            div()
                .pt_6()
                .child(super::catalogue_ui::arrive(
                    div().px_8().child(self.part_head(
                        "Albums",
                        Some((found.album_count, SearchTab::Albums)),
                        cx,
                    )),
                    "found-part-albums",
                    cx,
                ))
                .child(self.shelf_row(90, tiles, cx))
        });
        let artist_tiles = |size: f32, cx: &mut Context<Self>| -> Vec<AnyElement> {
            artist_groups(found.artists.clone())
                .iter()
                .zip(&found.artists)
                .enumerate()
                .map(|(j, (g, a))| {
                    let tile = self.search_tile(
                        9_500 + j,
                        g,
                        true,
                        words,
                        ("artist", a.name.clone()),
                        size,
                        cx,
                    );
                    super::catalogue_ui::arrive(tile, ("found-artist", &a.name), cx)
                })
                .collect()
        };
        let lyric_rows = |cx: &mut Context<Self>| {
            div()
                .flex()
                .flex_col()
                .child(super::catalogue_ui::arrive(
                    self.part_head(
                        "In the lyrics",
                        Some((found.lyric_count, SearchTab::Lyrics)),
                        cx,
                    ),
                    "found-part-lyrics",
                    cx,
                ))
                .children(found.lyrics.iter().take(LYRICS).enumerate().map(|(i, m)| {
                    super::catalogue_ui::arrive(
                        self.lyric_row(i, text, m, cx),
                        ("found-lyric", &m.track.id, &m.line),
                        cx,
                    )
                }))
        };
        let (has_artists, has_lyrics) = (!found.artists.is_empty(), !found.lyrics.is_empty());
        // Artists and the lyrics share one line when there is room for both.
        let last: Option<AnyElement> = if wide && has_artists && has_lyrics {
            let tiles = artist_tiles(ARTIST_TILE, cx);
            Some(
                div()
                    .px_8()
                    .pt_6()
                    .flex()
                    .items_start()
                    .gap(px(28.))
                    .child(
                        div()
                            .w(px((content * 0.41).min(456.)))
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .child(super::catalogue_ui::arrive(
                                self.part_head("Artists", None, cx),
                                "found-part-artists",
                                cx,
                            ))
                            .child(
                                div()
                                    .id("search-artists-line")
                                    .overflow_x_scroll()
                                    .sideways_only()
                                    .child(div().flex().gap(px(16.)).children(tiles)),
                            ),
                    )
                    .child(div().flex_1().min_w_0().child(lyric_rows(cx)))
                    .into_any_element(),
            )
        } else {
            let artists = has_artists.then(|| {
                let tiles = artist_tiles(TILE, cx);
                div()
                    .pt_6()
                    .child(super::catalogue_ui::arrive(
                        div().px_8().child(self.part_head("Artists", None, cx)),
                        "found-part-artists",
                        cx,
                    ))
                    .child(self.shelf_row(91, tiles, cx))
            });
            let lyrics = has_lyrics.then(|| div().px_8().pt_6().child(lyric_rows(cx)));
            Some(
                div()
                    .flex()
                    .flex_col()
                    .children(artists)
                    .children(lyrics)
                    .into_any_element(),
            )
        };
        div()
            .flex()
            .flex_col()
            .child(top)
            .children(albums)
            .children(last)
            .into_any_element()
    }

    /// The Songs chip: how many, Shuffle (all that match), the rows, and "Show all".
    fn songs_found(&self, words: &[String], found: &Found, cx: &mut Context<Self>) -> AnyElement {
        if found.songs.is_empty() {
            return div()
                .px_8()
                .child(meta("No songs match.", cx))
                .into_any_element();
        }
        div()
            .px_8()
            .flex()
            .flex_col()
            .child(
                div()
                    .pb_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(meta(plural(found.song_count, "song", "songs"), cx))
                    .child(
                        Button::new("search-shuffle")
                            .primary()
                            .icon(icon("shuffle"))
                            .label("Shuffle")
                            .on_click(cx.listener(|this, _, _, cx| this.shuffle_found(cx))),
                    ),
            )
            .children(
                found
                    .songs
                    .iter()
                    .enumerate()
                    .map(|(i, t)| self.song_row(i, t, words, true, cx)),
            )
            .children(self.show_all(SearchTab::Songs, found.song_count, found.songs.len(), cx))
            .into_any_element()
    }

    /// The Albums chip (a grid) or the Artists chip (a grid of round photos).
    fn groups_found(
        &self,
        words: &[String],
        found: &Found,
        round: bool,
        content: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (groups, keys, total, tab, base): (Vec<Group>, Vec<(&'static str, String)>, _, _, _) =
            if round {
                (
                    artist_groups(found.artists.clone()),
                    found
                        .artists
                        .iter()
                        .map(|a: &ArtistSummary| ("artist", a.name.clone()))
                        .collect(),
                    found.artist_count,
                    SearchTab::Artists,
                    9_500,
                )
            } else {
                (
                    album_groups(found.albums.clone()),
                    found
                        .albums
                        .iter()
                        .map(|a| ("album", a.key.clone()))
                        .collect(),
                    found.album_count,
                    SearchTab::Albums,
                    9_000,
                )
            };
        if groups.is_empty() {
            let none = if round {
                "No artists match."
            } else {
                "No albums match."
            };
            return div().px_8().child(meta(none, cx)).into_any_element();
        }
        let columns = ((content + GAP) / (TILE + GAP)).floor().max(1.) as usize;
        let shown = groups.len();
        let tiles: Vec<AnyElement> = groups
            .iter()
            .zip(keys)
            .enumerate()
            .map(|(j, (g, key))| {
                self.search_tile(base + j, g, round, words, key, TILE, cx)
                    .into_any_element()
            })
            .collect();
        let mut rows = vec![];
        let mut tiles = tiles.into_iter().peekable();
        while tiles.peek().is_some() {
            let row: Vec<AnyElement> = tiles.by_ref().take(columns).collect();
            rows.push(div().flex().gap(px(GAP)).children(row));
        }
        div()
            .px_8()
            .flex()
            .flex_col()
            .gap_6()
            .children(rows)
            .children(self.show_all(tab, total, shown, cx))
            .into_any_element()
    }

    /// The last row of a chip page that shows fewer than all: it opens that page with the
    /// search, as the chip did before.
    fn show_all(
        &self,
        tab: SearchTab,
        total: usize,
        shown: usize,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if self.found_for != tab || total <= shown {
            return None;
        }
        let p = pal(cx);
        let (name, page) = match tab {
            SearchTab::Albums => ("Albums", Page::Albums),
            SearchTab::Artists => ("Artists", Page::Artists),
            _ => ("Songs", Page::Songs),
        };
        Some(
            div()
                .id("search-show-all")
                .mt_2()
                .px_2()
                .py(px(10.))
                .rounded(px(8.))
                .text_size(px(13.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.accent)
                .cursor_pointer()
                .hover(|s| s.bg(p.raised.opacity(0.6)))
                .child(format!("Show all {} in {name}", count(total)))
                .on_click(cx.listener(move |this, _, _, cx| this.search_on(page.clone(), cx))),
        )
    }

    fn lyrics_found(&self, text: &str, found: &[LyricMatch], cx: &mut Context<Self>) -> AnyElement {
        if found.is_empty() {
            return div()
                .px_8()
                .child(meta(
                    if text.chars().count() < 3 {
                        "Type three letters or more to look in the lyrics.".to_string()
                    } else {
                        format!("No lyrics hold “{text}”.")
                    },
                    cx,
                ))
                .into_any_element();
        }
        div()
            .px_8()
            .flex()
            .flex_col()
            .children(
                found
                    .iter()
                    .enumerate()
                    .map(|(i, m)| self.lyric_row(i, text, m, cx)),
            )
            .into_any_element()
    }

    /// The best match's cover file (an artist's: a cover of theirs), for the card's colour.
    fn best_art(best: &Best) -> Option<String> {
        match best {
            Best::Song(t) => t.artwork.clone(),
            Best::Album(a) => a.artwork.clone(),
            Best::Artist(a) => a.artwork.clone(),
        }
    }

    /// A wide search uses the height of the song list for the record sleeve. On a
    /// narrow page the match becomes a compact row above the songs.
    fn best_card(
        &self,
        best: &Best,
        width: f32,
        beside: bool,
        rows: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = pal(cx);
        let tall = beside && rows >= 4;
        let tiny = width < 370.;
        let height = if tall {
            36. + rows as f32 * 56.
        } else if beside && rows == 3 {
            186.
        } else if tiny {
            122.
        } else {
            144.
        };
        let size = if tall {
            height - 168.
        } else if tiny {
            68.
        } else {
            (height - 32.).min(width * 0.29)
        };
        let info = Self::best_art(best).and_then(|path| self.cached_look(&path));
        let blur = info.as_ref().and_then(|l| l.blur.clone());
        let (kind, name, detail, picture): (&str, String, Vec<String>, AnyElement) = match best {
            Best::Song(t) => (
                "Song",
                t.title.clone(),
                vec![
                    t.display_artist().to_owned(),
                    if t.album.eq_ignore_ascii_case(&t.title) {
                        String::new()
                    } else {
                        t.album.clone()
                    },
                ],
                super::widgets::artwork_rounded(Some(&**t), size, 12., cx),
            ),
            Best::Album(a) => (
                "Album",
                a.album.clone(),
                vec![
                    a.artist.clone(),
                    if a.year > 0 {
                        a.year.to_string()
                    } else {
                        String::new()
                    },
                    // A source may not say how many songs: no "0 songs".
                    if a.tracks > 0 {
                        plural(a.tracks, "song", "songs")
                    } else {
                        String::new()
                    },
                ],
                super::widgets::cover_rounded(a.artwork.as_deref(), &a.key, size, 12., cx),
            ),
            Best::Artist(a) => (
                "Artist",
                a.name.clone(),
                vec![
                    plural(a.tracks, "song", "songs"),
                    plural(a.albums, "album", "albums"),
                ],
                self.artist_photo_or(&a.name, a.artwork.as_deref(), size, cx),
            ),
        };
        let detail = detail
            .into_iter()
            .filter(|d| !d.trim().is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let mark = match best {
            Best::Song(t) if self.settings.server_mark => super::marks::track_mark(t, 11., cx),
            _ => None,
        };
        let round = matches!(best, Best::Artist(_));
        let portrait = match best {
            Best::Artist(a) if tall => self
                .artist_images
                .get(&a.name)
                .and_then(|path| path.as_deref())
                .and_then(|path| super::thumbs::for_size(path, width)),
            _ => None,
        };
        let photo = portrait.is_some();
        // The cover's colour (or the accent until it is measured), under a veil: dark in the
        // dark look, light in the day look, so the text reads on any cover.
        let tint = info.map_or(p.accent, |l| l.vivid);
        let (from, to, edge) = if p.dark {
            (
                hsla(tint.h, tint.s.min(0.55), 0.24, 1.),
                hsla(tint.h, tint.s.min(0.4), 0.15, 1.),
                white().opacity(0.09),
            )
        } else {
            (
                hsla(tint.h, tint.s.min(0.55), 0.86, 1.),
                hsla(tint.h, tint.s.min(0.4), 0.93, 1.),
                white().opacity(0.75),
            )
        };
        let (play, second) = (best.clone(), best.clone());
        let open = best.clone();
        let buttons = div()
            .flex()
            .gap_2()
            .pt(px(8.))
            .child(
                self.pill("search-best-play", "play", "Play", true, true, cx)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.play_best(&play, false);
                    })),
            )
            .child(match best {
                Best::Song(_) => self
                    .pill("search-best-next", "queue", "Play next", false, true, cx)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if let Best::Song(t) = &second {
                            this.remember_search("song", &t.id);
                            this.play_next(vec![(**t).clone()]);
                        }
                    })),
                _ => self
                    .pill("search-best-shuffle", "shuffle", "Shuffle", false, true, cx)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.play_best(&second, true);
                    })),
            });
        let words_col = div()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(3.))
            .when(tall, |el| el.w_full())
            .when(!tall, |el| el.flex_1())
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .items_center()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.ink.opacity(0.79))
                    .child(format!("Top result · {kind}")),
            )
            .child(
                div()
                    .w_full()
                    .font_family(display_font())
                    .text_size(px(if tall {
                        27.
                    } else if tiny {
                        18.
                    } else {
                        23.
                    }))
                    .line_height(px(if tall { 32. } else { 27. }))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.ink)
                    .truncate()
                    .child(name.clone()),
            )
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_size(px(13.))
                    .text_color(p.ink.opacity(0.86))
                    .children(mark)
                    .child(div().min_w_0().truncate().child(detail.clone())),
            )
            .child(buttons);
        let picture = div()
            .flex_none()
            .size(px(size))
            .rounded(if round { px(size) } else { px(12.) })
            .shadow_md()
            .child(picture)
            .into_any_element();
        let picture = if tall && !round && self.library_sleeves {
            super::studio::vinyl_sleeve(picture, size, 0., cx)
        } else {
            picture
        };
        div()
            .id("search-best")
            .relative()
            .flex_none()
            .overflow_hidden()
            .w(px(width))
            .h(px(height))
            .rounded(px(20.))
            .border_1()
            .border_color(edge)
            .bg(to)
            .when_some(portrait.or(blur), |el, file| {
                el.child(
                    img(file)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                )
            })
            .when(photo, |el| {
                el.child(div().absolute().inset_0().bg(linear_gradient(
                    180.,
                    linear_color_stop(to.opacity(0.02), 0.16),
                    linear_color_stop(to.opacity(0.99), 0.76),
                )))
            })
            .when(!photo, |el| {
                el.child(div().absolute().inset_0().bg(linear_gradient(
                    if tall { 160. } else { 105. },
                    linear_color_stop(from.opacity(if p.dark { 0.51 } else { 0.76 }), 0.),
                    linear_color_stop(to.opacity(0.97), 0.90),
                )))
            })
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .when(tall, |el| {
                        el.p(px(18.)).flex_col().justify_between().items_start()
                    })
                    .when(!tall, |el| {
                        el.p(px(if tiny { 10. } else { 15. }))
                            .items_center()
                            .gap(px(if tiny { 10. } else { 18. }))
                    })
                    .when(photo, |el| el.justify_end())
                    .when(!photo, |el| el.child(picture))
                    .child(words_col),
            )
            .tooltip(move |w, cx| {
                gpui_component::tooltip::Tooltip::new(format!("{name} · {detail}")).build(w, cx)
            })
            .cursor_pointer()
            .hover(|s| s.border_color(p.accent.opacity(0.60)))
            .on_click(cx.listener(move |this, _, window, cx| match &open {
                Best::Song(_) => this.play_best(&open, false),
                Best::Album(a) => {
                    this.remember_search("album", &a.key);
                    this.navigate(album_page_of(a), window, cx);
                }
                Best::Artist(a) => {
                    this.remember_search("artist", &a.name);
                    this.navigate(Page::Artist(a.name.clone()), window, cx);
                }
            }))
            .into_any_element()
    }

    fn play_best(&mut self, best: &Best, shuffle: bool) {
        let (kind, key) = match best {
            Best::Song(t) => ("song", t.id.clone()),
            Best::Album(a) => ("album", a.key.clone()),
            Best::Artist(a) => ("artist", a.name.clone()),
        };
        self.remember_search(kind, &key);
        let mut tracks = match best {
            Best::Song(t) => vec![(**t).clone()],
            Best::Album(a) => self.library.album_tracks(&a.key).unwrap_or_default(),
            Best::Artist(a) => self
                .library
                .search(&format!(
                    "artist = {0} or album_artist = {0}",
                    quote(&a.name)
                ))
                .unwrap_or_default(),
        };
        if shuffle {
            tracks.shuffle(&mut rand::thread_rng());
            self.play_tracks(tracks, &format!("Shuffled · {FROM_SEARCH}"));
        } else {
            self.play_tracks(tracks, FROM_SEARCH);
        }
    }

    /// The Songs chip's Shuffle: every song that matches, shuffled.
    fn shuffle_found(&mut self, cx: &mut Context<Self>) {
        let text = self.search_text(cx);
        let (library, sender) = (self.library.clone(), self.sender.clone());
        std::thread::spawn(move || {
            let mut tracks = library.search(&text).unwrap_or_default();
            tracks.retain(|t| !t.missing);
            if tracks.is_empty() {
                return;
            }
            tracks.shuffle(&mut rand::thread_rng());
            let items = tracks
                .into_iter()
                .map(|track| QueueItem {
                    track: track.into(),
                    reason: format!("Shuffled · {FROM_SEARCH}"),
                })
                .collect();
            let _ = sender.send(Event::Play(items, None));
        });
    }

    /// An album or artist found: its cover or round photo, the name with the matching letters
    /// lit, and the line under it. A press opens it.
    #[allow(clippy::too_many_arguments)]
    fn search_tile(
        &self,
        index: usize,
        group: &Group,
        round: bool,
        words: &[String],
        remember: (&'static str, String),
        size: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = pal(cx);
        let open = group.page.clone();
        let art = if round {
            self.artist_photo(&group.title, size, cx)
        } else {
            super::widgets::cover_in(group.artwork.as_deref(), false, &group.seed, size, cx)
        };
        let glow = (!round && super::motion::enabled(cx))
            .then(|| self.cover_glow(group.artwork.as_deref(), cx));
        tile_shell(
            ("search-tile", index).into(),
            size,
            round,
            art,
            (size >= TILE).then(|| {
                self.cover_play(index, group.page.clone(), size, cx)
                    .into_any_element()
            }),
            glow,
            lit(&group.title, words, p.accent).into_any_element(),
            (!round || size >= TILE).then(|| self.group_line(group, round, cx).into_any_element()),
        )
        .on_click(cx.listener(move |this, _, window, cx| {
            this.remember_search(remember.0, &remember.1);
            this.navigate(open.clone(), window, cx);
        }))
    }

    /// A song: cover, the title (lit) above the artist (and the album on the Songs chip), and
    /// its length. A press plays it and the songs found after it.
    fn song_row(
        &self,
        i: usize,
        track: &Track,
        words: &[String],
        with_album: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = track.id.clone();
        let next = track.id.clone();
        let roomy = self.cat.search_width.get() > 975.
            || (with_album && self.cat.search_width.get() > 605.);
        let tools = div()
            .flex_none()
            .flex()
            .items_center()
            .gap_3()
            .when(roomy && self.big_opts.format_chip, |el| {
                el.children(super::badge::quality_badge(
                    ("search-quality", i),
                    track,
                    11.,
                    pal(cx).ink_2,
                ))
            })
            .child(
                div()
                    .id(("found-next", i))
                    .size(px(27.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(0.)
                    .group_hover("found-song", |s| s.opacity(1.))
                    .bg(pal(cx).raised)
                    .hover(|s| s.bg(pal(cx).accent_soft))
                    .cursor_pointer()
                    .child(glyph("queue").size(px(15.)).text_color(pal(cx).ink))
                    .tooltip(|w, cx| {
                        gpui_component::tooltip::Tooltip::new("Play next").build(w, cx)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if let Some(t) = this
                            .found
                            .as_ref()
                            .and_then(|f| f.songs.iter().find(|t| t.id == next))
                            .cloned()
                        {
                            this.remember_search("song", &next);
                            this.play_next(vec![t]);
                            cx.notify();
                        }
                    })),
            );
        let row = self.found_song(
            ("search-song", i).into(),
            track,
            words,
            with_album,
            Some(tools.into_any_element()),
            move |this, _| this.play_found(&id),
            cx,
        );
        super::catalogue_ui::arrive(row, ("found-song", &track.id), cx)
    }

    /// Search's song row, the library's and each source's: cover, the title (lit) above the
    /// artist (and the album), `extra` (a source's Add), its length; `press` plays.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn found_song(
        &self,
        key: ElementId,
        track: &Track,
        words: &[String],
        with_album: bool,
        extra: Option<AnyElement>,
        press: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = pal(cx);
        let playing = self
            .playback
            .current
            .as_ref()
            .is_some_and(|c| c.track.id == track.id);
        let chosen = self.selection.ids.contains(&track.id);
        let second = if with_album && !track.album.is_empty() {
            format!("{} · {}", track.artist, track.album)
        } else {
            track.artist.clone()
        };
        div()
            .id(key)
            .group("found-song")
            .tooltip({
                let text = format!("{} · {}", track.title, track.display_artist());
                move |w, cx| gpui_component::tooltip::Tooltip::new(text.clone()).build(w, cx)
            })
            .relative()
            // A source's song not out yet: greyed (a press does not start it).
            .when(super::catalogue_ui::not_out(&track.id), |el| {
                el.opacity(0.45)
            })
            .flex()
            .items_center()
            .gap_3()
            .px_2()
            .py(px(6.))
            .rounded(px(11.))
            .cursor_pointer()
            .when(chosen, |el| {
                // Moved to with an arrow key: brought into view, clear of the title bar
                // and the player the page fades under.
                let (reveal, scroll) = (self.search_reveal.clone(), self.page_scroll.clone());
                el.bg(p.accent_soft).relative().child(
                    canvas(
                        move |row: Bounds<Pixels>, window, _| {
                            if !reveal.take() {
                                return;
                            }
                            let (view, at) = (scroll.bounds(), scroll.offset());
                            let (top, foot) = (view.top() + px(80.), view.bottom() - px(120.));
                            let by = if row.top() < top {
                                top - row.top()
                            } else if row.bottom() > foot {
                                foot - row.bottom()
                            } else {
                                return;
                            };
                            scroll.set_offset(point(at.x, (at.y + by).min(px(0.))));
                            window.request_animation_frame();
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
            })
            .hover(|s| s.bg(p.raised.opacity(0.6)))
            .active(|s| s.bg(p.raised))
            // A source's cover still on its way: the plain tile, then it fades in on it.
            .child(super::widgets::cover_in(
                track.artwork.as_deref(),
                track.artwork.is_none()
                    && track
                        .catalogue
                        .as_ref()
                        .is_some_and(|c| !c.picture.trim().is_empty()),
                &super::widgets::track_seed(track),
                44.,
                cx,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .when(playing, |el| el.text_color(p.accent))
                            .child(lit(&track.title, words, p.accent)),
                    )
                    .child(
                        self.marked(
                            track,
                            div()
                                .text_size(px(12.))
                                .text_color(p.ink_2)
                                .child(lit(&second, words, p.accent)),
                            cx,
                        ),
                    ),
            )
            .children(extra)
            .child(
                faint(super::widgets::length(track.duration), cx)
                    .min_w(px(33.))
                    .text_right()
                    .flex_none(),
            )
            .children(place_note(&track.id))
            .on_click(cx.listener(move |this, _, _, cx| press(this, cx)))
    }

    /// A line of lyrics with the words lit, and its song under it; a press plays the song.
    fn lyric_row(&self, i: usize, text: &str, found: &LyricMatch, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        let line = format!("“{}”", found.line);
        let track = found.track.clone();
        div().child(
            div()
                .id(("search-lyric", i))
                .flex()
                .items_center()
                .gap_3()
                .px_2()
                .py(px(6.))
                .rounded(px(9.))
                .cursor_pointer()
                .hover(|s| s.bg(p.raised.opacity(0.6)))
                .active(|s| s.bg(p.raised))
                .child(artwork(Some(&found.track), 38., cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_size(px(14.)).truncate().child(lit(
                            &line,
                            &[text.to_lowercase()],
                            p.accent,
                        )))
                        .child(
                            meta(
                                format!("{} · {}", found.track.title, found.track.artist),
                                cx,
                            )
                            .truncate(),
                        ),
                )
                .on_click(cx.listener(move |this, _, _, _| {
                    this.remember_search("song", &track.id);
                    this.play_tracks(vec![track.clone()], FROM_SEARCH)
                })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{BROWSE_BY, decade_tiles, lit_ranges, lit_words, saved_browse_decades};
    use needle_core::{database::Library, model::Track};

    fn words(text: &str) -> Vec<String> {
        lit_words(text)
    }

    #[test]
    fn lights_every_match_whatever_the_case() {
        assert_eq!(lit_ranges("Half Moon Diner", &words("moon")), vec![5..9]);
        assert_eq!(
            lit_ranges("Moonrise moon", &words("MOON")),
            vec![0..4, 9..13]
        );
        assert_eq!(
            lit_ranges("Blue Moon Motel", &words("moon mo")),
            vec![5..9, 10..12]
        );
    }

    #[test]
    fn joins_overlaps_and_keeps_char_bounds() {
        assert_eq!(lit_ranges("aaaa", &words("aa")), vec![0..4]);
        assert_eq!(lit_ranges("Café Über", &words("über")), vec![6..11]);
        assert!(lit_ranges("Moon", &words("rating >= 4")).is_empty());
    }

    #[test]
    fn browse_keeps_its_choice_and_counts_decades() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("data")).unwrap();
        // The first time: genres.
        assert!(!saved_browse_decades(&library));
        library.set_json(BROWSE_BY, &"decades").unwrap();
        assert!(saved_browse_decades(&library));
        library.set_json(BROWSE_BY, &"genres").unwrap();
        assert!(!saved_browse_decades(&library));

        for (id, year) in [("a", 2021), ("b", 2024), ("c", 1998), ("d", 0)] {
            let path = dir.path().join(format!("{id}.flac"));
            std::fs::write(&path, b"").unwrap();
            library
                .upsert(&Track {
                    id: id.into(),
                    path: path.to_string_lossy().into_owned(),
                    title: id.into(),
                    year,
                    ..Default::default()
                })
                .unwrap();
        }
        let decades = decade_tiles(&library);
        let shown: Vec<_> = decades
            .iter()
            .map(|d| (d.name.as_str(), d.songs, d.rule.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("2020s", 2, "year >= 2020 and year < 2030"),
                ("1990s", 1, "year >= 1990 and year < 2000"),
            ]
        );
        // The rule finds the decade's songs.
        assert_eq!(library.search(&decades[0].rule).unwrap().len(), 2);
    }
}
