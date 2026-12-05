//! The year story's share picture: 1080 x 1920, drawn as SVG and rendered with resvg in
//! Needle's own fonts, so every app shares the same picture. Letters those fonts lack (Japanese,
//! Korean, Chinese, and so on) come from the system's fonts. The layout is
//! the drawing's "picture you share" (design/year-story.html, `.pic`, 230 px wide) times 4.7.
use super::YearStory;
use anyhow::{Context as _, Result};
use base64::Engine as _;
use std::{
    fmt::Write as _,
    path::Path,
    sync::{Arc, OnceLock},
};

pub const WIDTH: u32 = 1080;
pub const HEIGHT: u32 = 1920;

const DISPLAY: &[u8] = include_bytes!("../../../../assets/fonts/BricolageGrotesque-800.ttf");
const TEXT: &[u8] = include_bytes!("../../../../assets/fonts/Inter-600.ttf");
const DISPLAY_FAMILY: &str = "Bricolage Grotesque";
const TEXT_FAMILY: &str = "Inter";

const INK: &str = "#0f0d0c";
const PAPER: &str = "#f3f1ee";
const AMBER: &str = "#e2b46c";

/// Left and right edge of the text.
const SIDE: f32 = 75.;
/// The widest a Top artist / Top song / Sound line may be (the drawing keeps room for the
/// genre shape at the right).
const LINE_WIDTH: f32 = WIDTH as f32 - 2. * SIDE - 263.;

/// The share picture as PNG bytes.
pub fn picture_png(story: &YearStory) -> Result<Vec<u8>> {
    let svg = svg(story);
    let options = usvg::Options {
        fontdb: font_database(),
        font_family: TEXT_FAMILY.into(),
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(&svg, &options).context("Drawing the picture")?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(WIDTH, HEIGHT).context("No room to draw")?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::default(),
        &mut pixmap.as_mut(),
    );
    // The background is opaque, so the premultiplied pixels are the plain ones.
    let mut png = vec![];
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut png),
        pixmap.data(),
        WIDTH,
        HEIGHT,
        image::ExtendedColorType::Rgba8,
    )
    .context("Saving the picture")?;
    Ok(png)
}

/// Text made safe inside SVG, without control characters.
fn escape(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// How wide `text` is in `font` at `size` px, with `spacing` px between letters. A letter the
/// font lacks counts as 0.6 em, or 1 em for East Asian letters.
fn text_width(font: &[u8], text: &str, size: f32, spacing: f32) -> f32 {
    let Ok(face) = ttf_parser::Face::parse(font, 0) else {
        return text
            .chars()
            .map(|c| if wide(c) { size } else { size * 0.6 })
            .sum();
    };
    let em = face.units_per_em() as f32;
    text.chars()
        .map(|c| {
            face.glyph_index(c)
                .and_then(|g| face.glyph_hor_advance(g))
                .map_or(if wide(c) { size } else { size * 0.6 }, |a| {
                    a as f32 / em * size
                })
                + spacing
        })
        .sum()
}

/// Needle's two fonts first, then the system's fonts for the letters they lack (usvg falls back
/// letter by letter). Loaded once: reading the system's font list takes a moment.
fn font_database() -> Arc<usvg::fontdb::Database> {
    static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            let mut fonts = usvg::fontdb::Database::new();
            fonts.load_font_data(DISPLAY.to_vec());
            fonts.load_font_data(TEXT.to_vec());
            #[cfg(target_os = "android")]
            fonts.load_fonts_dir("/system/fonts");
            #[cfg(target_os = "ios")]
            fonts.load_fonts_dir("/System/Library/Fonts");
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            fonts.load_system_fonts();
            Arc::new(fonts)
        })
        .clone()
}

/// East Asian letters are about 1 em wide, wider than the 0.6 em guess for other letters.
fn wide(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x11FF | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x20000..=0x3FFFF)
}

/// `text` cut to fit `width`, ending with an ellipsis when cut.
fn fit(font: &[u8], text: &str, size: f32, width: f32) -> String {
    let text = text.trim();
    if text_width(font, text, size, 0.) <= width {
        return text.to_string();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let cut: String = chars.iter().collect::<String>().trim_end().to_string();
        let candidate = format!("{cut}…");
        if text_width(font, &candidate, size, 0.) <= width {
            return candidate;
        }
    }
    "…".into()
}

/// 1284 → "1,284".
fn thousands(n: u64) -> String {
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

/// The big number and its words: "412" "hours of music", or minutes for under half an hour.
pub fn time_words(seconds: f64) -> (String, &'static str) {
    let hours = (seconds / 3600.).round() as u64;
    if hours >= 1 {
        let words = if hours == 1 {
            "hour of music"
        } else {
            "hours of music"
        };
        return (thousands(hours), words);
    }
    let minutes = ((seconds / 60.).round() as u64).max(u64::from(seconds > 0.));
    let words = if minutes == 1 {
        "minute of music"
    } else {
        "minutes of music"
    };
    (thousands(minutes), words)
}

fn hex(color: u32) -> String {
    format!("#{:06x}", color & 0xff_ffff)
}

/// A cover, cropped square to `size` px, as a JPEG data URI.
fn cover_uri(path: &str, size: u32) -> Option<String> {
    let image = image::ImageReader::open(Path::new(path))
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let square = image
        .resize_to_fill(size, size, image::imageops::FilterType::Triangle)
        .to_rgb8();
    let mut jpeg = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 88)
        .encode_image(&square)
        .ok()?;
    Some(format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(jpeg)
    ))
}

/// The Needle logo, the website's drawing (Logo.astro) without its plate, at `size` px.
fn logo(x: f32, y: f32, size: f32) -> String {
    let (cx, cy, r) = (236., 288., 150.);
    let (px, py, ex, ey) = (cx + 184., cy - 190., cx + 82., cy - 64.);
    let mut out = format!(
        r##"<g transform="translate({x} {y}) scale({})">
<circle cx="{cx}" cy="{cy}" r="{}" fill="url(#lg)"/>
<circle cx="{cx}" cy="{cy}" r="{r}" fill="url(#ld)"/>
"##,
        size / 512.,
        r * 1.45
    );
    for k in [0.86, 0.74, 0.62] {
        let _ = writeln!(
            out,
            r##"<circle cx="{cx}" cy="{cy}" r="{}" fill="none" stroke="#7a5020" stroke-opacity=".35" stroke-width="{}"/>"##,
            r * k,
            r * 0.02
        );
    }
    let _ = write!(
        out,
        r##"<circle cx="{cx}" cy="{cy}" r="{r}" fill="url(#ls)" opacity=".55"/>
<circle cx="{cx}" cy="{cy}" r="{r}" fill="none" stroke="#fff" stroke-opacity=".25" stroke-width="2"/>
<circle cx="{cx}" cy="{cy}" r="{}" fill="#1b1816"/>
<circle cx="{cx}" cy="{cy}" r="{}" fill="{AMBER}"/>
<g filter="url(#lsh)">
<line x1="{px}" y1="{py}" x2="{ex}" y2="{ey}" stroke="#f2e8d6" stroke-width="22" stroke-linecap="round"/>
<circle cx="{px}" cy="{py}" r="30" fill="#f2e8d6"/>
<circle cx="{px}" cy="{py}" r="12" fill="#1b1816"/>
</g>
</g>
"##,
        r * 0.36,
        r * 0.08
    );
    out
}

/// The genre shape: one corner per genre, out by its share (3 or more genres).
fn radar(story: &YearStory) -> String {
    let genres = &story.genres;
    if genres.len() < 3 {
        return String::new();
    }
    let most = genres
        .iter()
        .map(|g| g.share)
        .fold(0f32, f32::max)
        .max(1e-6);
    let point = |i: usize, r: f32| {
        let a =
            -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / genres.len() as f32;
        format!("{:.2},{:.2}", 26. + r * a.cos(), 26. + r * a.sin())
    };
    let ring: Vec<String> = (0..genres.len()).map(|i| point(i, 24.)).collect();
    let shape: Vec<String> = genres
        .iter()
        .enumerate()
        .map(|(i, g)| point(i, 6. + 20. * (g.share / most).clamp(0., 1.).sqrt()))
        .collect();
    let size = 244.;
    let (x, y) = (WIDTH as f32 - 66. - size, HEIGHT as f32 - 244. - size);
    format!(
        r##"<g transform="translate({x} {y}) scale({})">
<polygon points="{}" fill="none" stroke="{PAPER}" stroke-opacity=".25" stroke-width="1"/>
<polygon points="{}" fill="{AMBER}" fill-opacity=".4" stroke="{AMBER}" stroke-width="1.2" stroke-linejoin="round"/>
</g>
"##,
        size / 52.,
        ring.join(" "),
        shape.join(" ")
    )
}

/// The picture as SVG.
pub fn svg(story: &YearStory) -> String {
    let (w, h) = (WIDTH as f32, HEIGHT as f32);
    let palette = story
        .palettes
        .get(6)
        .copied()
        .unwrap_or(super::FALLBACK_PALETTES[6]);
    let mut s = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{HEIGHT}" viewBox="0 0 {WIDTH} {HEIGHT}">
<defs>
"##
    );
    for (i, c) in palette.iter().enumerate() {
        let _ = writeln!(
            s,
            r##"<radialGradient id="a{i}"><stop offset="0" stop-color="{0}"/><stop offset="1" stop-color="{0}" stop-opacity="0"/></radialGradient>"##,
            hex(*c)
        );
    }
    let wall_height = h * 0.46;
    let _ = write!(
        s,
        r##"<linearGradient id="wf" x1="0" y1="0" x2="0" y2="1"><stop offset=".55" stop-color="#fff"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></linearGradient>
<mask id="wm" maskUnits="userSpaceOnUse" x="0" y="0" width="{w}" height="{wall_height}"><rect width="{w}" height="{wall_height}" fill="url(#wf)"/></mask>
<filter id="grain" x="0" y="0" width="1" height="1"><feTurbulence type="fractalNoise" baseFrequency=".9" numOctaves="2" stitchTiles="stitch"/></filter>
<radialGradient id="ld" cx=".36" cy=".3" r=".85"><stop offset="0" stop-color="#f6d9a4"/><stop offset=".55" stop-color="{AMBER}"/><stop offset="1" stop-color="#ad7a3c"/></radialGradient>
<linearGradient id="ls" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".6"/><stop offset=".42" stop-color="#fff" stop-opacity="0"/></linearGradient>
<radialGradient id="lg" cx=".5" cy=".5" r=".5"><stop offset="0" stop-color="{AMBER}" stop-opacity=".5"/><stop offset="1" stop-color="{AMBER}" stop-opacity="0"/></radialGradient>
<filter id="lsh" x="-30%" y="-30%" width="160%" height="160%"><feDropShadow dx="0" dy="8" stdDeviation="10" flood-color="#000" flood-opacity=".35"/></filter>
</defs>
<rect width="{w}" height="{h}" fill="{INK}"/>
"##
    );

    // The aurora: three soft colours (the drawing's blobs, inside a box 40% bigger each side).
    let (bx, by, bw, bh) = (-0.4 * w, -0.4 * h, 1.8 * w, 1.8 * h);
    s.push_str(r#"<g opacity=".6">"#);
    for (i, (left, top, size)) in [(0., 0.05, 0.7), (0.4, 0.35, 0.65), (0.25, -0.1, 0.55)]
        .into_iter()
        .enumerate()
    {
        let (rx, ry) = (bw * size / 2., bh * size / 2.);
        let _ = write!(
            s,
            r##"<ellipse cx="{:.1}" cy="{:.1}" rx="{rx:.1}" ry="{ry:.1}" fill="url(#a{i})" opacity=".9"/>"##,
            bx + bw * left + rx,
            by + bh * top + ry,
        );
    }
    s.push_str("</g>\n");

    // The cover wall: one big cover and four small, fading down.
    let gap = 14.;
    let cell = (w - 2. * gap) / 3.;
    let step = cell + gap;
    let big = 2. * cell + gap;
    let places = [
        (0., 0., big),
        (2. * step, 0., cell),
        (2. * step, step, cell),
        (0., 2. * step, cell),
        (step, 2. * step, cell),
    ];
    let mut wall = String::new();
    for (path, (x, y, size)) in story.covers.iter().zip(places) {
        if let Some(uri) = cover_uri(path, size.round() as u32) {
            let _ = write!(
                wall,
                r#"<image x="{x:.1}" y="{y:.1}" width="{size:.1}" height="{size:.1}" preserveAspectRatio="xMidYMid slice" href="{uri}"/>"#
            );
        }
    }
    if !wall.is_empty() {
        let _ = writeln!(s, r#"<g mask="url(#wm)">{wall}</g>"#);
    }
    let _ = writeln!(
        s,
        r##"<rect width="{w}" height="{h}" filter="url(#grain)" opacity=".06"/>"##
    );

    // The year and the hours.
    let _ = writeln!(
        s,
        r##"<text x="{SIDE}" y="940" font-family="{DISPLAY_FAMILY}" font-weight="800" font-size="272" letter-spacing="-13.6" fill="{PAPER}">{}</text>"##,
        story.year
    );
    let (number, words) = time_words(story.seconds);
    let number_width = text_width(DISPLAY, &number, 103., 0.);
    let _ = writeln!(
        s,
        r##"<text x="{SIDE}" y="1105" font-family="{DISPLAY_FAMILY}" font-weight="800" font-size="103" fill="{AMBER}">{number}</text>
<text x="{:.1}" y="1105" font-family="{TEXT_FAMILY}" font-weight="600" font-size="56" fill="{PAPER}" fill-opacity=".75">{words}</text>"##,
        SIDE + number_width + 19.
    );

    // Top artist, Top song, Sound.
    let rows = [
        (
            "Top artist",
            story.top_artist.as_ref().map(|a| a.name.clone()),
        ),
        ("Top song", story.top_songs.first().map(|t| t.title.clone())),
        ("Sound", story.genres.first().map(|g| g.name.clone())),
    ];
    let mut top = 1191.;
    for (label, value) in rows {
        let Some(value) = value.filter(|v| !v.trim().is_empty()) else {
            continue;
        };
        let _ = writeln!(
            s,
            r##"<text x="{SIDE}" y="{:.0}" font-family="{TEXT_FAMILY}" font-weight="600" font-size="42" fill="{PAPER}" fill-opacity=".6">{label}</text>
<text x="{SIDE}" y="{:.0}" font-family="{DISPLAY_FAMILY}" font-weight="800" font-size="66" fill="{PAPER}">{}</text>"##,
            top + 40.,
            top + 111.,
            escape(&fit(DISPLAY, &value, 66., LINE_WIDTH))
        );
        top += 169.;
    }

    s.push_str(&radar(story));

    // The mark: the logo and "Needle".
    let size = 85.;
    let logo_top = h - 66. - size;
    s.push_str(&logo(SIDE, logo_top, size));
    let _ = writeln!(
        s,
        r##"<text x="{:.0}" y="{:.0}" font-family="{TEXT_FAMILY}" font-weight="600" font-size="52" fill="{PAPER}">Needle</text>"##,
        SIDE + size + 28.,
        logo_top + size / 2. + 19.
    );
    s.push_str("</svg>\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_names_end_with_an_ellipsis() {
        let name = "Orquesta Sinfónica Nacional de Radio y Televisión Española";
        let cut = fit(DISPLAY, name, 66., LINE_WIDTH);
        assert!(cut.ends_with('…'), "{cut}");
        assert!(text_width(DISPLAY, &cut, 66., 0.) <= LINE_WIDTH);
        assert_eq!(fit(DISPLAY, "Mara Quinn", 66., LINE_WIDTH), "Mara Quinn");
    }

    #[test]
    fn east_asian_names_are_cut_by_their_real_width() {
        // Bricolage has no Japanese letters; each counts as 1 em, so 20 of them at 66 px
        // (1320 px) cannot fit the line and get cut.
        let name = "地獄の業火に焼かれ続けた少年の物語と終わらない夜";
        let cut = fit(DISPLAY, name, 66., LINE_WIDTH);
        assert!(cut.ends_with('…'), "{cut}");
        assert!(text_width(DISPLAY, &cut, 66., 0.) <= LINE_WIDTH);
    }

    #[test]
    fn hours_read_as_in_the_drawing() {
        assert_eq!(time_words(412. * 3600.), ("412".into(), "hours of music"));
        assert_eq!(time_words(3600.), ("1".into(), "hour of music"));
        assert_eq!(
            time_words(1284. * 3600.),
            ("1,284".into(), "hours of music")
        );
        assert_eq!(time_words(20. * 60.), ("20".into(), "minutes of music"));
        assert_eq!(time_words(10.), ("1".into(), "minute of music"));
        assert_eq!(time_words(0.), ("0".into(), "minutes of music"));
    }

    #[test]
    fn our_fonts_load_by_their_names() {
        let mut fonts = usvg::fontdb::Database::new();
        fonts.load_font_data(DISPLAY.to_vec());
        fonts.load_font_data(TEXT.to_vec());
        for family in [DISPLAY_FAMILY, TEXT_FAMILY] {
            let query = usvg::fontdb::Query {
                families: &[usvg::fontdb::Family::Name(family)],
                weight: usvg::fontdb::Weight(if family == DISPLAY_FAMILY { 800 } else { 600 }),
                ..Default::default()
            };
            assert!(fonts.query(&query).is_some(), "{family}");
        }
    }
}
