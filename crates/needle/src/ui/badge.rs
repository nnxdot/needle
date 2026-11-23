//! The quality badge (owner's point 16): "Hi-Res Lossless", "Lossless", or a lossy format's own
//! name ("AAC", "MP3", "Opus"), with Needle's own small mark (a small record) before a lossless
//! level. The hover shows the exact format as before ("FLAC 24/96", "AAC 256"). One component
//! for every place that shows a song's format: the bar, the big player, the list rows.
use super::widgets::{glyph, quality};
use gpui::{prelude::*, *};
use needle_core::model::Track;

/// The badge's level.
#[derive(Clone, Debug, PartialEq)]
pub enum Badge {
    HiRes,
    Lossless,
    Lossy(String),
}

impl Badge {
    /// The badge's words.
    pub fn label(&self) -> String {
        match self {
            Badge::HiRes => "Hi-Res Lossless".into(),
            Badge::Lossless => "Lossless".into(),
            Badge::Lossy(name) => name.clone(),
        }
    }
}

/// The badge's level for a song: a lossless format above 48 kHz is Hi-Res Lossless, up to
/// 48 kHz Lossless, anything else its format's name. None when the format is not known.
/// The core gives this level itself soon (branch `streaming-batch-c`): then this body becomes
/// one line, the core's value.
pub fn level(track: &Track) -> Option<Badge> {
    const LOSSLESS: [&str; 13] = [
        "FLAC", "ALAC", "WAV", "WAVE", "AIFF", "AIF", "APE", "WV", "WAVPACK", "DSF", "DFF", "DSD",
        "TTA",
    ];
    let format = track.format.trim();
    if format.is_empty() {
        return None;
    }
    Some(if LOSSLESS.contains(&format.to_uppercase().as_str()) {
        if track.sample_rate > 48_000 {
            Badge::HiRes
        } else {
            Badge::Lossless
        }
    } else {
        Badge::Lossy(format.to_string())
    })
}

/// The badge's content alone (the mark before a lossless level, then the words), `size` points
/// high, in `color`, for a holder that has its own hover text (the bar's signal chip). The
/// holder (a pill, a chip, a row's cell) is the caller's.
pub fn content(level: &Badge, size: f32, color: Hsla) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(size * 0.36))
        .text_size(px(size))
        .text_color(color)
        .when(!matches!(level, Badge::Lossy(_)), |el| {
            el.child(
                glyph("badge-lossless")
                    .size(px(size * 1.05))
                    .text_color(color),
            )
        })
        .child(div().whitespace_nowrap().child(level.label()))
}

/// The badge for a song, with its hover text (the exact format). `id` must be unique in its
/// window (for example `("row-badge", index)`). None when the song's format is not known.
// Called by the big player (helper A) and the list rows (helper D).
#[allow(dead_code)]
pub fn quality_badge(
    id: impl Into<ElementId>,
    track: &Track,
    size: f32,
    color: Hsla,
) -> Option<Stateful<Div>> {
    let level = level(track)?;
    let exact: SharedString = quality(track).into();
    Some(content(&level, size, color).id(id).tooltip(move |window, cx| {
        gpui_component::tooltip::Tooltip::new(exact.clone()).build(window, cx)
    }))
}

#[cfg(test)]
mod tests {
    use super::{Badge, level};
    use needle_core::model::Track;

    fn song(format: &str, rate: i64) -> Track {
        Track {
            format: format.into(),
            sample_rate: rate,
            ..Default::default()
        }
    }

    #[test]
    fn the_badge_follows_the_format_and_the_rate() {
        assert_eq!(level(&song("FLAC", 96_000)), Some(Badge::HiRes));
        assert_eq!(level(&song("ALAC", 48_000)), Some(Badge::Lossless));
        assert_eq!(level(&song("flac", 44_100)), Some(Badge::Lossless));
        assert_eq!(level(&song("AAC", 96_000)), Some(Badge::Lossy("AAC".into())));
        assert_eq!(level(&song("", 44_100)), None);
    }
}
