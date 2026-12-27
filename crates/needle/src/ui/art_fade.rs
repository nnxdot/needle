//! Feather artwork once on GPUI's background executor. Each surface keeps its own
//! current and outgoing textures so changing tracks never builds a gallery in RAM.
use super::motion;
use gpui::{App, Asset, RenderImage, Window};
use std::{path::PathBuf, sync::Arc, time::Instant};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Finish {
    Header,
    Player,
    Surround(super::cover_light::Style, bool),
    Cover { sides: bool },
}

type Source = (PathBuf, Finish);
type Texture = Arc<RenderImage>;

pub(super) fn smooth(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

impl Finish {
    fn alpha(self, x: f32, y: f32) -> f32 {
        match self {
            // A broad pool of light off-centre, tapering to nothing above the rows.
            Self::Header => {
                let falloff = (x - 0.72) * 1.18;
                (1. - smooth(y)) * (0.38 + 0.62 * smooth(1. - falloff * falloff - y * y))
            }
            Self::Player | Self::Surround(..) => 1.,
            Self::Cover { sides } => {
                let foot = smooth((1. - y) / 0.41);
                let edge = if sides {
                    smooth(x.min(1. - x) / 0.17)
                } else {
                    1.
                };
                foot * edge
            }
        }
    }
}

enum Artwork {}

impl Asset for Artwork {
    type Source = Source;
    type Output = Option<Texture>;

    fn load(
        (path, finish): Source,
        _: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        async move {
            let img = image::ImageReader::open(path)
                .ok()?
                .with_guessed_format()
                .ok()?
                .decode()
                .ok()?;
            if let Finish::Surround(style, dark) = finish {
                let texture = super::cover_light::render(&img, style, dark)?;
                return Some(Arc::new(RenderImage::new(vec![image::Frame::new(texture)])));
            }
            let side = img.width().min(img.height());
            if side == 0 {
                return None;
            }
            // Match ObjectFit::Cover for wide artwork. Bound the original-file fallback
            // while the thumbnail service prepares its regular sized copy.
            let mut pixels = if img.width() == img.height() && side <= 1536 {
                img.into_rgba8()
            } else {
                let square = img.crop_imm(
                    (img.width() - side) / 2,
                    (img.height() - side) / 2,
                    side,
                    side,
                );
                if side > 1536 {
                    square.thumbnail(1536, 1536).into_rgba8()
                } else {
                    square.into_rgba8()
                }
            };
            let edge = pixels.width().saturating_sub(1).max(1) as f32;
            for (x, y, pixel) in pixels.enumerate_pixels_mut() {
                let alpha = finish.alpha(x as f32 / edge, y as f32 / edge);
                pixel[3] = (pixel[3] as f32 * alpha).round() as u8;
                pixel.0.swap(0, 2); // GPUI expects BGRA.
            }
            Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
        }
    }
}

#[derive(Default)]
pub(super) struct ArtFade {
    requested: Option<Source>,
    loaded: bool,
    animate_on_load: bool,
    current: Option<Texture>,
    previous: Option<Texture>,
    since: Option<Instant>,
}

impl ArtFade {
    /// Hold a background only during the initial colour measurement for its successor.
    pub(super) fn waiting_background(&self, measuring: bool) -> Option<PathBuf> {
        self.requested
            .as_ref()
            .filter(|_| measuring)
            .map(|(file, _)| file.clone())
    }

    fn forget_previous(&mut self, window: &mut Window, cx: &mut App) {
        if let Some(old) = self.previous.take() {
            cx.drop_image(old, Some(window));
        }
    }

    pub(super) fn clear(&mut self, window: &mut Window, cx: &mut App) {
        if let Some(source) = self.requested.take() {
            cx.remove_asset::<Artwork>(&source);
        }
        self.forget_previous(window, cx);
        if let Some(texture) = self.current.take() {
            cx.drop_image(texture, Some(window));
        }
        self.since = None;
        self.loaded = false;
    }

    fn progress(&self, cover: bool) -> f32 {
        let duration = if cover { 0.36 } else { 0.56 };
        self.since
            .map_or(1., |at| smooth(at.elapsed().as_secs_f32() / duration))
    }

    /// Return at most two images. Keep the last decoded image while the next loads.
    /// A change made with Reduce Motion on settles immediately, even mid-transition.
    pub(super) fn layers(
        &mut self,
        source: Option<Source>,
        window: &mut Window,
        cx: &mut App,
    ) -> impl Iterator<Item = (Texture, f32)> + use<> {
        let animate = motion::enabled(cx) && !motion::by_key();
        if self.requested != source {
            self.animate_on_load = animate;
            if let Some(old) = std::mem::replace(&mut self.requested, source) {
                cx.remove_asset::<Artwork>(&old);
            }
            self.loaded = false;
        }
        let cover = matches!(self.requested, Some((_, Finish::Cover { .. })));
        // Returning to Glow dissolves the extra light into the original blur.
        // There is no replacement texture to load in that case.
        if !self.loaded
            && let Some(texture) = match self.requested.as_ref() {
                Some(key) => window.use_asset::<Artwork>(key, cx),
                None => Some(None),
            }
        {
            self.loaded = true;
            // Rapid skips can finish loading a third image while the second is
            // still nearly invisible. Dissolve from whichever image dominates.
            if self.previous.is_some() && self.progress(cover) < 0.5 {
                std::mem::swap(&mut self.previous, &mut self.current);
            }
            self.forget_previous(window, cx);
            self.previous = std::mem::replace(&mut self.current, texture);
            self.since = (animate
                && self.animate_on_load
                && (self.current.is_some() || self.previous.is_some()))
            .then(Instant::now);
        }
        let t = if animate { self.progress(cover) } else { 1. };
        if t < 1. {
            window.request_animation_frame();
        } else {
            self.since = None;
            self.forget_previous(window, cx);
        }
        // Keep the opaque centre of outgoing art behind its replacement a little
        // longer. The translucent light underneath uses a straight dissolve.
        let out = if cover { 1. - t.powi(3) } else { 1. - t };
        self.previous
            .clone()
            .map(|img| (img, out))
            .into_iter()
            .chain(self.current.clone().map(|img| (img, t)))
    }
}

#[cfg(test)]
mod tests {
    use super::Finish;

    #[test]
    fn cover_keeps_detail_and_fades_cleanly_at_the_edges() {
        let mask = Finish::Cover { sides: true };
        assert_eq!(mask.alpha(0.5, 0.5), 1.);
        assert_eq!(mask.alpha(0., 0.5), 0.);
        assert_eq!(mask.alpha(1., 0.5), 0.);
        assert_eq!(mask.alpha(0.5, 1.), 0.);
        assert!(mask.alpha(0.07, 0.80) < mask.alpha(0.07, 0.4));
        assert_eq!(Finish::Cover { sides: false }.alpha(0., 0.5), 1.);
    }

    #[test]
    fn header_dissolves_without_a_seam() {
        for x in [0., 0.25, 0.5, 0.75, 1.] {
            let mut previous = 1.;
            for y in 0..=100 {
                let alpha = Finish::Header.alpha(x, y as f32 / 100.);
                assert!((0. ..=previous).contains(&alpha));
                previous = alpha;
            }
            assert_eq!(previous, 0.);
        }
    }
}
