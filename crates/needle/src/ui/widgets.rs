use super::theme::{Palette, display_font, pal};
use gpui::{prelude::*, *};
use gpui_component::{
    Icon, Sizable,
    button::{Button, ButtonVariants},
};
use needle_core::model::Track;

pub fn glyph(name: &str) -> Svg {
    svg()
        .path(SharedString::from(format!("needle/{name}.svg")))
        .size(px(18.))
        .flex_shrink_0()
}
pub fn icon(name: &str) -> Icon {
    Icon::empty().path(SharedString::from(format!("needle/{name}.svg")))
}

/// Square ghost button carrying one of Needle's icons.
/// A shortcut as the system names it: on macOS, Command (⌘) where Windows and Linux use Ctrl
/// (the key bindings use GPUI's `secondary`, which is the same), Option (⌥) for Alt, and
/// Control-Command-F for F11. Elsewhere the text as it is.
pub fn keys(text: &str) -> SharedString {
    if !cfg!(target_os = "macos") {
        return SharedString::from(text.to_string());
    }
    text.replace("Ctrl + ", "⌘ ")
        .replace("Ctrl+", "⌘")
        .replace("Ctrl-click", "⌘-click")
        .replace("Ctrl ", "⌘")
        .replace("Alt + ", "⌥ ")
        .replace("Alt+", "⌥")
        .replace("F11", "⌃⌘F")
        .into()
}

pub fn icon_button(
    id: impl Into<ElementId>,
    name: &str,
    tooltip: impl Into<SharedString>,
) -> Button {
    let tooltip: SharedString = tooltip.into();
    Button::new(id)
        .ghost()
        .icon(icon(name))
        .tooltip(keys(&tooltip))
}

pub fn meta(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(px(12.))
        .text_color(pal(cx).ink_2)
        .child(text.into())
}
pub fn faint(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(px(12.))
        .text_color(pal(cx).ink_3)
        .child(text.into())
}
pub fn strong(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .child(text.into())
}
pub fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}
pub fn page_title(text: impl Into<SharedString>) -> Div {
    display(text, 34.).truncate()
}
/// Big names in the display face: page titles, album and artist names, the big player.
pub fn display(text: impl Into<SharedString>, size: f32) -> Div {
    div()
        .font_family(display_font())
        .text_size(px(size))
        .line_height(px(size * 1.18))
        .font_weight(super::theme::display_weight())
        .child(text.into())
}

/// A big title in the display face that may be cut short with "…" (`lines` lines at most):
/// while it is cut, and only then, the pointer on it shows the whole text in a tooltip (the
/// app's own, which shows at once after another one). `cut` keeps the last measure: the title
/// is measured as it is drawn, and drawn again when that changes.
pub fn whole_on_hover(
    id: impl Into<ElementId>,
    title: Div,
    text: SharedString,
    size: f32,
    lines: usize,
    cut: std::rc::Rc<std::cell::Cell<bool>>,
) -> Stateful<Div> {
    let shown = cut.get();
    let whole = text.clone();
    title
        .id(id)
        .relative()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let is_cut = title_is_cut(&text, size, lines, bounds.size.width, window);
                    if cut.replace(is_cut) != is_cut {
                        window.refresh();
                    }
                },
            )
            .absolute()
            .size_full(),
        )
        .when(shown, |el| {
            el.tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(whole.clone()).build(window, cx)
            })
        })
}

/// Whether `text` in the display face at `size` takes more than `lines` lines `width` wide.
fn title_is_cut(
    text: &SharedString,
    size: f32,
    lines: usize,
    width: Pixels,
    window: &Window,
) -> bool {
    if text.is_empty() || width <= px(1.) {
        return false;
    }
    let run = TextRun {
        len: text.len(),
        font: Font {
            family: display_font().into(),
            weight: super::theme::display_weight(),
            ..font(display_font())
        },
        color: black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_text(text.clone(), px(size), &[run], Some(width), None)
        .is_ok_and(|shaped| {
            shaped
                .iter()
                .map(|line| line.wrap_boundaries().len() + 1)
                .sum::<usize>()
                > lines.max(1)
        })
}

fn seed_hash(seed: &str) -> u32 {
    seed.to_lowercase()
        .bytes()
        .fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619))
}

/// The main colour of the made-up cover for `seed`, so it can tint the app like a real one.
pub fn seed_color(seed: &str) -> Hsla {
    hsla((seed_hash(seed) % 360) as f32 / 360., 0.5, 0.4, 1.)
}
/// The seed a track's made-up cover is drawn from.
pub fn track_seed(track: &Track) -> String {
    if track.album.trim().is_empty() {
        return format!(
            "{}{}{}",
            track.title,
            track.artist,
            if track.title.trim().is_empty() {
                &track.id
            } else {
                ""
            }
        );
    }
    format!("{}{}", track.album, track.album_artist)
}

/// A miniature record on a colored sleeve, with a monogram when there is room.
/// Artist portraits keep their round monogram.
pub fn generated_cover(seed: &str, size: f32, round: bool, p: &Palette) -> Div {
    let hash = seed_hash(seed);
    let h1 = (hash % 360) as f32 / 360.;
    let h2 = (h1 + 0.06 + ((hash >> 9) % 12) as f32 / 100.) % 1.;
    let angle = 110. + ((hash >> 13) % 120) as f32;
    let (a, b) = if p.dark {
        (hsla(h1, 0.42, 0.34, 1.), hsla(h2, 0.5, 0.17, 1.))
    } else {
        (hsla(h1, 0.5, 0.8, 1.), hsla(h2, 0.42, 0.62, 1.))
    };
    // Round (artist) covers show up to two initials; square ones a single letter.
    let letter: String = seed
        .chars()
        .filter(|c| c.is_alphanumeric())
        .take(if round { 2 } else { 1 })
        .flat_map(|c| c.to_uppercase())
        .collect();
    let letter = if letter.is_empty() {
        "♪".to_string()
    } else {
        letter
    };
    let el = div()
        .size(px(size))
        .flex_shrink_0()
        .relative()
        .overflow_hidden()
        .bg(linear_gradient(
            angle,
            linear_color_stop(a, 0.),
            linear_color_stop(b, 1.),
        ));
    let el = if round {
        el.rounded_full()
    } else {
        el.rounded(px((size * 0.06).clamp(3., 8.)))
    };
    let el = el.when(!round && size >= 20., |el| {
        let small = size < 60.;
        let d = size * if small { 0.78 } else { 0.95 };
        let label = hsla((h1 + 0.035) % 1., 0.68, 0.72, 1.);
        let disc = div()
            .absolute()
            .size(px(d))
            .rounded_full()
            .when(small, |el| el.top(px(size * 0.11)).left(px(size * 0.11)))
            .when(!small, |el| {
                el.top(px(-size * 0.17)).right(px(-size * 0.27))
            })
            .bg(linear_gradient(
                angle,
                linear_color_stop(rgb(0x39363b), 0.),
                linear_color_stop(rgb(0x121115), 0.77),
            ))
            .border_1()
            .border_color(gpui::white().opacity(0.22))
            .flex()
            .items_center()
            .justify_center()
            .when(!small, |el| {
                el.children((0..6).map(|i| {
                    let inset = px(d * (0.06 + 0.04 * i as f32));
                    div()
                        .absolute()
                        .top(inset)
                        .left(inset)
                        .right(inset)
                        .bottom(inset)
                        .rounded_full()
                        .border_1()
                        .border_color(gpui::white().opacity(0.105))
                }))
            })
            .child(
                div()
                    .rounded_full()
                    .size(px(d * if small { 0.44 } else { 0.33 }))
                    .bg(label)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .rounded_full()
                            .size(px((d * 0.073).max(2.)))
                            .bg(rgb(0x211e23)),
                    ),
            );
        el.child(disc)
    });
    el.when(size >= if round { 28. } else { 60. }, |el| {
        let ink = if p.dark {
            gpui::white().opacity(0.2)
        } else {
            gpui::black().opacity(0.16)
        };
        if round {
            el.flex().items_center().justify_center().child(
                div()
                    .font_family(display_font())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(size * 0.42))
                    .text_color(ink.opacity(if p.dark { 0.75 } else { 0.6 }))
                    .child(letter),
            )
        } else {
            el.child(
                div()
                    .absolute()
                    .left(px(size * 0.08))
                    .bottom(px(-size * 0.05))
                    .font_family(display_font())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(size * 0.46))
                    .line_height(px(size * 0.6))
                    .text_color(if p.dark {
                        gpui::white().opacity(0.76)
                    } else {
                        gpui::black().opacity(0.62)
                    })
                    .child(letter),
            )
        }
    })
}

/// A square cover that moves: an animated WebP or GIF, prepared to a size that fits in memory
/// (see `moving`), with the same rounded corners as `cover`. `None` until it is prepared.
/// `id` lets GPUI step through its frames.
pub fn moving_cover(id: &'static str, path: &str, size: f32) -> Option<AnyElement> {
    let frames = super::moving::image(std::path::Path::new(path))?;
    Some(
        div()
            .size(px(size))
            .flex_shrink_0()
            .rounded(px((size * 0.06).clamp(3., 8.)))
            .overflow_hidden()
            .child(
                img(frames)
                    .id(id)
                    .size_full()
                    .rounded(px((size * 0.06).clamp(3., 8.)))
                    .object_fit(ObjectFit::Cover),
            )
            .into_any_element(),
    )
}

pub fn cover(path: Option<&str>, seed: &str, size: f32, cx: &App) -> AnyElement {
    cover_with(path, seed, size, false, None, cx)
}

/// A cover with corners of `radius` (the list pages' rounder covers).
pub fn cover_rounded(
    path: Option<&str>,
    seed: &str,
    size: f32,
    radius: f32,
    cx: &App,
) -> AnyElement {
    cover_with(path, seed, size, false, Some(radius), cx)
}

/// A track's cover with corners of `radius`.
pub fn artwork_rounded(track: Option<&Track>, size: f32, radius: f32, cx: &App) -> AnyElement {
    let seed = track.map(track_seed).unwrap_or_default();
    cover_rounded(
        track.and_then(|t| t.artwork.as_deref()),
        &seed,
        size,
        radius,
        cx,
    )
}

/// A cover that fades in on its own plain tile once its picture is there (Search's arrivals),
/// never through a made-up cover or a grey flash. `coming`: a link's picture still on its
/// way (the plain tile until then, not the made-up cover).
pub fn cover_in(path: Option<&str>, coming: bool, seed: &str, size: f32, cx: &App) -> AnyElement {
    if path.is_none() && coming {
        return div()
            .size(px(size))
            .flex_shrink_0()
            .rounded(px((size * 0.06).clamp(3., 8.)))
            .bg(pal(cx).raised)
            .into_any_element();
    }
    cover_with(path, seed, size, true, None, cx)
}

fn cover_with(
    path: Option<&str>,
    seed: &str,
    size: f32,
    fade: bool,
    radius: Option<f32>,
    cx: &App,
) -> AnyElement {
    #[cfg(debug_assertions)]
    let _part = super::e2e::Part::new("a cover");
    let p = pal(cx);
    let rounded = radius;
    let radius = px(radius.unwrap_or((size * 0.06).clamp(3., 8.)));
    if let Some(path) = path {
        // A small copy of a large cover (a wide picture cut to its centred square); a plain
        // tile for the moment it is being made.
        let Some(file) = super::thumbs::for_square(path, size) else {
            return div()
                .size(px(size))
                .flex_shrink_0()
                .rounded(radius)
                .bg(p.raised)
                .into_any_element();
        };
        // A plain tile under the picture, so a cover still being read is not a hole.
        let picture = img(file.clone())
            .size_full()
            .rounded(radius)
            .object_fit(ObjectFit::Cover);
        let picture = if fade {
            super::motion::fade(
                picture,
                ElementId::Name(format!("cover-in-{}", file.display()).into()),
                180,
                cx,
                |el, f, _| el.opacity(f),
            )
        } else {
            picture.into_any_element()
        };
        return div()
            .size(px(size))
            .flex_shrink_0()
            .rounded(radius)
            .overflow_hidden()
            .bg(p.raised)
            .child(picture)
            .into_any_element();
    }
    match rounded {
        Some(r) => generated_cover(seed, size, false, &p)
            .rounded(px(r))
            .into_any_element(),
        None => generated_cover(seed, size, false, &p).into_any_element(),
    }
}
pub fn artwork(track: Option<&Track>, size: f32, cx: &App) -> AnyElement {
    let seed = track.map(track_seed).unwrap_or_default();
    cover(track.and_then(|t| t.artwork.as_deref()), &seed, size, cx)
}

/// "FLAC 24/96", "MP3 320" — what the file is, in the vocabulary of people who care.
pub fn quality(track: &Track) -> String {
    // 1-bit DSD is named by its multiple of 44.1 kHz: DSD64, DSD128, …
    if track.bit_depth == 1 && track.sample_rate >= 2_822_400 {
        return format!("DSD{}", track.sample_rate / 44_100);
    }
    let khz = track.sample_rate as f64 / 1000.;
    let rate = if khz.fract() == 0. {
        format!("{khz:.0}")
    } else {
        format!("{khz:.1}")
    };
    if track.bit_depth > 0 {
        format!("{} {}/{}", track.format, track.bit_depth, rate)
    } else if track.bitrate > 0 {
        format!("{} {}", track.format, track.bitrate)
    } else {
        track.format.clone()
    }
}

/// A row of mutually exclusive choices. `selected` is the index shown as active.
pub fn segmented(
    id: &'static str,
    options: &[&'static str],
    selected: usize,
    cx: &App,
    on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Div {
    let p = pal(cx);
    let on_select = std::rc::Rc::new(on_select);
    div()
        .flex()
        .p(px(3.))
        .gap(px(2.))
        .rounded(px(14.))
        .border_1()
        .border_color(p.line_soft)
        .bg(if p.glass {
            p.raised.opacity(0.55)
        } else {
            p.raised
        })
        .children(options.iter().enumerate().map(|(index, option)| {
            let on_select = on_select.clone();
            let active = index == selected;
            div()
                .id((id, index))
                .px_3()
                .py(px(5.))
                .rounded(px(11.))
                .text_size(px(13.))
                .cursor_pointer()
                .when(active, |el| {
                    el.bg(if p.glass { p.accent_soft } else { p.canvas })
                        .text_color(if p.glass { p.accent } else { p.ink })
                        .font_weight(FontWeight::MEDIUM)
                })
                .when(!active, |el| {
                    el.text_color(p.ink_2).hover(|s| s.text_color(p.ink))
                })
                .child(*option)
                .on_click(move |_, window, cx| on_select(index, window, cx))
        }))
}

/// A settings card: a soft box with a thin line, as in Windows 11's Settings. Cards in a
/// group sit close together, 3 px apart.
pub fn card(cx: &App) -> Div {
    let p = pal(cx);
    div()
        .mt(px(5.))
        .px(px(14.))
        .py(px(12.))
        .rounded(px(13.))
        .bg(p.raised.opacity(if p.glass { 0.40 } else { 0.5 }))
        .border_1()
        .border_color(p.line_soft)
}

/// The icon at the start of a settings row, by its title.
pub fn row_icon(title: &str) -> Option<&'static str> {
    Some(match title {
        "Exclusive output" => "signal",
        "Output device" => "speaker",
        "ReplayGain" => "wave",
        "Crossfade" => "blend",
        "Keep album dynamics" | "Compilations as one album" | "Group albums by" => "albums",
        "Shuffle stays on" => "shuffle",
        "Smart mixes" => "wave",
        "Forget songs that are gone" => "folder",
        "Needle amber" => "logo",
        "Featured cover on Home" => "home",
        "Vinyl sleeve" | "Library sleeves" => "albums",
        "Glass density" | "See-through page" | "A folded sidebar" | "The player" => "panel",
        "The search field" => "search",
        "Song rows" => "songs",
        "Artist pictures" => "artists",
        "Fewer lookups on metered connections" => "signal",
        "Seek bar" | "Buttons" => "play",
        "Low data mode" => "signal",
        "When the queue runs out" => "smart",
        "Hide to tray" | "Keep in the menu bar" => "mini",
        "Phone remote" => "cast",
        "Balance" => "volume",
        "Mono" => "volume-low",
        "Headphone crossfeed" => "blend",
        "Measure songs for radio" => "radio",
        "Look things up online" => "globe",
        "Find missing album covers" => "albums",
        super::updates::GLASS_BUILD => "logo",
        "Updates" => "arrow-down",
        "Check for updates automatically" => "recent",
        "What's new" => "star",
        "Fix artist names for scrobbles" => "edit",
        "Last.fm" | "ListenBrainz" => "signal",
        "AcoustID" => "wave",
        "Send crash reports" => "alert",
        "Log file" => "info",
        "Welcome guide" => "home",
        "Back up the library" => "folder",
        "Import a playlist" => "playlist",
        "Move to another computer" => "external",
        "Layout file" => "panel",
        "Colors from the music" => "palette",
        "Color" => "palette",
        "Film grain" => "palette",
        "Window glass" | "See-through" | "Glass behind the page" | "Liquid Glass" => "panel",
        "Immersive cover" => "fullscreen",
        "Moving covers" => "play",
        "Video glow" => "video",
        "Song format" => "tag",
        "Lyrics under the player" => "lyrics",
        "Mark where songs are from" => "server",
        "Reduce motion" => "pause",
        "Titles" => "tag",
        "Text" => "tag",
        "Show what you're playing on Discord" => "discord",
        "Look up covers" => "albums",
        "Show the Needle logo" => "logo",
        "Show while paused" => "pause",
        "Clear when nothing plays" => "recent",
        "Navidrome / Subsonic" => "server",
        "Apple Music" => super::marks::APPLE_MUSIC_MARK,
        _ => return None,
    })
}

/// The start of a settings card: its icon (if it has one), its name, and one line about it.
/// The icon sits on the name's line, not in the middle of the lines, so it never moves when
/// the line about it wraps to more or fewer lines (2.1.0 item 3).
pub fn row_label(title: &str, description: &str, cx: &App) -> Div {
    let p = pal(cx);
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(12.))
        .children(row_icon(title).map(|name| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .size(px(32.))
                .rounded(px(10.))
                .bg(p.ink.opacity(if p.dark { 0.062 } else { 0.050 }))
                .child(glyph(name).size(px(17.)).text_color(p.ink_2))
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(title.to_string()),
                )
                .when(!description.is_empty(), |el| {
                    el.child(
                        meta(description.to_string(), cx)
                            .w_full()
                            .line_height(relative(1.4)),
                    )
                }),
        )
}

/// One settings card: icon, name, and one line on the left; the control on the right.
pub fn setting_row(title: &str, description: &str, control: impl IntoElement, cx: &App) -> Div {
    card(cx)
        .flex()
        .items_center()
        .gap_3()
        .child(row_label(title, description, cx))
        .child(div().flex_shrink_0().child(control))
}

/// A card's text and its button(s): on one line where both fit, the text wrapping in its
/// room; where they do not, the button goes under the text, at the right. Neither runs past
/// the card's edge at any width.
pub fn text_and_button(text: impl IntoElement, button: impl IntoElement) -> Div {
    div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_end()
        .gap_x_4()
        .gap_y_2()
        .child(div().flex_grow().flex_basis(px(240.)).min_w_0().child(text))
        .child(div().flex_none().child(button))
}

pub fn small_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).small().label(label)
}

/// A song's length as rows show it; nothing when it is not known (a source may give none).
pub fn length(seconds: f64) -> String {
    if seconds < 0.5 {
        String::new()
    } else {
        needle_core::model::format_duration(seconds)
    }
}

/// 500000 → "500,000".
pub fn count(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The window's inside, where Needle draws. On Linux, where Needle draws its own frame, the
/// window also holds a shadow border around it.
pub fn content_size(window: &Window) -> Size<Pixels> {
    let edges = gpui_component::window_paddings(window);
    let size = window.viewport_size();
    gpui::size(
        size.width - edges.left - edges.right,
        size.height - edges.top - edges.bottom,
    )
}

/// A row that scrolls sideways only: the mouse wheel's up and down go on to the page around
/// it, instead of turning into sideways scrolling (Shift with the wheel, and a touchpad, still
/// move it sideways).
pub trait SidewaysOnly: Styled + Sized {
    fn sideways_only(mut self) -> Self {
        self.style().restrict_scroll_to_axis = Some(true);
        self
    }
}

impl<T: Styled> SidewaysOnly for T {}

/// Needle's volume line: a rounded track, the part up to `value` (0 to 1) in the accent, a
/// small knob; `slider` (the stock one) lies over it unseen and takes the pointer.
/// Where a volume sits on the slider. The player's volume is a plain gain, but loudness is
/// heard on a curve: low volumes that still sound clear are tiny gains (0.03 is about a third
/// of the way up by ear). The slider follows the ear: its place is the gain's cube root.
pub fn volume_place(gain: f32) -> f32 {
    gain.clamp(0., 1.).cbrt()
}

/// The gain for a place on the volume slider (see `volume_place`).
pub fn volume_gain(place: f32) -> f32 {
    place.clamp(0., 1.).powi(3)
}

/// The volume slider's line for the gain `value` (drawn at `volume_place`), with the
/// invisible `slider` over it taking the pointer (its value is a place, not a gain).
pub fn volume_line(value: f32, slider: impl IntoElement, disabled: bool, cx: &App) -> Div {
    let p = pal(cx);
    let value = volume_place(value);
    let (fill, rest, knob) = if disabled {
        (p.ink.opacity(0.3), p.ink.opacity(0.12), p.ink.opacity(0.4))
    } else {
        (p.accent, p.ink.opacity(0.22), p.ink)
    };
    div()
        .relative()
        .h(px(18.))
        .flex()
        .items_center()
        .child(
            canvas(
                |_, _, _| {},
                move |b, _, window, _| {
                    let thick = px(4.);
                    let middle = b.top() + b.size.height / 2.;
                    let track = Bounds::new(
                        point(b.left(), middle - thick / 2.),
                        size(b.size.width, thick),
                    );
                    window.paint_quad(gpui::fill(track, rest).corner_radii(thick / 2.));
                    let split = b.left() + b.size.width * value;
                    if split > b.left() {
                        window.paint_quad(
                            gpui::fill(
                                Bounds::new(track.origin, size(split - b.left(), thick)),
                                fill,
                            )
                            .corner_radii(thick / 2.),
                        );
                    }
                    let k = px(10.);
                    let x = (split - k / 2.).max(b.left()).min(b.right() - k);
                    window.paint_quad(
                        gpui::fill(Bounds::new(point(x, middle - k / 2.), size(k, k)), knob)
                            .corner_radii(k / 2.),
                    );
                },
            )
            .absolute()
            .inset_0(),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .opacity(0.)
                .child(slider),
        )
}

#[cfg(test)]
mod placeholder_tests {
    use super::{Track, track_seed};
    #[test]
    fn untitled_albums_no_longer_share_one_blank_tile() {
        let mut one = Track {
            title: "Rain".into(),
            artist: "Outside".into(),
            ..Default::default()
        };
        let mut two = Track {
            title: "Snow".into(),
            artist: "Outside".into(),
            ..Default::default()
        };
        assert_ne!(track_seed(&one), track_seed(&two));
        one.album = "Weather".into();
        two.album = one.album.clone();
        assert_eq!(track_seed(&one), track_seed(&two));
    }
}
