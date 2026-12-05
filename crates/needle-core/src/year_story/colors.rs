//! Three colours from a picture, for a story page: the strongest bands of hue, made dark enough
//! for off-white text (`#f3f1ee`) to read on them.
use std::path::Path;

/// The brightest a page colour may be, as relative luminance. White text `#f3f1ee` (0.88) on
/// this is 3.7:1 before anything else; the story draws its aurora at 63% over `#141211` and a
/// dark vignette on top, which brings it past 5:1.
const MOST_LUMINANCE: f32 = 0.2;
/// The darkest, so the colour still shows as a colour.
const LEAST_LIGHTNESS: f32 = 0.12;

/// Reads a picture and gives its three page colours, or None when it cannot be read.
pub fn palette_from_file(path: &Path) -> Option<[u32; 3]> {
    let image = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    Some(palette(&image.thumbnail(48, 48).to_rgb8()))
}

/// Hue, saturation, lightness, each 0..=1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsl(pub f32, pub f32, pub f32);

pub fn hsl(r: f32, g: f32, b: f32) -> Hsl {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.;
    if max - min < 1e-6 {
        return Hsl(0., 0., l);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2. - max - min)
    } else {
        d / (max + min)
    };
    let h = if max == r {
        (g - b) / d + if g < b { 6. } else { 0. }
    } else if max == g {
        (b - r) / d + 2.
    } else {
        (r - g) / d + 4.
    };
    Hsl(h / 6., s, l)
}

pub fn rgb(c: Hsl) -> (f32, f32, f32) {
    let Hsl(h, s, l) = c;
    if s <= 0. {
        return (l, l, l);
    }
    let q = if l < 0.5 { l * (1. + s) } else { l + s - l * s };
    let p = 2. * l - q;
    let channel = |t: f32| {
        let t = t.rem_euclid(1.);
        if t < 1. / 6. {
            p + (q - p) * 6. * t
        } else if t < 0.5 {
            q
        } else if t < 2. / 3. {
            p + (q - p) * (2. / 3. - t) * 6.
        } else {
            p
        }
    };
    (channel(h + 1. / 3.), channel(h), channel(h - 1. / 3.))
}

/// WCAG relative luminance of 0xRRGGBB.
pub fn luminance(color: u32) -> f32 {
    let lin = |v: u32| {
        let c = v as f32 / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin((color >> 16) & 255) + 0.7152 * lin((color >> 8) & 255) + 0.0722 * lin(color & 255)
}

fn pack((r, g, b): (f32, f32, f32)) -> u32 {
    let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u32;
    (byte(r) << 16) | (byte(g) << 8) | byte(b)
}

/// The colour made calm and dark enough to sit behind off-white text.
pub fn story_safe(c: Hsl) -> u32 {
    let Hsl(h, s, mut l) = c;
    let s = s.min(0.8);
    l = l.clamp(LEAST_LIGHTNESS, 0.6);
    while l > 0.02 && luminance(pack(rgb(Hsl(h, s, l)))) > MOST_LUMINANCE {
        l -= 0.01;
    }
    pack(rgb(Hsl(h, s, l)))
}

/// The three page colours of a (small) picture.
pub fn palette(image: &image::RgbImage) -> [u32; 3] {
    const BINS: usize = 12;
    let mut weight = [0f32; BINS];
    // Hue as a direction (x, y), saturation and lightness, each weighted.
    let mut sums = [(0f32, 0f32, 0f32, 0f32); BINS];
    let (mut r, mut g, mut b, mut n) = (0f32, 0f32, 0f32, 0f32);
    for p in image.pixels() {
        let (pr, pg, pb) = (p[0] as f32 / 255., p[1] as f32 / 255., p[2] as f32 / 255.);
        (r, g, b, n) = (r + pr, g + pg, b + pb, n + 1.);
        let c = hsl(pr, pg, pb);
        if c.2 < 0.08 || c.2 > 0.95 || c.1 < 0.15 {
            continue;
        }
        let w = c.1 * c.1 * (1. - (c.2 - 0.5).abs() * 1.6).max(0.05);
        let bin = ((c.0 * BINS as f32) as usize).min(BINS - 1);
        let angle = c.0 * std::f32::consts::TAU;
        weight[bin] += w;
        let s = &mut sums[bin];
        *s = (
            s.0 + angle.cos() * w,
            s.1 + angle.sin() * w,
            s.2 + c.1 * w,
            s.3 + c.2 * w,
        );
    }
    let average = if n > 0. {
        hsl(r / n, g / n, b / n)
    } else {
        Hsl(0., 0., 0.1)
    };
    let score =
        |i: usize| weight[i] + 0.5 * (weight[(i + BINS - 1) % BINS] + weight[(i + 1) % BINS]);
    let mut order: Vec<usize> = (0..BINS).collect();
    order.sort_by(|a, b| score(*b).total_cmp(&score(*a)));
    let mut picked: Vec<usize> = vec![];
    for bin in order {
        if picked.len() == 3 || weight[bin] < n.max(1.) * 0.01 {
            continue;
        }
        let far = picked.iter().all(|p| {
            let d = (*p as i32 - bin as i32).rem_euclid(BINS as i32);
            d.min(BINS as i32 - d) >= 2
        });
        if far {
            picked.push(bin);
        }
    }
    let mut colors: Vec<Hsl> = picked
        .iter()
        .map(|&bin| {
            let (x, y, s, l) = sums[bin];
            let w = weight[bin];
            let hue = y.atan2(x).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
            Hsl(hue, s / w, l / w)
        })
        .collect();
    // Too few colours: shades of the strongest one (or of the average, for a grey picture).
    let base = colors.first().copied().unwrap_or(average);
    let shades = [
        Hsl(base.0, base.1, base.2 * 0.55),
        Hsl((base.0 + 0.06).rem_euclid(1.), base.1 * 0.8, base.2 * 0.8),
        base,
    ];
    let mut i = 0;
    while colors.len() < 3 {
        colors.push(shades[i]);
        i += 1;
    }
    [
        story_safe(colors[0]),
        story_safe(colors[1]),
        story_safe(colors[2]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_dark_enough_for_light_text() {
        // A bright yellow and sky blue picture.
        let image = image::RgbImage::from_fn(32, 32, |x, _| {
            if x < 16 {
                image::Rgb([250, 230, 40])
            } else {
                image::Rgb([120, 200, 250])
            }
        });
        let colors = palette(&image);
        for c in colors {
            assert!(luminance(c) <= MOST_LUMINANCE + 0.005, "{c:06x}");
        }
        // Still yellow-ish and blue-ish, not grey.
        let hues: Vec<f32> = colors
            .iter()
            .map(|c| {
                hsl(
                    ((c >> 16) & 255) as f32 / 255.,
                    ((c >> 8) & 255) as f32 / 255.,
                    (c & 255) as f32 / 255.,
                )
                .0
            })
            .collect();
        assert!(hues.iter().any(|h| (0.1..0.2).contains(h)), "{hues:?}");
        assert!(hues.iter().any(|h| (0.5..0.65).contains(h)), "{hues:?}");
        // A grey picture still gives three colours.
        let grey = image::RgbImage::from_pixel(8, 8, image::Rgb([128, 128, 128]));
        assert!(
            palette(&grey)
                .iter()
                .all(|c| luminance(*c) <= MOST_LUMINANCE + 0.005)
        );
        // Text #f3f1ee on the brightest allowed colour: at least 3.5:1 before the vignette.
        let text = luminance(0xf3f1ee);
        assert!((text + 0.05) / (MOST_LUMINANCE + 0.05) >= 3.5);
    }

    #[test]
    fn hsl_round_trips() {
        for c in [0xc4512f, 0x1f6f6a, 0xe2b46c, 0x000000, 0xffffff] {
            let h = hsl(
                ((c >> 16) & 255) as f32 / 255.,
                ((c >> 8) & 255) as f32 / 255.,
                (c & 255) as f32 / 255.,
            );
            assert_eq!(pack(rgb(h)), c);
        }
    }
}
