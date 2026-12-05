//! What the year story draws that GPUI has no ready element for: its curves, shapes made as
//! SVG once (the outlined year, the ring of words, the genre shape), covers turned on the CPU
//! (GPUI cannot turn a picture), and the parts painted on a canvas (the card's edge light, the
//! confetti). GPUI has no blur, no conic gradient and no 3D: see YEAR-STORY.md.
use super::assets::{has_made, put_made};
use gpui::*;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

/// Needle amber, the one accent.
pub const AMBER: u32 = 0xe2b46c;
/// Off-white text.
pub const PAPER: u32 = 0xf3f1ee;
/// The story's background.
pub const INK: u32 = 0x0f0d0c;

pub fn hex(rgb: u32) -> Hsla {
    rgb_a(rgb, 1.)
}

pub fn rgb_a(rgb: u32, a: f32) -> Hsla {
    let mut c: Hsla = gpui::rgb(rgb).into();
    c.a = a;
    c
}

/// A CSS `cubic-bezier` curve, solved for x by Newton steps and bisection.
#[derive(Clone, Copy)]
pub struct Curve(pub f32, pub f32, pub f32, pub f32);

/// Entering things: `cubic-bezier(.23,1,.32,1)`.
pub const OUT: Curve = Curve(0.23, 1., 0.32, 1.);
/// Opening and closing the story: `cubic-bezier(.32,.72,0,1)`.
pub const DRAWER: Curve = Curve(0.32, 0.72, 0., 1.);
/// A light bounce: `cubic-bezier(.34,1.3,.64,1)`.
pub const SPRING: Curve = Curve(0.34, 1.3, 0.64, 1.);
/// The share card landing: `cubic-bezier(.34,1.35,.64,1)`.
pub const LAND: Curve = Curve(0.34, 1.35, 0.64, 1.);
/// The odometer: `cubic-bezier(.16,1,.3,1)`.
pub const ODO: Curve = Curve(0.16, 1., 0.3, 1.);
/// Song rows flying in: `cubic-bezier(.16,1.2,.3,1)`.
pub const SLIDE: Curve = Curve(0.16, 1.2, 0.3, 1.);
/// The month tag dropping in: `cubic-bezier(.2,1.5,.3,1)`.
pub const DROP: Curve = Curve(0.2, 1.5, 0.3, 1.);
/// The light across the year: `cubic-bezier(.77,0,.175,1)`.
pub const IN_OUT: Curve = Curve(0.77, 0., 0.175, 1.);

impl Curve {
    pub fn at(self, t: f32) -> f32 {
        let Curve(x1, y1, x2, y2) = self;
        let t = t.clamp(0., 1.);
        if t <= 0. || t >= 1. {
            return t;
        }
        let bez = |a: f32, b: f32, s: f32| {
            let u = 1. - s;
            3. * u * u * s * a + 3. * u * s * s * b + s * s * s
        };
        let slope = |a: f32, b: f32, s: f32| {
            let u = 1. - s;
            3. * u * u * a + 6. * u * s * (b - a) + 3. * s * s * (1. - b)
        };
        let mut s = t;
        for _ in 0..8 {
            let d = slope(x1, x2, s);
            if d.abs() < 1e-5 {
                break;
            }
            s -= (bez(x1, x2, s) - t) / d;
        }
        if !(0. ..=1.).contains(&s) || (bez(x1, x2, s) - t).abs() > 1e-3 {
            let (mut lo, mut hi) = (0f32, 1f32);
            s = t;
            for _ in 0..30 {
                let x = bez(x1, x2, s);
                if (x - t).abs() < 1e-5 {
                    break;
                }
                if x < t {
                    lo = s;
                } else {
                    hi = s;
                }
                s = (lo + hi) / 2.;
            }
        }
        bez(y1, y2, s)
    }
}

/// How far an animation of `ms` that starts at `delay` is at `t` (all in ms), 0 to 1, before
/// its curve.
pub fn phase(t: f32, delay: f32, ms: f32) -> f32 {
    ((t - delay) / ms.max(1.)).clamp(0., 1.)
}

/// The drawing's spread of delays: `span * (1 - (1 - i/(n-1))^2)`, quick at first, then
/// closer together, so a group reads as one wave and not a metronome.
pub fn spread(i: usize, n: usize, span: f32) -> f32 {
    let x = i as f32 / (n.max(2) - 1) as f32;
    (span * (1. - (1. - x).powi(2))).round()
}

/// A soft round light in `rgb`, as a small picture (64 px): full in the middle, fading to
/// nothing at its edge. One per colour, made once.
fn glow_image(rgb: u32) -> std::sync::Arc<Image> {
    static MADE: LazyLock<Mutex<std::collections::HashMap<u32, std::sync::Arc<Image>>>> =
        LazyLock::new(Default::default);
    let mut made = MADE.lock().unwrap_or_else(|p| p.into_inner());
    made.entry(rgb)
        .or_insert_with(|| {
            const SIDE: u32 = 64;
            let (r, g, b) = ((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
            let picture = image::RgbaImage::from_fn(SIDE, SIDE, |x, y| {
                let half = SIDE as f32 / 2.;
                // Clear from 88% out, so the cut edge (see `glow_box`) shows no line.
                let d = (((x as f32 + 0.5 - half).powi(2) + (y as f32 + 0.5 - half).powi(2))
                    .sqrt()
                    / (half * 0.88))
                    .min(1.);
                // As the drawing's radial gradient: full, about half at 45%, none at the edge.
                let a = if d < 0.45 {
                    1. - 0.45 * d / 0.45
                } else {
                    0.55 * (1. - (d - 0.45) / 0.55)
                };
                image::Rgba([r, g, b, (a.clamp(0., 1.) * 255.).round() as u8])
            });
            let mut png = std::io::Cursor::new(Vec::new());
            let _ = picture.write_to(&mut png, image::ImageFormat::Png);
            std::sync::Arc::new(Image::from_bytes(ImageFormat::Png, png.into_inner()))
        })
        .clone()
}

/// The soft light in `color` (its alpha is the light's strength) filling the box at (`left`,
/// `top`), `w` by `h`: a small picture stretched by the GPU, so a light 1000 px wide costs no
/// more than a small one. Stretched, the picture's outermost texels pick up the GPU's
/// neighbouring pictures as thin lines, so that edge (clear anyway) is cut.
pub fn glow_box(color: Hsla, left: f32, top: f32, w: f32, h: f32) -> Div {
    let rgb = color.to_rgb();
    let key = ((rgb.r * 255.).round() as u32) << 16
        | ((rgb.g * 255.).round() as u32) << 8
        | (rgb.b * 255.).round() as u32;
    let (mx, my) = (2. * w / 64., 2. * h / 64.);
    div()
        .absolute()
        .left(px(left + mx))
        .top(px(top + my))
        .w(px((w - 2. * mx).max(0.)))
        .h(px((h - 2. * my).max(0.)))
        .overflow_hidden()
        .opacity(color.a)
        .child(
            // Stretched to the whole box (a picture keeps its shape by default, and its edges
            // then fell inside the box, past the cut, as lines).
            img(glow_image(key))
                .absolute()
                .left(px(-mx))
                .top(px(-my))
                .w(px(w))
                .h(px(h))
                .object_fit(ObjectFit::Fill),
        )
}

/// The small arrow under the month tag.
pub fn tip() -> SharedString {
    put_made(
        "tip",
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 10 5'><path d='M0 0h10L5 5z' fill='#fff'/></svg>"
            .into(),
    )
}

/// A play triangle with round corners, for the card's button.
pub fn play_shape() -> SharedString {
    put_made(
        "play",
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 9 12'><path d='M0 0L9 6L0 12z' fill='#fff'/></svg>"
            .into(),
    )
}

/// The shine on the record that slides out of the top song's cover, turned to show it
/// spinning.
pub fn shine() -> SharedString {
    put_made(
        "shine",
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 100 100'>\
<path d='M50 50L38 2A48 48 0 0 1 62 2z' fill='#fff'/><path d='M50 50L62 98A48 48 0 0 1 38 98z' fill='#fff'/></svg>"
            .into(),
    )
}

/// The fonts the made shapes use: Needle's title font and text font, from assets/fonts.
fn fonts() -> std::sync::Arc<usvg::fontdb::Database> {
    static DB: LazyLock<std::sync::Arc<usvg::fontdb::Database>> = LazyLock::new(|| {
        let mut db = usvg::fontdb::Database::new();
        for data in [
            include_bytes!("../../../../assets/fonts/BricolageGrotesque-800.ttf").as_slice(),
            include_bytes!("../../../../assets/fonts/Inter-700.ttf").as_slice(),
        ] {
            db.load_font_data(data.to_vec());
        }
        std::sync::Arc::new(db)
    });
    DB.clone()
}

/// Text in an SVG turned into plain shapes, so GPUI's SVG drawing (which has no fonts) can
/// show it.
fn as_shapes(svg: &str) -> Option<String> {
    let options = usvg::Options {
        fontdb: fonts(),
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(svg, &options).ok()?;
    Some(tree.to_string(&usvg::WriteOptions::default()))
}

/// The bounds of the text in an SVG, stroke included: (x, y, width, height).
fn text_bounds(svg: &str) -> Option<(f32, f32, f32, f32)> {
    let options = usvg::Options {
        fontdb: fonts(),
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(svg, &options).ok()?;
    let b = tree.root().abs_stroke_bounding_box();
    (b.width() > 0.).then(|| (b.x(), b.y(), b.width(), b.height()))
}

/// The year drawn as an outline (Bricolage Grotesque 800 at 196 px, a 1.5 px stroke, letters
/// drawn 5% closer as in the drawing), and its size in px at 196 px. Tint it with the text
/// colour.
pub fn year_outline(year: i32) -> Option<(SharedString, f32, f32)> {
    static SIZES: LazyLock<Mutex<std::collections::HashMap<i32, (f32, f32)>>> =
        LazyLock::new(Default::default);
    let name = format!("year-outline-{year}");
    if has_made(&name)
        && let Some(&(w, h)) = SIZES.lock().ok()?.get(&year)
    {
        return Some((format!("needle/made/{name}.svg").into(), w, h));
    }
    let text = |view: &str| {
        format!(
            "<svg xmlns='http://www.w3.org/2000/svg' {view}><text x='0' y='196' \
font-family='Bricolage Grotesque' font-weight='800' font-size='196' letter-spacing='-9.8' \
fill='none' stroke='#fff' stroke-width='1.5'>{year}</text></svg>"
        )
    };
    let (x, y, w, h) = text_bounds(&text("width='1200' height='400'"))?;
    let svg = as_shapes(&text(&format!(
        "width='{w}' height='{h}' viewBox='{x} {y} {w} {h}'"
    )))?;
    SIZES.lock().ok()?.insert(year, (w, h));
    Some((put_made(&name, svg), w, h))
}

/// "TOP ARTIST 2026 •" three times round a circle (Inter 700, 12.5 px, wide spacing), for a
/// 220 px box. Turned while the page shows.
pub fn ring(year: i32) -> Option<SharedString> {
    let name = format!("ring-{year}");
    if has_made(&name) {
        return Some(format!("needle/made/{name}.svg").into());
    }
    let words = format!("TOP ARTIST {year} \u{2022} ").repeat(3);
    let svg = as_shapes(&format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='220' height='220' viewBox='0 0 220 220'>\
<defs><path id='c' d='M110,110 m-96,0 a96,96 0 1,1 192,0 a96,96 0 1,1 -192,0'/></defs>\
<text font-family='Inter' font-weight='700' font-size='12.5' letter-spacing='3' fill='#fff'>\
<textPath href='#c'>{words}</textPath></text></svg>"
    ))?;
    Some(put_made(&name, svg))
}

/// The genre shape on the share card (3 genres or more): its outer ring and its filled shape,
/// each a mask for 52 px.
pub fn radar(shares: &[f32]) -> Option<(SharedString, SharedString)> {
    if shares.len() < 3 {
        return None;
    }
    let most = shares.iter().cloned().fold(0., f32::max).max(1e-6);
    let n = shares.len() as f32;
    let point = |i: usize, r: f32| {
        let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / n;
        format!("{:.2},{:.2}", 26. + r * a.cos(), 26. + r * a.sin())
    };
    let shape: Vec<String> = shares
        .iter()
        .enumerate()
        .map(|(i, s)| point(i, 6. + 20. * (s / most).sqrt()))
        .collect();
    let outer: Vec<String> = (0..shares.len()).map(|i| point(i, 24.)).collect();
    let key: u64 = shares
        .iter()
        .fold(1469598103934665603, |h, s| (h ^ (s * 1000.) as u64).wrapping_mul(1099511628211));
    let head = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 52 52'>";
    Some((
        put_made(
            &format!("radar-ring-{key}"),
            format!(
                "{head}<polygon points='{}' fill='none' stroke='#fff' stroke-width='1'/></svg>",
                outer.join(" ")
            ),
        ),
        put_made(
            &format!("radar-shape-{key}"),
            format!(
                "{head}<polygon points='{}' fill='#fff'/></svg>",
                shape.join(" ")
            ),
        ),
    ))
}

// Covers turned on the CPU, with their shadow, for the card's fan.

/// Covers being made now, and covers made.
static TURNING: LazyLock<Mutex<(HashSet<PathBuf>, HashSet<PathBuf>)>> =
    LazyLock::new(Default::default);

/// How much room a turned cover's picture keeps around the cover, for its corners and shadow:
/// the picture is `side * TURN_ROOM` wide.
pub const TURN_ROOM: f32 = 1.9;

/// The picture of a cover turned by `angle` degrees with its soft shadow, `side` device pixels
/// wide, kept in `dir`. `None` while it is being made (in the background); the cover shows
/// unturned until then.
pub fn turned_cover(
    dir: &Path,
    art: Option<&str>,
    seed: &str,
    side: u32,
    angle: i32,
) -> Option<PathBuf> {
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (art, seed, side, angle, 2u8).hash(&mut h);
        h.finish()
    };
    let path = dir.join(format!("turned-{key:016x}.png"));
    let mut sets = TURNING.lock().ok()?;
    if sets.1.contains(&path) {
        return Some(path);
    }
    if path.exists() {
        sets.1.insert(path.clone());
        return Some(path);
    }
    if sets.0.insert(path.clone()) {
        let (art, seed, dir) = (art.map(str::to_string), seed.to_string(), dir.to_path_buf());
        let out = path.clone();
        std::thread::spawn(move || {
            let _ = std::fs::create_dir_all(&dir);
            let made = turn(art.as_deref(), &seed, side, angle as f32)
                .and_then(|img| img.save(&out).ok());
            if let Ok(mut sets) = TURNING.lock() {
                sets.0.remove(&out);
                if made.is_some() {
                    sets.1.insert(out);
                }
            }
        });
    }
    None
}

/// A made-up cover for a song with no picture: two colours from its name, a soft ring.
fn made_up_cover(seed: &str, side: u32) -> image::RgbaImage {
    let h = seed
        .bytes()
        .fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    let hue = |shift: u32| ((h >> shift) % 360) as f32 / 360.;
    let to_rgb = |c: Hsla| {
        let c = c.to_rgb();
        [c.r * 255., c.g * 255., c.b * 255.]
    };
    let a = to_rgb(hsla(hue(0), 0.45, 0.42, 1.));
    let b = to_rgb(hsla(hue(9), 0.5, 0.2, 1.));
    image::RgbaImage::from_fn(side, side, |x, y| {
        let (u, v) = (x as f32 / side as f32, y as f32 / side as f32);
        let t = ((u + v) / 2.).clamp(0., 1.);
        let r = ((u - 0.62).powi(2) + (v - 0.4).powi(2)).sqrt();
        let ring = (1. - ((r - 0.26).abs() / 0.05)).clamp(0., 1.) * 0.18;
        let px = |i: usize| ((a[i] * (1. - t) + b[i] * t) * (1. - ring) + 255. * ring) as u8;
        image::Rgba([px(0), px(1), px(2), 255])
    })
}

/// Turn a cover by `angle` degrees about its middle, with round corners (12 of 96) and the
/// drawing's shadow (down 14, soft 26, 6 in from the edge, 60% black), all antialiased.
fn turn(art: Option<&str>, seed: &str, side: u32, angle: f32) -> Option<image::RgbaImage> {
    let cover = art
        .and_then(|p| image::open(p).ok())
        .map(|img| {
            img.resize_to_fill(side, side, image::imageops::FilterType::Triangle)
                .to_rgba8()
        })
        .unwrap_or_else(|| made_up_cover(seed, side));
    let s = side as f32;
    let out = (s * TURN_ROOM).ceil() as u32;
    let mid = out as f32 / 2.;
    let (sin, cos) = (-angle.to_radians()).sin_cos();
    let unit = s / 96.;
    let radius = 12. * unit;
    let (drop, soft, inset) = (14. * unit, 13. * unit, 6. * unit);
    // Signed distance to a rounded square of half size `half` and corner `r`.
    let sdf = |x: f32, y: f32, half: f32, r: f32| {
        let qx = x.abs() - (half - r);
        let qy = y.abs() - (half - r);
        let outside = (qx.max(0.).powi(2) + qy.max(0.).powi(2)).sqrt();
        outside + qx.max(qy).min(0.) - r
    };
    let sample = |x: f32, y: f32| -> [f32; 4] {
        let (x, y) = (x.clamp(0., s - 1.), y.clamp(0., s - 1.));
        let (x0, y0) = (x.floor() as u32, y.floor() as u32);
        let (x1, y1) = ((x0 + 1).min(side - 1), (y0 + 1).min(side - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let p = |x, y| cover.get_pixel(x, y).0.map(|c| c as f32);
        let (a, b, c, d) = (p(x0, y0), p(x1, y0), p(x0, y1), p(x1, y1));
        std::array::from_fn(|i| {
            (a[i] * (1. - fx) + b[i] * fx) * (1. - fy) + (c[i] * (1. - fx) + d[i] * fx) * fy
        })
    };
    Some(image::RgbaImage::from_fn(out, out, |px_, py_| {
        let (dx, dy) = (px_ as f32 + 0.5 - mid, py_ as f32 + 0.5 - mid);
        // Into the cover's own frame.
        let local = |dx: f32, dy: f32| (dx * cos - dy * sin, dx * sin + dy * cos);
        let (lx, ly) = local(dx, dy);
        let cover_alpha = (0.5 - sdf(lx, ly, s / 2., radius)).clamp(0., 1.);
        let (sx, sy) = local(dx, dy - drop);
        let d = sdf(sx, sy, s / 2. - inset, radius);
        let shadow = 0.6 * (1. - smoothstep(-soft, soft, d));
        let c = if cover_alpha > 0. {
            sample(lx + s / 2. - 0.5, ly + s / 2. - 0.5)
        } else {
            [0.; 4]
        };
        // The cover over its shadow.
        let a = cover_alpha + shadow * (1. - cover_alpha);
        if a <= 0. {
            return image::Rgba([0, 0, 0, 0]);
        }
        let mix = |i: usize| (c[i] * cover_alpha / a).round().clamp(0., 255.) as u8;
        image::Rgba([mix(0), mix(1), mix(2), (a * 255.).round() as u8])
    }))
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

// The card's edge light.

/// A point `s` of the way round a rounded rectangle, from the top middle, clockwise.
fn round_rect_point(b: Bounds<Pixels>, r: f32, s: f32) -> Point<Pixels> {
    let (x, y, w, h) = (
        f32::from(b.origin.x),
        f32::from(b.origin.y),
        f32::from(b.size.width),
        f32::from(b.size.height),
    );
    let r = r.min(w / 2.).min(h / 2.);
    let (sw, sh) = (w - 2. * r, h - 2. * r);
    let arc = std::f32::consts::FRAC_PI_2 * r;
    let total = 2. * sw + 2. * sh + 4. * arc;
    let mut d = s.rem_euclid(1.) * total;
    let corner = |cx: f32, cy: f32, from: f32, d: f32| {
        let a = from + d / r.max(0.001);
        point(px(cx + r * a.cos()), px(cy + r * a.sin()))
    };
    use std::f32::consts::{FRAC_PI_2, PI};
    // Top, right half.
    if d < sw / 2. {
        return point(px(x + w / 2. + d), px(y));
    }
    d -= sw / 2.;
    if d < arc {
        return corner(x + w - r, y + r, -FRAC_PI_2, d);
    }
    d -= arc;
    if d < sh {
        return point(px(x + w), px(y + r + d));
    }
    d -= sh;
    if d < arc {
        return corner(x + w - r, y + h - r, 0., d);
    }
    d -= arc;
    if d < sw {
        return point(px(x + w - r - d), px(y + h));
    }
    d -= sw;
    if d < arc {
        return corner(x + r, y + h - r, FRAC_PI_2, d);
    }
    d -= arc;
    if d < sh {
        return point(px(x), px(y + h - r - d));
    }
    d -= sh;
    if d < arc {
        return corner(x + r, y + r, PI, d);
    }
    d -= arc;
    point(px(x + r + d), px(y))
}

/// The light that runs once round the card's edge, at `progress` (0 to 1, linear): a band a
/// quarter of the way round, amber at its tail, near white just behind its head, fading out
/// over the last 15%.
pub fn paint_edge_light(bounds: Bounds<Pixels>, radius: f32, progress: f32, window: &mut Window) {
    if !(0. ..1.).contains(&progress) {
        return;
    }
    let fade = if progress > 0.85 {
        1. - (progress - 0.85) / 0.15
    } else {
        1.
    };
    let inset = bounds.inset(px(0.75));
    let band = 0.24;
    const STEPS: usize = 40;
    let (amber, white) = (hex(AMBER), hex(0xfff6e4));
    for i in 0..STEPS {
        let u0 = i as f32 / STEPS as f32;
        let u1 = (i + 1) as f32 / STEPS as f32;
        let u = (u0 + u1) / 2.;
        // The drawing's conic stops, from the band's tail (u = 0) to its head (u = 1).
        let (color, alpha) = if u < 0.5 {
            (amber, u / 0.5)
        } else if u < 0.708 {
            (super::motion::mix(amber, white, (u - 0.5) / 0.208), 1.)
        } else {
            (white, 1. - (u - 0.708) / 0.292)
        };
        let alpha = alpha * fade;
        if alpha <= 0.01 {
            continue;
        }
        let mut path = PathBuilder::stroke(px(1.5));
        let a = progress - band + u0 * band;
        let b = progress - band + u1 * band;
        path.move_to(round_rect_point(inset, radius - 0.75, a));
        for k in 1..=3 {
            let s = a + (b - a) * k as f32 / 3.;
            path.line_to(round_rect_point(inset, radius - 0.75, s));
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, color.opacity(alpha));
        }
    }
}

// Confetti.

#[derive(Clone)]
pub struct Piece {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    turn: f32,
    spin: f32,
    w: f32,
    h: f32,
    color: Hsla,
}

#[derive(Clone)]
/// The burst from behind the share card's top edge as it lands: 80 pieces, gravity and air,
/// fading out over 2.6 s. Positions in the drawing's units (282 wide), moved by time, not by
/// frames.
pub struct Confetti {
    pieces: Vec<Piece>,
    /// Milliseconds since the burst.
    pub age: f32,
}

pub const CONFETTI_MS: f32 = 2600.;

impl Confetti {
    pub fn new(width: f32, top: f32, seed: u64) -> Self {
        let mut s = seed | 1;
        let mut r = move || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s % 10_000) as f32 / 10_000.
        };
        let colors = [AMBER, PAPER, 0x2a8c88, 0xc4512f];
        let pieces = (0..80)
            .map(|i| {
                let a = -std::f32::consts::FRAC_PI_2 + (r() - 0.5) * 1.6;
                let speed = 6. + r() * 7.;
                Piece {
                    x: 40. + r() * (width - 80.),
                    y: top,
                    vx: a.cos() * speed,
                    vy: a.sin() * speed,
                    turn: r() * 6.,
                    spin: (r() - 0.5) * 0.4,
                    w: 4. + r() * 4.,
                    h: 6. + r() * 6.,
                    color: hex(colors[i % 4]),
                }
            })
            .collect();
        Self { pieces, age: 0. }
    }

    pub fn done(&self) -> bool {
        self.age >= CONFETTI_MS
    }

    /// Move on by `ms`.
    pub fn step(&mut self, ms: f32) {
        let s = (ms / 16.667).min(3.);
        self.age += ms;
        for p in &mut self.pieces {
            p.vy += 0.22 * s;
            p.vx *= 0.985f32.powf(s);
            p.x += p.vx * s;
            p.y += p.vy * s;
            p.turn += p.spin * s;
        }
    }

    /// Paint at `origin`, `k` px per drawing unit.
    pub fn paint(&self, origin: Point<Pixels>, k: f32, window: &mut Window) {
        let alpha = (1. - self.age / CONFETTI_MS).max(0.);
        if alpha <= 0. {
            return;
        }
        for p in &self.pieces {
            let (sin, cos) = p.turn.sin_cos();
            let (hw, hh) = (p.w / 2., p.h * (p.turn * 2.).cos().abs() / 2.);
            let corner = |x: f32, y: f32| {
                point(
                    origin.x + px((p.x + x * cos - y * sin) * k),
                    origin.y + px((p.y + x * sin + y * cos) * k),
                )
            };
            let mut path = PathBuilder::fill();
            path.move_to(corner(-hw, -hh));
            path.line_to(corner(hw, -hh));
            path.line_to(corner(hw, hh));
            path.line_to(corner(-hw, hh));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, p.color.opacity(alpha));
            }
        }
    }
}

// The genre bubbles.

pub struct Bubble {
    pub name: String,
    /// Whole percent of the year's listening.
    pub percent: u32,
    pub r: f32,
    pub x: f32,
    pub y: f32,
    vx: f32,
    vy: f32,
    pub color: Hsla,
    /// Drawn this much bigger (1.08 while held).
    pub grow: f32,
}

/// One bubble per genre, sized by share, pulled to the middle and pushing each other apart;
/// the drawing's physics, in its units (282 by 602), moved by time so 60 and 120 Hz match.
pub struct Bubbles {
    pub list: Vec<Bubble>,
    pub held: Option<usize>,
    grab: (f32, f32),
    /// Pointer samples while held: (x, y, ms).
    samples: Vec<(f32, f32, f32)>,
    width: f32,
    height: f32,
}

const TINTS: [u32; 6] = [AMBER, PAPER, 0x9fc6e8, 0xe49ab3, 0xb9d8b0, 0xf0c89a];

impl Bubbles {
    pub fn new(genres: &[(String, f32)], width: f32, height: f32, settled: bool) -> Self {
        let most = genres.iter().map(|g| g.1).fold(0., f32::max).max(1e-6);
        let list = genres
            .iter()
            .enumerate()
            .map(|(i, (name, share))| Bubble {
                name: name.clone(),
                percent: (share * 100.).round() as u32,
                r: 22. + (width * 0.26 - 22.) * (share / most).sqrt(),
                x: width / 2. + if i % 2 == 1 { 40. } else { -40. },
                y: if settled {
                    height * 0.58
                } else {
                    height + 60. + i as f32 * 50.
                },
                vx: 0.,
                vy: if settled { 0. } else { -6. },
                color: hex(TINTS[i % TINTS.len()]),
                grow: 1.,
            })
            .collect();
        let mut bubbles = Self {
            list,
            held: None,
            grab: (0., 0.),
            samples: vec![],
            width,
            height,
        };
        if settled {
            for _ in 0..300 {
                bubbles.step(16.667);
            }
        }
        bubbles
    }

    /// The bubble under a press at (x, y), with 8 units to spare.
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        self.list
            .iter()
            .position(|b| ((b.x - x).powi(2) + (b.y - y).powi(2)).sqrt() < b.r + 8.)
    }

    pub fn grab(&mut self, i: usize, x: f32, y: f32, now: f32) {
        let b = &self.list[i];
        self.grab = (b.x - x, b.y - y);
        self.held = Some(i);
        self.samples = vec![(x, y, now)];
    }

    pub fn drag(&mut self, x: f32, y: f32, now: f32) {
        let Some(i) = self.held else { return };
        let b = &mut self.list[i];
        b.x = x + self.grab.0;
        b.y = y + self.grab.1;
        self.samples.push((x, y, now));
        if self.samples.len() > 8 {
            self.samples.remove(0);
        }
    }

    /// Let go: thrown at the pointer's speed over the last 80 ms (none if it rested over
    /// 50 ms), at most 2.4 units per ms.
    pub fn throw(&mut self, now: f32) {
        let Some(i) = self.held.take() else { return };
        let recent: Vec<_> = self
            .samples
            .iter()
            .filter(|s| now - s.2 < 80.)
            .cloned()
            .collect();
        let rested = self.samples.last().is_none_or(|s| now - s.2 >= 50.);
        let (mut vx, mut vy) = (0., 0.);
        if recent.len() > 1 && !rested {
            let (a, b) = (recent[0], recent[recent.len() - 1]);
            let dt = (b.2 - a.2).max(1.);
            vx = (b.0 - a.0) / dt;
            vy = (b.1 - a.1) / dt;
        }
        let speed = (vx * vx + vy * vy).sqrt();
        let k = if speed > 2.4 { 2.4 / speed } else { 1. };
        self.list[i].vx = vx * k * 16.67;
        self.list[i].vy = vy * k * 16.67;
        self.samples.clear();
    }

    /// Move on by `ms`; `moving`: false keeps all but the held bubble still.
    pub fn step(&mut self, ms: f32) {
        let s = (ms / 16.667).min(3.);
        let (w, h) = (self.width, self.height);
        let (top, bottom) = (150., h - 70.);
        for (i, b) in self.list.iter_mut().enumerate() {
            let target = if self.held == Some(i) { 1.08 } else { 1. };
            b.grow += (target - b.grow) * (0.25 * s).min(1.);
            if self.held == Some(i) {
                continue;
            }
            b.vx += (w / 2. - b.x) * 0.0016 * s;
            b.vy += (h * 0.58 - b.y) * 0.0016 * s;
            let f = 0.965f32.powf(s);
            b.vx *= f;
            b.vy *= f;
            b.x += b.vx * s;
            b.y += b.vy * s;
            if b.x < b.r {
                b.x = b.r;
                b.vx *= -0.6;
            }
            if b.x > w - b.r {
                b.x = w - b.r;
                b.vx *= -0.6;
            }
            if b.y < top + b.r {
                b.y = top + b.r;
                b.vy *= -0.6;
            }
            if b.y > bottom - b.r && b.vy > 0. && b.y < h + 20. {
                b.y = bottom - b.r;
                b.vy *= -0.6;
            }
        }
        for i in 0..self.list.len() {
            for j in i + 1..self.list.len() {
                let (dx, dy) = (
                    self.list[j].x - self.list[i].x,
                    self.list[j].y - self.list[i].y,
                );
                let d = (dx * dx + dy * dy).sqrt().max(1.);
                let overlap = self.list[i].r + self.list[j].r + 3. - d;
                if overlap > 0. {
                    let (nx, ny) = (dx / d, dy / d);
                    let ka = if self.held == Some(i) {
                        0.
                    } else if self.held == Some(j) {
                        1.
                    } else {
                        0.5
                    };
                    let kb = 1. - ka;
                    self.list[i].x -= nx * overlap * ka;
                    self.list[i].y -= ny * overlap * ka;
                    self.list[j].x += nx * overlap * kb;
                    self.list[j].y += ny * overlap * kb;
                }
            }
        }
        // Pushed apart, they still stay within the side walls.
        for (i, b) in self.list.iter_mut().enumerate() {
            if self.held != Some(i) {
                b.x = b.x.clamp(b.r.min(w / 2.), (w - b.r).max(w / 2.));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Curve, OUT, spread};

    #[test]
    fn curves_start_and_end_in_place() {
        for c in [OUT, Curve(0.32, 0.72, 0., 1.), Curve(0.34, 1.3, 0.64, 1.)] {
            assert!(c.at(0.).abs() < 1e-4);
            assert!((c.at(1.) - 1.).abs() < 1e-4);
        }
        // A strong ease-out is most of the way there at a third of the time.
        assert!(OUT.at(0.33) > 0.8);
        // The spring overshoots.
        assert!(Curve(0.34, 1.3, 0.64, 1.).at(0.6) > 1.);
    }

    #[test]
    fn delays_come_closer_together() {
        assert_eq!(spread(0, 4, 270.), 0.);
        assert_eq!(spread(3, 4, 270.), 270.);
        assert!(spread(1, 4, 270.) - spread(0, 4, 270.) > spread(3, 4, 270.) - spread(2, 4, 270.));
    }
}
