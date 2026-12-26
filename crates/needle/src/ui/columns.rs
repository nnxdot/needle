//! The song table's columns: choose them (right-click the header), drag to reorder, drag an
//! edge to resize, click to sort. Saved in the settings.
use super::{AppView, Sort, menus::Entry, motion, pal, widgets::glyph};
use gpui::{prelude::*, *};
use gpui_component::ActiveTheme;
use needle_core::model::{ColumnSetting, Track};

/// Every column: key, header, sort field, default width.
pub const COLUMNS: &[(&str, &str, &str, f32)] = &[
    ("album", "Album", "album", 220.),
    ("album_artist", "Album artist", "album_artist", 160.),
    ("genre", "Genre", "genre", 120.),
    ("year", "Year", "year", 56.),
    ("quality", "Quality", "format", 92.),
    ("bitrate", "Bitrate", "bitrate", 76.),
    ("sample_rate", "Sample rate", "sample_rate", 88.),
    ("bpm", "BPM", "bpm", 52.),
    ("plays", "Plays", "play_count", 52.),
    ("last_played", "Last played", "last_played", 104.),
    ("added", "Added", "added_at", 96.),
    ("rating", "Rating", "rating", 84.),
    ("time", "Time", "duration", 52.),
];

pub fn defaults() -> Vec<ColumnSetting> {
    ["album", "quality", "time"]
        .iter()
        .map(|key| ColumnSetting {
            key: key.to_string(),
            width: width_of(key),
        })
        .collect()
}

fn width_of(key: &str) -> f32 {
    COLUMNS.iter().find(|c| c.0 == key).map_or(80., |c| c.3)
}
fn info(key: &str) -> Option<&'static (&'static str, &'static str, &'static str, f32)> {
    COLUMNS.iter().find(|c| c.0 == key)
}

fn day(timestamp: Option<i64>) -> String {
    timestamp
        .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%-d %b %Y")
                .to_string()
        })
        .unwrap_or_default()
}

/// What a column shows for a track.
pub fn cell_text(key: &str, track: &Track) -> String {
    match key {
        "album" => track.display_album().to_string(),
        "album_artist" => track.album_artist.clone(),
        "genre" => track.genre.clone(),
        "year" => {
            if track.year > 0 {
                track.year.to_string()
            } else {
                Default::default()
            }
        }
        "quality" => super::widgets::quality(track),
        "bitrate" => {
            if track.bitrate > 0 {
                format!("{} kbps", track.bitrate)
            } else {
                Default::default()
            }
        }
        "sample_rate" => {
            if track.sample_rate > 0 {
                {
                    let khz = track.sample_rate as f64 / 1000.;
                    if khz.fract() == 0. {
                        format!("{khz:.0} kHz")
                    } else {
                        format!("{khz:.1} kHz")
                    }
                }
            } else {
                Default::default()
            }
        }
        "bpm" => track.bpm.map(|b| format!("{b:.0}")).unwrap_or_default(),
        "plays" => {
            if track.play_count > 0 {
                track.play_count.to_string()
            } else {
                Default::default()
            }
        }
        "last_played" => day(track.last_played),
        "added" => day(Some(track.added_at)),
        "rating" => "★".repeat(track.rating.clamp(0, 5) as usize),
        "time" => super::widgets::length(track.duration),
        _ => String::new(),
    }
}

/// Numbers sit to the right.
fn right_aligned(key: &str) -> bool {
    matches!(
        key,
        "year" | "bitrate" | "sample_rate" | "bpm" | "plays" | "time"
    )
}

/// A column header being dragged to a new place.
#[derive(Clone)]
pub struct DraggedColumn(pub String);
/// A column edge being dragged; `serial` tells one drag from the next.
#[derive(Clone)]
pub struct ResizingColumn {
    pub key: String,
    pub serial: u64,
    /// The width the column is drawn at, and the widest it may grow to.
    pub shown: f32,
    pub max: f32,
}

/// Row parts that are not columns: the card's insets, its padding and outline, the row's
/// padding, number, cover, gaps, heart, more button.
const FIXED: f32 = super::lists::CARD_INSET * 2.
    + super::lists::CARD_PAD * 2.
    + 2.
    + super::lists::ROW_PAD * 2.
    + 28.
    + super::lists::ROW_COVER
    + 28.
    + 28.
    + 12. * 5.;
/// The title always keeps at least this much room.
const TITLE_ROOM: f32 = 200.;
/// The keys of the title's need in `column_needs`: on one line (compact rows), on two.
const TITLE_ONE: &str = "(title on one line)";
const TITLE_TWO: &str = "(title on two lines)";

/// The fixed parts of a row; an album's rows have no cover.
fn fixed(album_view: bool) -> f32 {
    if album_view {
        FIXED - super::lists::ROW_COVER - 12.
    } else {
        FIXED
    }
}

pub(super) fn table_fits(
    width: f32,
    columns: &[ColumnSetting],
    album_view: bool,
    compact: bool,
) -> bool {
    let parts = fixed(album_view) - if !album_view && compact { 16. } else { 0. };
    let total = columns.iter().map(|col| col.width + 12.).sum::<f32>();
    width >= parts + total + TITLE_LEAST
}

/// Room left beyond the title's minimum.
pub fn spare(width: f32, columns: &[ColumnSetting]) -> f32 {
    (width - FIXED - columns.iter().map(|c| c.width + 12.).sum::<f32>() - TITLE_ROOM).max(0.)
}

/// The title's least room in a row: past it, the row scrolls sideways in the card.
pub const TITLE_LEAST: f32 = 134.;

/// A narrow page can tuck away automatic columns without losing the user's
/// chosen widths or order. Always retain the title and any custom columns.
fn fit_automatic_columns(
    columns: &mut Vec<ColumnSetting>,
    room: f32,
    sorted: Option<&str>,
    manual: &[&str],
) {
    let used = |cols: &[ColumnSetting]| cols.iter().map(|c| c.width + 12.).sum::<f32>();
    for key in ["album", "quality", "rating", "time"] {
        if used(columns) + TITLE_LEAST <= room {
            break;
        }
        if !manual.contains(&key) && !info(key).is_some_and(|col| sorted == Some(col.2)) {
            columns.retain(|c| c.key != key);
        }
    }
}

/// The room a column's name takes in the header (with its sort arrow).
fn name_width(key: &str) -> f32 {
    info(key).map_or(60., |c| c.1.chars().count() as f32 * 6.4 + 22.)
}

/// Whether a column was resized by hand (it then keeps its width).
fn by_hand(column: &ColumnSetting) -> bool {
    (column.width - width_of(&column.key)).abs() > 0.5
}

/// The most room a column takes by itself (it can be resized wider by hand).
fn cap(key: &str) -> f32 {
    match key {
        "album" => 300.,
        "album_artist" => 240.,
        "genre" => 180.,
        "quality" => 150.,
        "last_played" | "added" => 112.,
        _ => 120.,
    }
}

/// The room a column's value for this track takes (a measure from its letters; the album's
/// text is a little larger).
fn text_width(key: &str, track: &Track) -> f32 {
    match key {
        "quality" => super::lists::badge_text(track, false).chars().count() as f32 * 6.4 + 34.,
        "rating" => 84.,
        "album" => cell_text(key, track).chars().count() as f32 * 7.1 + 10.,
        _ => cell_text(key, track).chars().count() as f32 * 6.8 + 8.,
    }
}

/// Whether the column shows something for this track.
fn has_value(key: &str, track: &Track) -> bool {
    match key {
        "rating" => true,
        "quality" => !track.format.is_empty(),
        _ => !cell_text(key, track).is_empty(),
    }
}

struct Ghost(SharedString);
impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        div()
            .px_2()
            .py_1()
            .map(|el| super::glass::pane(el, 6., 10., cx.theme().popover, cx))
            // macOS: no shadow under the dragged column's name, as before.
            .when(cfg!(target_os = "macos"), |el| el.shadow(vec![]))
            .border_1()
            .border_color(p.accent)
            .text_size(px(12.))
            .child(self.0.clone())
    }
}
struct Nothing;
impl Render for Nothing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

pub struct HeaderMenu {
    pub position: Point<Pixels>,
    pub serial: usize,
}

impl AppView {
    /// For each column with a value in some row of the page, the room its longest value
    /// needs (worked out once for each list). A column that is not in it shows nothing on
    /// this page.
    pub(super) fn column_needs(&self) -> std::collections::HashMap<String, f32> {
        let key = (
            self.generation as usize,
            self.tracks.len(),
            self.tracks.first().map_or(0, |t| t.track_number as usize),
        );
        if let Some((known, needs)) = self.list_measure.empty.borrow().as_ref()
            && *known == key
        {
            return needs.clone();
        }
        let mut needs = std::collections::HashMap::new();
        for (k, ..) in COLUMNS {
            let longest = self
                .tracks
                .iter()
                .filter(|t| has_value(k, t))
                .map(|t| text_width(k, t))
                .fold(None, |most: Option<f32>, w| {
                    Some(most.map_or(w, |m| m.max(w)))
                });
            if let Some(longest) = longest {
                needs.insert(k.to_string(), longest);
            }
        }
        // The title's own need: on one line in compact rows (its name, then the artist with
        // the source's mark), else the longer of its two lines.
        let (mut one, mut two) = (0f32, 0f32);
        for t in &self.tracks {
            let name = t.title.chars().count() as f32 * 7.4;
            let artist = t.display_artist().chars().count() as f32 * 6.5 + 16.;
            one = one.max(name + 8. + artist);
            two = two.max(name.max(artist));
        }
        needs.insert(TITLE_ONE.into(), one + 6.);
        needs.insert(TITLE_TWO.into(), two + 6.);
        *self.list_measure.empty.borrow_mut() = Some((key, needs.clone()));
        needs
    }

    /// The columns to draw. A column no row of the page has a value in is not drawn (it stays
    /// chosen, and comes back when a row has one). Each other column gets the room its longest
    /// value needs (within a cap), or the width it was resized to by hand; the title takes the
    /// room left. When the title would get too narrow, the text columns squeeze (to 100 px);
    /// what still does not fit scrolls sideways inside the card. The album column hides on
    /// album pages.
    pub(super) fn visible_columns(&self, width: f32, album_view: bool) -> Vec<ColumnSetting> {
        let needs = self.column_needs();
        // Check before auto-fitting. Otherwise measuring a label changes its width
        // and makes it indistinguishable from a column the listener dragged.
        let manual: Vec<&str> = self
            .settings
            .columns
            .iter()
            .filter(|c| by_hand(c))
            .map(|c| c.key.as_str())
            .collect();
        let auto = |c: &ColumnSetting| !manual.contains(&c.key.as_str());
        let mut columns: Vec<ColumnSetting> = self
            .settings
            .columns
            .iter()
            .filter(|c| info(&c.key).is_some() && !(album_view && c.key == "album"))
            .filter(|c| c.key == "rating" || needs.contains_key(&c.key))
            .cloned()
            .collect();
        // Songs in order of their rating show their stars, to rate them at a glance.
        if self.by_rating() && !columns.iter().any(|c| c.key == "rating") {
            let at = columns
                .iter()
                .position(|c| c.key == "time")
                .unwrap_or(columns.len());
            columns.insert(
                at,
                ColumnSetting {
                    key: "rating".into(),
                    width: width_of("rating"),
                },
            );
        }
        for c in columns.iter_mut() {
            if auto(c) && c.key != "rating" {
                let need = needs.get(&c.key).copied().unwrap_or(0.);
                c.width = need.max(name_width(&c.key)).min(cap(&c.key));
            }
        }
        let fixed = fixed(album_view)
            - if !album_view && self.list_row_height() < 50. {
                16.
            } else {
                0.
            };
        let room = |cols: &[ColumnSetting]| {
            width - fixed - cols.iter().map(|c| c.width + 12.).sum::<f32>()
        };
        // The title's need comes first: the text columns give way to it (down to 100 px),
        // and only then does the title go below its need (to its least, then the rows scroll
        // sideways).
        let compact = self.list_row_height() < 50.;
        let title_need = needs
            .get(if compact { TITLE_ONE } else { TITLE_TWO })
            .copied()
            .unwrap_or(TITLE_ROOM)
            .clamp(TITLE_ROOM, 460.);
        let deficit = title_need - room(&columns);
        if deficit > 0. {
            let text = ["album", "album_artist", "genre"];
            let least = |c: &ColumnSetting| name_width(&c.key).max(100.);
            let spare: f32 = columns
                .iter()
                .filter(|c| text.contains(&c.key.as_str()) && auto(c))
                .map(|c| (c.width - least(c)).max(0.))
                .sum();
            if spare > 0. {
                let share = (deficit / spare).min(1.);
                for c in columns
                    .iter_mut()
                    .filter(|c| text.contains(&c.key.as_str()) && auto(c))
                {
                    c.width -= (c.width - least(c)).max(0.) * share;
                }
            }
        } else {
            // Room beyond the title's need: first to the columns their cap cut short (up to
            // their longest value, 480 px at most), then the title takes the rest.
            let mut extra = -deficit;
            for c in columns.iter_mut().filter(|c| auto(c) && c.key != "rating") {
                let need = needs.get(&c.key).copied().unwrap_or(0.).min(480.);
                if need > c.width && extra > 0. {
                    let more = (need - c.width).min(extra);
                    c.width += more;
                    extra -= more;
                }
            }
        }
        // Avoid a horizontal scrollbar just to see a favorite or open a row menu.
        let sorted = match self.sort {
            Sort::Asc(k) | Sort::Desc(k) => Some(k),
            Sort::Default if self.by_rating() => Some("rating"),
            Sort::Default => None,
        };
        if width < 810. {
            fit_automatic_columns(&mut columns, width - fixed, sorted, &manual);
        }
        // Keep manually sized columns. A single long title should not push the time and
        // favorite controls off the edge when the title still has enough room to truncate.
        self.list_measure
            .title_min
            .set(room(&columns).clamp(TITLE_LEAST, title_need));
        columns
    }

    /// One header cell: sortable label, draggable to reorder, with a resize edge.
    pub(super) fn column_header(
        &self,
        column: &ColumnSetting,
        spare: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = pal(cx);
        let Some(&(key, label, field, _)) = info(&column.key) else {
            return div().into_any_element();
        };
        let state = match self.sort {
            Sort::Asc(f) if f == field => Some("arrow-up"),
            Sort::Desc(f) if f == field => Some("arrow-down"),
            _ => None,
        };
        let serial = self.column_serial;
        div()
            .id(SharedString::from(format!("col-{key}")))
            .w(px(column.width))
            .flex_shrink_0()
            .h_full()
            .relative()
            .flex()
            .items_center()
            .when(right_aligned(key), |el| el.justify_end())
            .drag_over::<DraggedColumn>(move |s, _, _, _| s.bg(p.accent_soft))
            .on_drop(cx.listener(move |this, dragged: &DraggedColumn, _, cx| {
                this.move_column(&dragged.0, key);
                cx.notify();
            }))
            .child(
                // The name: click to sort, drag to move the column.
                div()
                    .id(SharedString::from(format!("col-name-{key}")))
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_1()
                    .cursor_pointer()
                    .text_color(if state.is_some() { p.accent } else { p.ink_3 })
                    .hover(|s| s.text_color(if state.is_some() { p.accent } else { p.ink }))
                    .child(div().truncate().child(label))
                    .when_some(state, |el, g| {
                        el.child(glyph(g).size(px(12.)).text_color(p.accent))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sort = match this.sort {
                            Sort::Asc(f) if f == field => Sort::Desc(field),
                            Sort::Desc(f) if f == field => Sort::Default,
                            _ => Sort::Asc(field),
                        };
                        this.refresh(cx);
                    }))
                    .on_drag(DraggedColumn(key.to_string()), move |_, _, _, cx| {
                        cx.new(|_| Ghost(label.into()))
                    }),
            )
            .child(
                // The resize edge sits on the left: the title takes the free room, so the
                // columns hang from the right and grow leftward.
                div()
                    .id(SharedString::from(format!("col-edge-{key}")))
                    .absolute()
                    .left(px(-8.))
                    .top(px(9.))
                    .bottom(px(9.))
                    .w(px(3.))
                    .rounded(px(2.))
                    .cursor_col_resize()
                    // A small grip, seen only while the pointer is on the header.
                    .group_hover("list-head", |s| s.bg(p.ink.opacity(0.28)))
                    .hover(|s| s.bg(p.accent))
                    .on_drag(
                        ResizingColumn {
                            key: key.to_string(),
                            serial,
                            shown: column.width,
                            max: column.width + spare,
                        },
                        |_, _, _, cx| cx.new(|_| Nothing),
                    ),
            )
            .into_any_element()
    }

    /// Follow a resize drag: the column's new width is its width when the drag started plus
    /// how far the pointer has moved.
    pub(super) fn resize_column(&mut self, drag: &ResizingColumn, x: f32) {
        // Start from the width on screen (a narrow window may have squeezed the column).
        let start = match &self.column_resize {
            Some((serial, key, start_x, start_w)) if *serial == drag.serial && *key == drag.key => {
                (*start_x, *start_w)
            }
            _ => {
                self.column_resize = Some((drag.serial, drag.key.clone(), x, drag.shown));
                (x, drag.shown)
            }
        };
        let width = (start.1 + start.0 - x).clamp(40., drag.max.clamp(40., 480.));
        if let Some(column) = self.settings.columns.iter_mut().find(|c| c.key == drag.key) {
            column.width = width;
        }
    }

    pub(super) fn finish_column_resize(&mut self) {
        if self.column_resize.take().is_some() {
            self.column_serial += 1;
            self.persist_settings();
        }
    }

    /// Put column `key` where `before` is.
    fn move_column(&mut self, key: &str, before: &str) {
        if key == before {
            return;
        }
        let Some(from) = self.settings.columns.iter().position(|c| c.key == key) else {
            return;
        };
        let column = self.settings.columns.remove(from);
        let to = self
            .settings
            .columns
            .iter()
            .position(|c| c.key == before)
            .unwrap_or(self.settings.columns.len());
        self.settings.columns.insert(to, column);
        self.persist_settings();
    }

    fn toggle_column(&mut self, key: &str) {
        if let Some(at) = self.settings.columns.iter().position(|c| c.key == key) {
            self.settings.columns.remove(at);
        } else {
            // New columns go before Time, which stays last.
            let at = self
                .settings
                .columns
                .iter()
                .position(|c| c.key == "time")
                .unwrap_or(self.settings.columns.len());
            self.settings.columns.insert(
                at,
                ColumnSetting {
                    key: key.to_string(),
                    width: width_of(key),
                },
            );
        }
        self.persist_settings();
    }

    /// One cell of a row.
    pub(super) fn column_cell(
        &self,
        column: &ColumnSetting,
        track: &Track,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if column.key == "rating" {
            return self.rating_cell(column.width, track, cx);
        }
        let p = pal(cx);
        if column.key == "quality" {
            return div()
                .w(px(column.width))
                .flex_shrink_0()
                .min_w_0()
                .overflow_hidden()
                .flex()
                .items_center()
                .children(super::lists::quality_badge(
                    ElementId::Name(format!("badge-{}", track.id).into()),
                    track,
                    column.width < 108.,
                    cx,
                ))
                .into_any_element();
        }
        div()
            .w(px(column.width))
            .flex_shrink_0()
            .min_w_0()
            .overflow_hidden()
            .when(right_aligned(&column.key), |el| {
                super::lists::even_digits(el.text_right())
            })
            .text_size(px(if column.key == "album" { 12.5 } else { 12. }))
            .text_color(if column.key == "album" || column.key == "time" {
                p.ink_2
            } else {
                p.ink_3
            })
            .child(
                div()
                    .w_full()
                    .truncate()
                    .child(cell_text(&column.key, track)),
            )
            .into_any_element()
    }

    /// The list is in order of rating: sorted by it, or the Rated collection in its own order.
    fn by_rating(&self) -> bool {
        match self.sort {
            Sort::Asc(field) | Sort::Desc(field) => field == "rating",
            Sort::Default => self.page == super::Page::Collection("rated".into()),
        }
    }

    /// Five stars to rate the song with one click. The empty ones show while the pointer is
    /// on the row, and always while the list is sorted by rating.
    fn rating_cell(&self, width: f32, track: &Track, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let sorted = self.by_rating();
        let rating = track.rating.clamp(0, 5);
        div()
            .w(px(width))
            .flex_shrink_0()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .items_center()
            .children((1..=5).map(|star| {
                let lit = rating >= star;
                let id = track.id.clone();
                div()
                    .id(ElementId::NamedInteger(
                        format!("rate-{}", track.id).into(),
                        star as u64,
                    ))
                    .px(px(1.5))
                    .cursor_pointer()
                    .when(!lit && !sorted, |el| {
                        el.opacity(0.).group_hover("row", |s| s.opacity(1.))
                    })
                    .child(
                        glyph(if lit { "star-fill" } else { "star" })
                            .size(px(13.))
                            .text_color(if lit { p.accent } else { p.ink_3 }),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.set_rating(
                            std::slice::from_ref(&id),
                            if rating == star { 0 } else { star },
                        );
                        cx.notify();
                    }))
            }))
            .into_any_element()
    }

    pub(super) fn open_header_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.menu = None;
        self.menu_serial += 1;
        self.header_menu = Some(HeaderMenu {
            position,
            serial: self.menu_serial,
        });
        cx.notify();
    }

    pub(super) fn header_menu_entries(&self) -> Vec<Entry> {
        let mut entries = vec![Entry::Label("Columns".into())];
        let needs = self.column_needs();
        entries.extend(COLUMNS.iter().map(|(key, label, _, _)| {
            let shown = self.settings.columns.iter().any(|c| c.key == *key);
            // Chosen, but no song of this page has a value for it: not drawn here.
            let nothing = shown && *key != "rating" && !needs.contains_key(*key);
            let key = key.to_string();
            Entry::item_keep(
                if shown { "check" } else { "blank" },
                *label,
                nothing.then_some("Nothing to show here"),
                move |this, _, _| this.toggle_column(&key),
            )
        }));
        entries.push(Entry::Separator);
        entries.push(Entry::item("close", "Reset columns", None, |this, _, _| {
            this.settings.columns = defaults();
            this.persist_settings();
        }));
        entries
    }

    pub(super) fn header_menu_view(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let menu = self.header_menu.as_ref()?;
        let entries = self.header_menu_entries();
        let rows = Self::menu_rows(&entries, None, cx);
        let body = div()
            .id("header-menu")
            .occlude()
            .w(px(220.))
            .p_1()
            .map(|el| super::glass::pane(el, 9., 14., cx.theme().popover, cx))
            .flex()
            .flex_col()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.header_menu = None;
                cx.notify();
            }))
            .children(rows);
        let body = motion::fade(
            body,
            ("header-menu-in", menu.serial),
            140,
            cx,
            |el, f, m| el.opacity(f).mt(px(6. * (1. - m))),
        );
        Some(
            deferred(
                anchored()
                    .position(menu.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(body),
            )
            .with_priority(2),
        )
    }
}

#[cfg(test)]
mod fit_tests {
    use super::{defaults, fit_automatic_columns, table_fits};
    #[test]
    fn fitting_keeps_time_and_honors_the_user_and_sort_order() {
        let mut cols = defaults();
        cols[0].width = 195.;
        fit_automatic_columns(&mut cols, 342., None, &[]);
        assert_eq!(
            cols.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(),
            ["quality", "time"]
        );
        assert!(table_fits(650., &cols, false, true));
        let mut custom = defaults();
        fit_automatic_columns(&mut custom, 180., Some("format"), &["album"]);
        assert_eq!(
            custom.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(),
            ["album", "quality"]
        );
        assert!(!table_fits(380., &custom, false, true));
    }

    #[test]
    fn wide_windows_keep_the_full_selection() {
        let mut cols = defaults();
        fit_automatic_columns(&mut cols, 890., None, &[]);
        assert_eq!(cols.len(), 3);
        assert!(table_fits(1300., &cols, false, false));
    }
}
