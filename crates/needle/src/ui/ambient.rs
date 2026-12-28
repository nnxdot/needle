//! Colour from the music. Each cover gives the app its strongest colour and a soft blurred copy
//! of itself; the palette fades to the playing cover's colour, and pages glow with it.
use super::{
    AppView, Event, motion,
    theme::{self, Palette},
};
use gpui::{prelude::*, *};
use needle_core::audio::QueueItem;
use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    time::Instant,
};

/// What a cover brings to the interface.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// The cover's most striking colour.
    pub vivid: Hsla,
    /// A small, heavily blurred copy of the cover for backdrops.
    pub blur: Option<PathBuf>,
    /// How bright the cover is overall, 0 (black) to 1 (white).
    pub luma: f32,
}

impl Look {
    /// How strongly the blurred cover may show: a dark cover on the light look (or a bright
    /// one on a dark look) would lay a heavy band over the page, so it is toned down.
    pub fn strength(&self, dark: bool) -> f32 {
        if dark {
            (1.35 - self.luma).clamp(0.35, 1.)
        } else {
            (self.luma * 1.5).clamp(0.12, 1.)
        }
    }
}

/// Looks by artwork path. `None` while measuring, or when the image could not be read.
#[derive(Default)]
pub struct Looks {
    map: HashMap<String, Option<Look>>,
    /// Covers being measured now.
    pending: std::collections::HashSet<String>,
}

/// The palette fading from one cover's colours to the next.
pub struct Fade {
    from: Palette,
    to: Palette,
    started: Instant,
}
impl Fade {
    pub fn new(p: Palette) -> Self {
        Self {
            from: p,
            to: p,
            started: Instant::now(),
        }
    }
}

const FADE_MS: f32 = 900.;

/// A blurred cover for the window's glow, and how strongly it shows.
type Glow = Option<(PathBuf, f32)>;

/// The whole-window cover glow moving from one cover to the next, over the palette's fade
/// time. The old picture stays until the new one has loaded, so no frame is blank.
#[derive(Default)]
pub struct GlowFade {
    /// The picture shown, its strength, and whether it has loaded.
    current: Option<(PathBuf, f32)>,
    ready: bool,
    /// The picture it replaces, and its strength; drawn until the new one has faded in.
    previous: Option<(PathBuf, f32)>,
    /// When the new picture had loaded and began to fade in.
    since: Option<Instant>,
    serial: usize,
}

impl GlowFade {
    /// The picture shown now, if any.
    fn shown(&self) -> Option<(PathBuf, f32)> {
        self.current.clone()
    }

    /// The new picture is fading in now. Once it is in, it is drawn still: a glow drawn
    /// again later (after the big player) does not fade in again.
    fn fading(&self) -> bool {
        self.since
            .is_some_and(|since| since.elapsed().as_secs_f32() * 1000. < FADE_MS)
    }

    /// Move to `target` (a blurred cover and its strength) and say what to draw: the picture
    /// fading out, the one fading in, and the fade's serial, or `None` while the new picture
    /// loads (the old one then stays as it is).
    fn step(
        &mut self,
        target: Option<(PathBuf, f32)>,
        window: &mut Window,
        cx: &mut App,
    ) -> (Glow, Glow, Option<usize>) {
        if target.as_ref().map(|t| &t.0) != self.current.as_ref().map(|c| &c.0) {
            // A picture that never loaded is not kept: the last one seen stays instead.
            if self.ready {
                self.previous = self.current.take();
            }
            self.current = target;
            self.ready = false;
            self.since = None;
        } else if let (Some(current), Some(target)) = (&mut self.current, target) {
            // The same cover with a new strength (the look changed): no fade.
            current.1 = target.1;
        }
        if !self.ready {
            self.ready = match &self.current {
                Some((path, _)) => window
                    .use_asset::<ImgResourceLoader>(&Resource::Path(path.as_path().into()), cx)
                    .is_some(),
                None => true,
            };
            if self.ready {
                self.since = Some(Instant::now());
                self.serial += 1;
            }
        }
        // Once the new picture is fully in, the old one is gone.
        if self
            .since
            .is_some_and(|since| since.elapsed().as_secs_f32() * 1000. >= FADE_MS)
        {
            self.previous = None;
        }
        let fading_in = self.current.clone().filter(|_| self.ready);
        (
            self.previous.clone(),
            fading_in,
            self.ready.then_some(self.serial),
        )
    }
}

/// The strongest colour in an image: the most colourful band of hues, weighted by how
/// saturated and how clearly lit each pixel is, so a small red label beats a grey sky.
pub fn vivid_color(image: &image::RgbImage) -> Option<Hsla> {
    const BINS: usize = 24;
    let mut weight = [0f32; BINS];
    let mut sums = [(0f32, 0f32, 0f32, 0f32); BINS]; // hue x, hue y, saturation, lightness
    let (mut r, mut g, mut b, mut n) = (0f32, 0f32, 0f32, 0f32);
    for pixel in image.pixels() {
        let rgba = Rgba {
            r: pixel[0] as f32 / 255.,
            g: pixel[1] as f32 / 255.,
            b: pixel[2] as f32 / 255.,
            a: 1.,
        };
        (r, g, b, n) = (r + rgba.r, g + rgba.g, b + rgba.b, n + 1.);
        let color: Hsla = rgba.into();
        if color.l < 0.1 || color.l > 0.93 || color.s < 0.12 {
            continue;
        }
        let w = color.s * color.s * (1. - (color.l - 0.5).abs() * 1.6).max(0.05);
        let bin = ((color.h * BINS as f32) as usize).min(BINS - 1);
        let angle = color.h * std::f32::consts::TAU;
        weight[bin] += w;
        let s = &mut sums[bin];
        *s = (
            s.0 + angle.cos() * w,
            s.1 + angle.sin() * w,
            s.2 + color.s * w,
            s.3 + color.l * w,
        );
    }
    if n == 0. {
        return None;
    }
    // Neighbouring bins count too, so a hue split across a boundary is not undercounted.
    let score =
        |i: usize| weight[i] + 0.5 * (weight[(i + BINS - 1) % BINS] + weight[(i + 1) % BINS]);
    let best = (0..BINS).max_by(|a, b| score(*a).total_cmp(&score(*b)))?;
    if weight[best] < n * 0.004 {
        // Hardly any colour at all: return the average, which the palette treats as grey.
        return Some(
            Rgba {
                r: r / n,
                g: g / n,
                b: b / n,
                a: 1.,
            }
            .into(),
        );
    }
    let (x, y, s, l) = sums[best];
    let w = weight[best];
    let hue = y.atan2(x).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
    Some(hsla(hue, (s / w).clamp(0., 1.), (l / w).clamp(0., 1.), 1.))
}

/// Measure a cover and write its blurred copy into `cache`.
pub fn measure(path: &str, cache: &Path) -> Option<Look> {
    // Read the type from the file's contents: saved covers use a neutral ".img" ending.
    let image = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let small = image.thumbnail(48, 48).to_rgb8();
    let vivid = vivid_color(&small)?;
    let luma = small
        .pixels()
        .map(|p| (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.)
        .sum::<f32>()
        / (small.width() * small.height()).max(1) as f32;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hasher);
    std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .hash(&mut hasher);
    // "-v2": blurs are now stored large (see below); older small ones are made again.
    let out = cache.join(format!("{:016x}-v2.png", hasher.finish()));
    let blur = if out.exists() {
        Some(out)
    } else {
        let base = image.thumbnail_exact(72, 72).to_rgb8();
        // GPUI stretches images without smoothing, so a small blur shows as soft blocks
        // across a whole window. Blur small (cheap), then enlarge smoothly.
        let blurred = image::imageops::resize(
            &image::imageops::blur(&base, 7.),
            512,
            512,
            image::imageops::FilterType::Triangle,
        );
        std::fs::create_dir_all(cache).ok();
        blurred.save(&out).ok().map(|_| out)
    };
    Some(Look { vivid, blur, luma })
}

impl AppView {
    /// The look for an artwork file, measuring it in the background the first time.
    pub(super) fn look(&mut self, path: &str) -> Option<Look> {
        if let Some(look) = self.looks.map.get(path) {
            return look.clone();
        }
        self.looks.map.insert(path.to_string(), None);
        self.looks.pending.insert(path.to_string());
        let sender = self.sender.clone();
        let cache = self.library.directory.join("artwork").join("ambient");
        let path = path.to_string();
        std::thread::spawn(move || {
            let look = measure(&path, &cache);
            let _ = sender.send(Event::Look(path, look));
        });
        None
    }
    pub(super) fn measuring_cover(&self, path: &str) -> bool {
        self.looks.pending.contains(path)
    }

    /// A look that is already measured, without starting a measurement.
    pub(super) fn cached_look(&self, path: &str) -> Option<Look> {
        self.looks.map.get(path).cloned().flatten()
    }
    pub(super) fn set_look(&mut self, path: String, look: Option<Look>) {
        self.looks.pending.remove(&path);
        self.looks.map.insert(path, look);
    }

    /// The picture that belongs to the current page: an album's cover or an artist's photo.
    pub(super) fn page_art(&self) -> Option<String> {
        match &self.page {
            super::Page::Favorites | super::Page::Recent => self
                .collection_art(self.page == super::Page::Recent)
                .into_iter()
                .find_map(|t| t.artwork.clone()),
            super::Page::Album { .. } => self.tracks.first().and_then(|t| t.artwork.clone()),
            super::Page::Artist(name) => self.artist_images.get(name).cloned().flatten(),
            super::Page::Playlist(id) => self
                .playlists
                .iter()
                .find(|list| &list.id == id)
                .and_then(|list| list.cover.clone())
                .or_else(|| self.playlist_art.get(id)?.first().cloned())
                .or_else(|| self.tracks.iter().find_map(|song| song.artwork.clone())),
            super::Page::Home if self.featured_home => self
                .home_pins
                .iter()
                .filter_map(|id| self.playlists.iter().find(|list| list.id == *id))
                .nth(self.home_slot)
                .and_then(|list| {
                    list.cover
                        .clone()
                        .or_else(|| self.playlist_art.get(&list.id)?.first().cloned())
                })
                .or_else(|| {
                    let home = self.home.as_ref()?;
                    home.recent
                        .first()
                        .or_else(|| home.added.first())?
                        .artwork
                        .clone()
                }),
            _ => None,
        }
    }

    /// The song the interface shows: the one playing, or for a moment after playback
    /// briefly has none (switching to stems reloads the song), the one before. Without this
    /// the colours and backgrounds would blink.
    pub(super) fn shown_item(&mut self) -> Option<QueueItem> {
        match &self.playback.current {
            Some(item) => {
                let same = self
                    .last_item
                    .as_ref()
                    .is_some_and(|(last, _)| last.track.id == item.track.id);
                if same {
                    if let Some((_, at)) = self.last_item.as_mut() {
                        *at = Instant::now();
                    }
                } else {
                    self.last_item = Some((item.clone(), Instant::now()));
                }
                Some(item.clone())
            }
            None => self
                .last_item
                .as_ref()
                .filter(|(_, at)| at.elapsed() < std::time::Duration::from_millis(1500))
                .map(|(item, _)| item.clone()),
        }
    }

    /// The playing song's look when it is measured already (nothing is started).
    pub(super) fn known_now_look(&self) -> Option<Look> {
        let path = self.playback.current.as_ref()?.track.artwork.clone()?;
        self.looks.map.get(&path).cloned().flatten()
    }

    /// The playing song's look.
    pub(super) fn now_look(&mut self) -> Option<Look> {
        let path = self.shown_item()?.track.artwork.clone()?;
        self.look(&path)
    }

    /// The window material in use now, after Windows' own settings.
    pub(super) fn material(&self) -> super::glass::Material {
        use super::glass::Material;
        let (allowed, win11) = self.glass_system;
        match Material::from_name(&self.settings.window_material) {
            // Ambient covers the whole window with its own background.
            _ if !allowed || self.ambient_look() => Material::Solid,
            Material::Mica if !win11 => Material::Acrylic,
            // Linux: real blur and a see-through window only where the compositor can show
            // them; elsewhere Needle paints the glass in a solid window.
            Material::Acrylic if cfg!(target_os = "linux") && !super::glass::system_blur() => {
                Material::Painted
            }
            Material::Clear if !super::glass::see_through() => Material::Painted,
            m => m,
        }
    }

    /// macOS Liquid Glass is on (Settings › Appearance).
    pub(super) fn liquid(&self) -> bool {
        self.material() == super::glass::Material::Liquid
    }

    /// Windows and Linux: the glass look is on, with window glass or with Ambient (one look
    /// with two strengths of cover). The sidebar and the page then float as panes over the
    /// back layer, with the cover glowing behind them. Never on macOS.
    pub(super) fn glass_look(&self) -> bool {
        !cfg!(target_os = "macos")
            && (self.ambient_look() || self.material() != super::glass::Material::Solid)
    }

    /// The glass look with the floating layout: the sidebar and the page as panes.
    pub(super) fn floating_glass(&self) -> bool {
        self.glass_look() && self.floating()
    }

    /// Linux's cover glow (the default, and Blur or Clear where the desktop cannot show
    /// them): the window stays solid, and Needle paints the glass (the cover's glow on the
    /// back layer's colour) itself.
    pub(super) fn painted_glass(&self) -> bool {
        self.material() == super::glass::Material::Painted
    }

    /// The player and the side panel float over the page (Needle 2.0's layout, after the
    /// Mac's), unless a full-window view (the big player, Immersive) covers them. On macOS with
    /// Liquid Glass they float on the system's glass; elsewhere on a frosted fill.
    pub(super) fn floating(&self) -> bool {
        !self.immersive && !(self.big && !self.big_moving)
    }

    /// The floating parts are on macOS's own glass (Liquid Glass on), not a frosted fill.
    pub(super) fn on_glass(&self) -> bool {
        self.liquid() && self.floating()
    }

    /// Room a page leaves at its foot, so its end scrolls out from under the floating player.
    pub(super) fn foot_room(&self) -> Pixels {
        if self.floating() && !self.settings.layout.player_on_top {
            px(super::player2::HEIGHT + 42.)
        } else {
            px(0.)
        }
    }

    /// macOS: what shows behind the glass and the page, drawn by the system under Needle's own
    /// layer. The page's or the playing song's cover, blurred, under a wash of the page colour
    /// (as the Ambient look does), so the glass takes the music's colours; or the page colour.
    pub(super) fn glass_backdrop(&mut self, cx: &App) -> gpui::GlassBackdrop {
        let p = theme::pal(cx);
        let path = self
            .settings
            .music_colors
            .then(|| {
                self.page_art()
                    .or_else(|| self.shown_item().and_then(|c| c.track.artwork.clone()))
            })
            .flatten();
        let blur = path
            .and_then(|path| self.look(&path))
            .and_then(|look| look.blur.clone().map(|b| (b, look.strength(p.dark))));
        let color = p.canvas.opacity(1.);
        match blur {
            Some((image, fit)) => gpui::GlassBackdrop {
                color,
                image: Some(image.to_string_lossy().to_string().into()),
                image_opacity: 0.85 * fit.max(if p.dark { 0.6 } else { 0.35 }),
                wash: if p.dark { 0.5 } else { 0.7 },
            },
            None => gpui::GlassBackdrop {
                color,
                image: None,
                image_opacity: 0.,
                wash: 0.,
            },
        }
    }

    /// Tell Windows which material to draw, when it or dark/light changed.
    pub(super) fn update_glass(&mut self, window: &mut Window, cx: &App) {
        super::glass::probe_desktop(window);
        // Full screen covers the whole display: turn off Windows' system backdrop (Mica/Acrylic)
        // there so DWM does not fight the borderless fullscreen DirectComposition surface.
        let material = if cfg!(windows) && self.immersive {
            super::glass::Material::Solid
        } else {
            self.material()
        };
        let key = (material, theme::pal(cx).dark);
        if self.glass_applied != Some(key) {
            super::glass::apply(window, key.0, key.1);
            self.glass_applied = Some(key);
        }
    }

    /// Move the app palette toward the playing cover's colours. Called once per frame.
    pub(super) fn update_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The open player and its queue always follow the song. Restore the
        // browsing surface's own colours when the player closes.
        let tint = if self.settings.music_colors {
            let browse = !self.big && !self.immersive;
            match browse.then(|| self.page_art()).flatten() {
                Some(path) => self.look(&path).map(|l| l.vivid),
                None => match self.shown_item().map(|c| c.track) {
                    // A video of a song before its song's cover is known: the theme's own
                    // colour (never the video's picture's, DESIGN part 13).
                    Some(track) if track.artwork.is_none() && super::video_ui::has_song(&track) => {
                        None
                    }
                    // No cover at all: use the colour of the made-up one.
                    Some(track) if track.artwork.is_none() => Some(super::widgets::seed_color(
                        &super::widgets::track_seed(&track),
                    )),
                    _ => self.now_look().map(|l| l.vivid),
                },
            }
        } else {
            theme::parse_hex(&self.settings.accent_color)
        };
        #[cfg(all(debug_assertions, windows))]
        self.dump_colour(tint);
        let mut target = theme::look(&self.settings.theme, tint, self.ambient_look(), cx);
        match self.material() {
            super::glass::Material::Solid => {}
            // macOS: the bars are the system's glass and backdrop, so nothing is painted there.
            super::glass::Material::Liquid => target = target.glass(1., false, 1.),
            // Clear glass shows the desktop unblurred, so it keeps more of the surface.
            super::glass::Material::Clear => {
                target = target.glass(self.settings.glass_amount, self.settings.glass_page, 0.55)
            }
            // Light glass washes text out sooner, so it keeps more of the surface too.
            _ if !target.dark => {
                target = target.glass(self.settings.glass_amount, self.settings.glass_page, 0.6)
            }
            _ => target = target.glass(self.settings.glass_amount, self.settings.glass_page, 0.8),
        }
        // Ambient: the bars and the page float over the full-window cover, part see-through.
        if self.ambient_look() {
            target.back = target.chrome.opacity(if target.dark { 0.5 } else { 0.55 });
            target.canvas = target.canvas.opacity(if target.dark { 0.62 } else { 0.7 });
        }
        target.glass = self.glass_look();
        if self.fixed_amber {
            target.accent = rgb(if target.dark { 0xe2b46c } else { 0x895008 }).into();
            target.accent_ink = if target.dark {
                rgb(0x231913).into()
            } else {
                gpui::white()
            };
            target.accent_soft = target.accent.opacity(if target.dark { 0.18 } else { 0.12 });
        }
        let shown = theme::pal(cx);
        if target != self.fade.to {
            // Switching dark and light snaps; covers fade.
            let instant = target.dark != shown.dark || !motion::enabled(cx);
            self.fade = Fade {
                from: if instant { target } else { shown },
                to: target,
                started: Instant::now(),
            };
        }
        if !motion::enabled(cx) {
            self.fade.from = self.fade.to;
        }
        let t = (self.fade.started.elapsed().as_secs_f32() * 1000. / FADE_MS).min(1.);
        let now = if t >= 1. {
            self.fade.to
        } else {
            Palette::mix(&self.fade.from, &self.fade.to, motion::ease_out(t))
        };
        if now != shown {
            theme::apply(now, cx);
        }
        if t < 1. && self.fade.from != self.fade.to {
            window.request_animation_frame();
        }
    }

    /// One feathered image across the page, independent of the window material.
    fn backdrop(
        &mut self,
        path: Option<&str>,
        height: f32,
        strength: f32,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let p = theme::pal(cx);
        let look = path.and_then(|path| self.look(path));
        let fit = look.as_ref().map_or(1., |l| l.strength(p.dark));
        let base = (if p.dark { 0.54 } else { 0.37 } * strength).min(0.72) * fit;
        let measuring = path.is_some_and(|key| self.looks.pending.contains(key));
        let glow = div().absolute().top_0().left_0().right_0().h(px(height));
        let blur = look
            .and_then(|l| l.blur)
            .or_else(|| self.page_light.waiting_background(measuring));
        if let Some(file) = blur {
            let layers =
                self.page_light
                    .layers(Some((file, super::art_fade::Finish::Header)), window, cx);
            glow.children(layers.map(move |(img_data, alpha)| {
                img(img_data)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Fill)
                    .opacity(base * alpha)
            }))
        } else {
            self.page_light.clear(window, cx);
            glow.bg(linear_gradient(
                180.,
                linear_color_stop(p.glow.opacity((0.28 * strength).min(0.4)), 0.),
                linear_color_stop(p.glow.opacity(0.), 1.),
            ))
        }
        .into_any_element()
    }
}

/// Side of one grain tile, in pixels.
const GRAIN: u32 = 384;

/// Write a tile of fine film grain: light and dark specks that average out to nothing.
pub(super) fn make_grain(path: &Path) -> Option<PathBuf> {
    if path.exists() {
        return Some(path.to_path_buf());
    }
    let mut seed = 0x9E37_79B9u32;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    let image = image::RgbaImage::from_fn(GRAIN, GRAIN, |_, _| {
        let r = next();
        let v = if r & 1 == 0 { 255 } else { 0 };
        image::Rgba([v, v, v, ((r >> 8) % 160) as u8])
    });
    std::fs::create_dir_all(path.parent()?).ok()?;
    image.save(path).ok()?;
    Some(path.to_path_buf())
}

impl AppView {
    /// Whether the cover fills the whole background ("ambient" was once a look of its own).
    pub(super) fn ambient_look(&self) -> bool {
        self.settings.ambient || self.settings.theme == "ambient"
    }

    /// Windows and Linux: Glass is on, so the playing cover glows behind the back layer and
    /// the glass takes the music's colours, as the Mac's `glass_backdrop` does. It follows
    /// Colors from the music; where Linux cannot blur, it is the glass itself, so it is
    /// always there.
    pub(super) fn glass_cover(&self) -> bool {
        use super::glass::Material;
        !cfg!(target_os = "macos")
            && !self.ambient_look()
            && (self.settings.music_colors || self.painted_glass())
            && matches!(
                self.material(),
                Material::Mica | Material::Acrylic | Material::Clear | Material::Painted
            )
    }

    /// The cover's glow behind the back layer, for Ambient and for glass alike: the page's or
    /// the playing song's cover, blurred (the cached `Look::blur`, so nothing is redrawn per
    /// frame), or the music's colour as a soft gradient, with a wash on top so text stays
    /// readable on any cover. Ambient lays it strongly over a solid base; glass half
    /// see-through over the window's glass, or a little stronger over a solid base where Linux
    /// cannot blur.
    pub(super) fn ambient_layer(
        &mut self,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let ambient = self.ambient_look();
        if !ambient && !self.glass_cover() {
            return None;
        }
        let p = theme::pal(cx);
        let shown = self.shown_item();
        let path = self
            .settings
            .music_colors
            .then(|| {
                self.page_art()
                    .or_else(|| shown.and_then(|c| c.track.artwork.clone()))
            })
            .flatten();
        let blur = path
            .as_ref()
            .and_then(|path| self.look(path))
            .and_then(|look| {
                look.blur.clone().map(|b| {
                    (
                        b,
                        look.strength(p.dark).max(if p.dark { 0.6 } else { 0.35 }),
                    )
                })
            });
        // A cover still being measured keeps the glow there is, rather than flashing the
        // plain colour in between.
        let measuring = path.is_some_and(|path| self.looks.pending.contains(&path));
        let painted = ambient || self.painted_glass();
        let d = p.dark;
        // (cover, gradient start and end, wash top and foot).
        let (cover, glow, wash) = match (ambient, painted) {
            (true, _) => (0.8, (0.55, 0.08), if d { (0.3, 0.65) } else { (0.55, 0.8) }),
            (false, true) => (0.7, (0.45, 0.06), if d { (0.2, 0.5) } else { (0.4, 0.65) }),
            (false, false) => (
                0.65,
                (0.38, 0.06),
                if d { (0.06, 0.50) } else { (0.24, 0.58) },
            ),
        };
        let layer = div()
            .absolute()
            .inset_0()
            .when(painted, |el| el.bg(p.chrome));
        // A new cover fades in over the old one, as the palette does; the old one stays until
        // the new one has loaded.
        let target = if measuring && blur.is_none() {
            self.glow_fade.shown()
        } else {
            blur.map(|(blur, fit)| (blur, cover * fit))
        };
        let gradient = target.is_none();
        let (old, new, serial) = self.glow_fade.step(target, window, cx);
        let fading = self.glow_fade.fading();
        let picture = |path: PathBuf| {
            img(path)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover)
        };
        let layer = layer
            .when(gradient, |el| {
                el.child(div().absolute().inset_0().bg(linear_gradient(
                    150.,
                    linear_color_stop(p.glow.opacity(glow.0), 0.),
                    linear_color_stop(p.glow.opacity(glow.1), 1.),
                )))
            })
            .when_some(old, |el, (path, alpha)| match serial {
                Some(serial) => el.child(motion::animate(
                    picture(path),
                    ("glow-out", serial),
                    FADE_MS as u64,
                    cx,
                    move |el, t| el.opacity(alpha * (1. - t)),
                )),
                None => el.child(picture(path).opacity(alpha)),
            })
            .when_some(new.zip(serial), |el, ((path, alpha), serial)| {
                if fading {
                    el.child(motion::animate(
                        picture(path),
                        ("glow-in", serial),
                        FADE_MS as u64,
                        cx,
                        move |el, t| el.opacity(alpha * t),
                    ))
                } else {
                    el.child(picture(path).opacity(alpha))
                }
            });
        Some(
            layer
                // On the light look a busy mid-tone background makes grey text hard to read,
                // so the wash is lighter and more even there.
                .child(div().absolute().inset_0().bg(linear_gradient(
                    180.,
                    linear_color_stop(p.chrome.opacity(wash.0), 0.),
                    linear_color_stop(p.chrome.opacity(wash.1), 1.),
                )))
                .into_any_element(),
        )
    }

    /// The header stops at the list and the inspector. Put the colour on
    /// the sheet so neither edge can cut it off, even as the header folds.
    pub(super) fn collection_tint(&self, cx: &App) -> Option<Div> {
        if !self.settings.music_colors {
            return None;
        }
        let height = match self.page {
            super::Page::Album { .. } | super::Page::Playlist(_) => 365.,
            super::Page::Favorites | super::Page::Recent => 465.,
            _ => return None,
        };
        let look = self.cached_look(&self.page_art()?)?;
        let color = look
            .vivid
            .opacity(if theme::pal(cx).dark { 0.36 } else { 0.25 });
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(height))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(color, 0.),
                    linear_color_stop(color.opacity(0.), 1.),
                )),
        )
    }

    /// The glow behind the current page: an album's or artist's own picture on their pages,
    /// otherwise the playing song's cover.
    pub(super) fn page_backdrop(&mut self, window: &mut Window, cx: &mut App) -> AnyElement {
        let shown = self.shown_item();
        let playing = self
            .settings
            .music_colors
            .then(|| shown.and_then(|c| c.track.artwork.clone()))
            .flatten();
        let (path, height, strength) = match &self.page {
            // The artist's picture is the top of their page, and scrolls with it: a glow that
            // stays put would show as a band under it.
            super::Page::Artist(name)
                if self.page_art().is_some()
                    || (self.artist_view.name == *name && self.artist_view.banner.is_some()) =>
            {
                self.page_light.clear(window, cx);
                return div().into_any_element();
            }
            super::Page::Album { .. } if self.page_art().is_some() => (self.page_art(), 520., 1.45),
            super::Page::Artist(_) => (playing, 380., 1.),
            super::Page::Home if self.featured_home && self.settings.music_colors => {
                (self.page_art().or(playing), 525., 1.45)
            }
            super::Page::Home => (playing, 440., 1.),
            super::Page::Favorites | super::Page::Recent | super::Page::Playlist(_)
                if self.settings.music_colors =>
            {
                (self.page_art().or(playing), 560., 1.15)
            }
            _ => (playing, 365., 0.77),
        };
        // Ambient paints the whole window instead; no band on top of it.
        if self.ambient_look() || (path.is_none() && !self.settings.music_colors) {
            self.page_light.clear(window, cx);
            return div().into_any_element();
        }
        self.backdrop(path.as_deref(), height, strength, window, cx)
    }

    /// Whether the page shown is scrolled down from its top.
    fn page_scrolled(&self) -> bool {
        use super::Page;
        let down = |handle: &ScrollHandle| f32::from(handle.offset().y) < -0.5;
        match &self.page {
            Page::Settings => down(&self.settings_scroll),
            Page::Timing => down(&self.timing_scroll),
            // Its list scrolls under a header that stays.
            Page::History => false,
            Page::Home
            | Page::Folders
            | Page::Import
            | Page::Search
            | Page::Sound
            | Page::Doctor
            | Page::Numbers
            | Page::MoodMap
            | Page::Radio => down(&self.page_scroll),
            Page::Artist(_) => down(&self.artist_scroll),
            // The library's lists and grids scroll under their page's header, which stays:
            // the fade at the window's top would lie on that header, not on what moves
            // (2.1.0 item 6). A grid fades under its header instead (`grid_top_fade`); a
            // song list scrolls inside its card, under the columns' header.
            _ => false,
        }
    }

    /// A library grid scrolled down: a soft edge at its top, under the page's header that
    /// stays, so the tiles fade out there rather than being cut by a straight line. Only where
    /// the page has its other soft edges (Windows and Linux, the floating player, no glass).
    pub(super) fn grid_top_fade(&self, cx: &App) -> Option<AnyElement> {
        if cfg!(target_os = "macos")
            || !self.floating()
            || self.on_glass()
            || f32::from(self.grid_scroll.0.borrow().base_handle.offset().y) >= -0.5
        {
            return None;
        }
        let c = theme::pal(cx).canvas;
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(14.))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(c, 0.),
                    linear_color_stop(c.opacity(0.), 1.),
                ))
                .into_any_element(),
        )
    }

    /// Windows and Linux: soft edges on the page, so it fades out under the title bar and
    /// under the floating player rather than stopping at a hard line. The top one shows only
    /// while the page is scrolled: at rest it would lay a band over the page's glow or banner.
    pub(super) fn scroll_edges(&self, cx: &App) -> Vec<AnyElement> {
        let c = theme::pal(cx).canvas;
        let mut edges = Vec::new();
        if self.page_scrolled() {
            edges.push(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(14.))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(c, 0.),
                        linear_color_stop(c.opacity(0.), 1.),
                    ))
                    .into_any_element(),
            );
        }
        if !self.settings.layout.player_on_top {
            edges.push(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(px(super::player2::HEIGHT + 28.))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(c.opacity(0.), 0.),
                        linear_color_stop(c.opacity(c.a * 0.85), 1.),
                    ))
                    .into_any_element(),
            );
        }
        edges
    }

    /// Film grain over the whole window, so large surfaces do not look like flat paint.
    pub(super) fn grain(&mut self, window: &Window, cx: &App) -> Option<AnyElement> {
        if self.settings.grain <= 0.001 {
            return None;
        }
        if self.grain_file.is_none() {
            let path = self
                .library
                .directory
                .join("artwork")
                .join("ambient")
                .join("grain.png");
            self.grain_file = Some(make_grain(&path));
        }
        let path = self.grain_file.clone().flatten()?;
        let size = super::widgets::content_size(window);
        let (cols, rows) = (
            (f32::from(size.width) / GRAIN as f32).ceil() as u32,
            (f32::from(size.height) / GRAIN as f32).ceil() as u32,
        );
        // Even at full strength the grain stays faint.
        let strength =
            self.settings.grain.clamp(0., 1.) * if theme::pal(cx).dark { 0.05 } else { 0.035 };
        Some(
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .opacity(strength)
                .children((0..rows).flat_map(|row| {
                    let path = path.clone();
                    (0..cols).map(move |col| {
                        img(path.clone())
                            .absolute()
                            .left(px((col * GRAIN) as f32))
                            .top(px((row * GRAIN) as f32))
                            .size(px(GRAIN as f32))
                    })
                }))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: that would bring in GPUI's own `test` attribute in place of Rust's.
    use super::measure;

    /// Saved covers end in ".img"; their colour must still be read.
    #[test]
    fn measures_covers_saved_without_an_image_extension() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cover.img");
        image::RgbImage::from_pixel(32, 32, image::Rgb([40, 150, 60]))
            .save_with_format(&path, image::ImageFormat::Jpeg)
            .unwrap();
        let look = measure(path.to_str().unwrap(), &dir.path().join("cache")).expect("measured");
        assert!(
            (look.vivid.h - 0.37).abs() < 0.05,
            "green hue, got {:?}",
            look.vivid
        );
        assert!(look.blur.is_some_and(|b| b.exists()));
    }
}
