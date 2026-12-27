//! Lighting behind Immersive Cover. Build a wide texture from a small copy of
//! the sleeve on the asset executor. The original artwork remains a separate,
//! sharp, unmodified layer. Neither resizing nor playback regenerates the light.
use image::{RgbImage, Rgba, RgbaImage};
use super::{
    AppView,
    art_fade::{Finish, smooth},
    motion, pal, thumbs,
};
use gpui::{prelude::*, *};

pub(super) const KEY: &str = "desktop.immersive_style";

#[derive(
    Debug, Default, Clone, Copy, Hash, PartialEq, Eq, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub(super) enum Style {
    #[default]
    Silk,
    Prism,
    Glow,
}

type Color = [f32; 3];
const WIDTH: u32 = 1536;
const HEIGHT: u32 = 640;

fn mix(a: Color, b: Color, t: f32) -> Color {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

fn sample(cover: &RgbImage, x: f32, y: f32) -> Color {
    let x = x.clamp(0., 1.) * (cover.width() - 1) as f32;
    let y = y.clamp(0., 1.) * (cover.height() - 1) as f32;
    let (ix, iy) = (x as u32, y as u32);
    let row = |r| {
        mix(
            cover.get_pixel(ix, r).0.map(f32::from),
            cover
                .get_pixel((ix + 1).min(cover.width() - 1), r)
                .0
                .map(f32::from),
            x - ix as f32,
        )
    };
    mix(
        row(iy),
        row((iy + 1).min(cover.height() - 1)),
        y - iy as f32,
    )
}

// Use the same hue analysis as the rest of Needle, independently for each
// region. A tiny saturated logo should not recolor the whole window.
fn tint(cover: &RgbImage, x: f32, y: f32) -> Color {
    let (w, h) = cover.dimensions();
    let crop = image::imageops::crop_imm(
        cover,
        (x * w as f32) as u32,
        (y * h as f32) as u32,
        w.div_ceil(2),
        h.div_ceil(2),
    )
    .to_image();
    let mut color =
        super::ambient::vivid_color(&crop).unwrap_or_else(|| gpui::hsla(0., 0., 0.5, 1.));
    color.s = (color.s * 1.24).min(0.90);
    color.l = 0.68 - 0.18 * color.s;
    let rgb: gpui::Rgba = color.into();
    [rgb.r * 255., rgb.g * 255., rgb.b * 255.]
}

// A fold has a bright crease, a long soft roll and a short shadow on the back.
fn fold(distance: f32, width: f32) -> (f32, f32) {
    let d = distance / width;
    let light = (-d.abs() * if d < 0. { 4.9 } else { 0.84 }).exp();
    let rim = (-d.abs() * 34.).exp();
    (light, rim)
}

fn silk(cover: &RgbImage, out: &mut RgbaImage, dark: bool) {
    let strength = if dark { 0.91 } else { 0.78 };
    let left = tint(cover, 0., 0.);
    let right = tint(cover, 0.5, 0.);
    let low = tint(cover, 0.40, 0.5);
    // Let each record bend the creases a little differently.
    let phase = (left[1] - right[0]) * 0.002;
    for x in 0..WIDTH {
        let u = x as f32 / (WIDTH - 1) as f32;
        let a = mix(left, right, smooth(u));
        let b = mix(
            low,
            mix(right, left, u),
            0.13 + 0.29 * (u * 11.).sin().abs(),
        );
        let crest = 0.36 + 0.195 * (u * 11.5 - 1.09 + phase).sin();
        let bend = 0.50 + 0.155 * (u * 11.9 + 1.58 - phase).sin();
        let ripple = 0.50 + 0.22 * (u * 9.7 - 0.64 + phase).sin();
        let width = 0.10 + 0.13 * (0.5 + 0.5 * (u * 17.).cos());
        for y in 0..HEIGHT {
            let v = y as f32 / (HEIGHT - 1) as f32;
            let (main, rim) = fold(v - crest, width);
            let (middle, line) = fold(bend - v, width * 0.5);
            let (base, glint) = fold(v - ripple, 0.12);
            let shine = (rim * 0.45 + line * 0.31 + glint * 0.24).min(1.);
            let body = main * 0.81 + middle * 0.26;
            let foot = base * 0.77 + middle * 0.27;
            let color = std::array::from_fn(|i| {
                let light = if dark {
                    5. + a[i] * (body + 0.085) + b[i] * (foot + 0.042)
                } else {
                    250. - (250. - a[i]) * (body + 0.06) - (250. - b[i]) * (foot + 0.04)
                };
                let light = light.clamp(0., 235.);
                light + (255. - light) * shine
            });
            out.put_pixel(x, y, bgra(color, strength * smooth((1. - v) / 0.38)));
        }
    }
}

// The face of each rib samples a narrow strip at a different angle. Blur
// before sampling so the outer glass catches colour rather than repeating faces.
fn prism(cover: &RgbImage, out: &mut RgbaImage, dark: bool) {
    let strength = if dark { 0.84 } else { 0.50 };
    for x in 0..WIDTH {
        let u = x as f32 / (WIDTH - 1) as f32;
        let edge = (2. * u - 1.).abs();
        let rib = (u * 44.).fract();
        let curve = 2. * rib - 1.;
        let arc = (1. - curve * curve).max(0.).sqrt();
        let refraction = curve * (0.06 + 0.16 * (1. - arc));
        let across = if u < 0.5 { 0.19 } else { 0.81 };
        let src = across + (edge - 0.68) * 0.8 * (0.5 - u).signum() + refraction;
        let highlight = 0.48 * (-rib * 26.).exp() + 0.12 * (-rib * 6.).exp();
        let lens = 0.28 + 0.65 * arc - 0.13 * curve;
        for y in 0..HEIGHT {
            let v = y as f32 / (HEIGHT - 1) as f32;
            let light = sample(cover, src, v * 1.16 + 0.09 * curve - 0.06);
            let mean = (light[0] + light[1] + light[2]) / 3.;
            let shine = highlight * (0.42 + mean / 255.);
            let color = light.map(|c| {
                let base = (c + 0.7 * (c - mean)).max(0.) * lens;
                base + (255. - base) * shine
            });
            out.put_pixel(
                x,
                y,
                bgra(
                    color,
                    strength * smooth((0.91 - v) / 0.44) * smooth((edge - 0.06) / 0.37),
                ),
            );
        }
    }
}

fn bgra([r, g, b]: Color, opacity: f32) -> Rgba<u8> {
    Rgba([b as u8, g as u8, r as u8, (opacity * 255.) as u8])
}

pub(super) fn render(image: &image::DynamicImage, style: Style, dark: bool) -> Option<RgbaImage> {
    if style == Style::Glow || image.width() == 0 || image.height() == 0 {
        return None;
    }
    let thumb = image.thumbnail(80, 80).into_rgb8();
    let cover = image::imageops::blur(&thumb, if style == Style::Silk { 1.3 } else { 3.2 });
    let mut out = RgbaImage::new(WIDTH, HEIGHT);
    match style {
        Style::Silk => silk(&cover, &mut out, dark),
        Style::Prism => prism(&cover, &mut out, dark),
        Style::Glow => return None,
    }
    Some(out)
}

impl AppView {
    /// The sheet of light is independent of the sharp cover. Keep it behind
    /// moving covers and the queue, and reuse it at any window or pane size.
    pub(super) fn immersive_light(
        &mut self,
        path: Option<&str>,
        width: f32,
        height: f32,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let source = path
            .filter(|_| self.cover_style != Style::Glow)
            .and_then(|path| {
                // The thumbnail service triggers a redraw on completion. While it
                // works, hold the current light instead of decoding the original twice.
                let file = thumbs::for_square(path, 144.)
                    .or_else(|| self.cover_light.waiting_background(true))?;
                Some((file, Finish::Surround(self.cover_style, pal(cx).dark)))
            });
        let mut layers = self.cover_light.layers(source, window, cx).peekable();
        layers.peek()?;
        let field = div()
            .absolute()
            .top_0()
            .left_0()
            .w(px(width))
            .h(px(height * 1.05))
            .children(layers.map(|(image, alpha)| {
                img(image)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Fill)
                    .opacity(alpha)
            }));
        let playing = self.playback.playing;
        Some(motion::animate(
            field,
            ("cover-focus", playing as usize),
            740,
            cx,
            move |el, t| {
                // Let the light spread on Play, then come to rest. No loop.
                let focus = if playing { t } else { 1. - t };
                let offset = width * 0.033 * focus;
                el.left(px(-offset)).w(px(width + 2. * offset))
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{HEIGHT, Style, WIDTH, render};
    use image::{DynamicImage, Rgb, RgbImage};

    #[test]
    fn cover_choices_round_trip_as_desktop_preferences() {
        assert_eq!(Style::default(), Style::Silk);
        for (choice, name) in [
            (Style::Silk, "silk"),
            (Style::Prism, "prism"),
            (Style::Glow, "glow"),
        ] {
            let json = serde_json::to_value(choice).unwrap();
            assert_eq!(json, name);
            assert_eq!(serde_json::from_value::<Style>(json).unwrap(), choice);
        }
    }

    #[test]
    fn glow_reuses_the_player_blur() {
        assert!(render(&DynamicImage::new_rgb8(1, 1), Style::Glow, true).is_none());
        assert!(render(&DynamicImage::new_rgb8(0, 0), Style::Prism, false).is_none());
    }

    #[test]
    fn effects_leave_song_details_clear_even_on_tiny_covers() {
        let image = DynamicImage::ImageRgb8(RgbImage::from_pixel(1, 1, Rgb([160, 70, 120])));
        for style in [Style::Silk, Style::Prism] {
            let field = render(&image, style, true).unwrap();
            assert_eq!(field.dimensions(), (WIDTH, HEIGHT));
            assert!(field.rows().next_back().unwrap().all(|pixel| pixel[3] == 0));
            assert!(field.get_pixel(WIDTH / 8, HEIGHT / 3)[3] > 0);
        }
    }
}
