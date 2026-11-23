//! What is known of where a song's places are in its music video, by part (DESIGN part 20).
//!
//! One number for a pair is not enough: a video can have a scene in its middle that the song
//! does not have, so its place is the song's plus 0 s before the scene and plus 20 s after it.
//! Each check by sound at a switch finds the shift at THAT place, for the seconds it heard; the
//! map keeps those as parts (from, to, shift) in the SONG's time, the same on both versions,
//! and grows as more switches find more. A part a later check finds wrong is cut away.
//!
//! Who reads it: the switch (its first guesses, to be checked by sound again at every switch;
//! the map's place only when the check cannot decide and a part covers this place) and the
//! lyrics (the song's lines on the video, part by part).
use crate::model::{CatalogueIds, ShiftPart};

/// Two shifts closer than this are the same.
const SAME: f64 = 0.1;
/// Parts kept for a pair, at most.
const MOST: usize = 32;
/// Guesses closer than this are one search (a search looks 15 s either way).
const ONE_SEARCH: f64 = 10.;
/// A part found by sound also covers the seconds just round it, for a switch that cannot be
/// checked (too little heard just after a switch: back at once lands where it was).
const BEFORE: f64 = 2.;
const AFTER: f64 = 10.;

/// For a switch at `at` seconds of the heard version (a video when `heard_is_video`): the
/// shifts to check (the other's place = the heard's + this), the best first, and the one of a
/// part found by sound that covers this place, if any. From `ids`, the heard version's.
pub fn guesses(ids: &CatalogueIds, heard_is_video: bool, at: f64) -> (Vec<f64>, Option<f64>) {
    // A part in the heard version's direction: (its song range, the heard → other shift).
    let heard_shift = |part: &ShiftPart| {
        if heard_is_video {
            -part.shift
        } else {
            part.shift
        }
    };
    let song_at = |part: &ShiftPart| {
        if heard_is_video { at - part.shift } else { at }
    };
    let here = ids
        .shift_parts
        .iter()
        .find(|p| (p.from - BEFORE..=p.to + AFTER).contains(&song_at(p)))
        .map(heard_shift);
    let mut by_distance: Vec<(f64, f64)> = ids
        .shift_parts
        .iter()
        .map(|p| {
            let place = song_at(p);
            let distance = (p.from - place).max(place - p.to).max(0.);
            (distance, heard_shift(p))
        })
        .collect();
    by_distance.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<f64> = vec![];
    for shift in here
        .into_iter()
        .chain(by_distance.into_iter().map(|(_, s)| s))
        // The pair's last found shift (data kept before the map: its range is not known).
        .chain(ids.other_shift)
    {
        if !out.iter().any(|o| (o - shift).abs() < ONE_SEARCH) {
            out.push(shift);
        }
    }
    (out, here)
}

/// A check by sound found `shift` (the other's place = the heard's + this) for what was heard
/// from `from` to `to` seconds of the heard version (a video when `heard_is_video`): the map
/// learns it. Parts that say otherwise for those seconds are cut away; a part with the same
/// shift grows to cover them when no other part lies between.
pub fn note(parts: &mut Vec<ShiftPart>, heard_is_video: bool, from: f64, to: f64, shift: f64) {
    let (from, to, shift) = if heard_is_video {
        (from + shift, to + shift, -shift)
    } else {
        (from, to, shift)
    };
    let (from, to) = (from.min(to), from.max(to));
    // Cut what says otherwise.
    let mut kept = vec![];
    for part in parts.drain(..) {
        if (part.shift - shift).abs() <= SAME || part.to < from || part.from > to {
            kept.push(part);
            continue;
        }
        if part.from < from {
            kept.push(ShiftPart { to: from, ..part });
        }
        if part.to > to {
            kept.push(ShiftPart { from: to, ..part });
        }
    }
    kept.sort_by(|a, b| a.from.total_cmp(&b.from));
    // Grow the nearest same-shift part on each side when nothing lies between.
    let mut new = ShiftPart { from, to, shift };
    let left = kept
        .iter()
        .rposition(|p| p.from <= from)
        .filter(|&i| (kept[i].shift - shift).abs() <= SAME);
    let right = kept
        .iter()
        .position(|p| p.from > from)
        .filter(|&i| (kept[i].shift - shift).abs() <= SAME);
    if let Some(i) = right {
        new.to = new.to.max(kept[i].to);
        kept.remove(i);
    }
    if let Some(i) = left {
        new.from = new.from.min(kept[i].from);
        new.to = new.to.max(kept[i].to);
        kept.remove(i);
    }
    kept.push(new);
    kept.sort_by(|a, b| a.from.total_cmp(&b.from));
    // The newest is kept; the farthest from it go first.
    while kept.len() > MOST {
        let far = kept
            .iter()
            .enumerate()
            .max_by(|a, b| {
                let d = |p: &ShiftPart| (p.from - new.from).abs();
                d(a.1).total_cmp(&d(b.1))
            })
            .map(|(i, _)| i)
            .unwrap();
        kept.remove(far);
    }
    *parts = kept;
}

/// On a video at `video_at` seconds: the seconds to add to get its song's place, from the part
/// that covers it (`None` when none does).
pub fn song_shift_at(parts: &[ShiftPart], video_at: f64) -> Option<f64> {
    parts
        .iter()
        .find(|p| (p.from..=p.to).contains(&(video_at - p.shift)))
        .map(|p| -p.shift)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(parts: &[(f64, f64, f64)], last: Option<f64>) -> CatalogueIds {
        CatalogueIds {
            shift_parts: parts
                .iter()
                .map(|&(from, to, shift)| ShiftPart { from, to, shift })
                .collect(),
            other_shift: last,
            ..Default::default()
        }
    }

    /// A scene of 20 s in the video's middle: the part that covers the place comes first, from
    /// either side; the kept old shift is only a guess after them.
    #[test]
    fn the_part_that_covers_the_place_comes_first() {
        let map = ids(&[(10., 60., 0.), (90., 150., 20.)], None);
        assert_eq!(guesses(&map, false, 30.), (vec![0., 20.], Some(0.)));
        assert_eq!(guesses(&map, false, 120.), (vec![20., 0.], Some(20.)));
        // Between the parts (the scene is somewhere there): nothing covers; the nearest first.
        assert_eq!(guesses(&map, false, 80.), (vec![20., 0.], None));
        // On the video at 130 s: the song's 110 s, the part +20 (the song is the video - 20).
        assert_eq!(guesses(&map, true, 130.), (vec![-20., 0.], Some(-20.)));
        // Old data: the one kept shift, its range not known.
        assert_eq!(guesses(&ids(&[], Some(17.)), false, 7.), (vec![17.], None));
        assert_eq!(song_shift_at(&map.shift_parts, 130.), Some(-20.));
        assert_eq!(song_shift_at(&map.shift_parts, 30.), Some(0.));
        assert_eq!(song_shift_at(&map.shift_parts, 75.), None);
    }

    /// Checks grow a part; one that says otherwise cuts the old one (the bad kept shift goes).
    #[test]
    fn checks_grow_and_cut_parts() {
        let mut parts = vec![];
        note(&mut parts, false, 132., 140., 20.);
        note(&mut parts, false, 100., 108., 20.05);
        assert_eq!(parts.len(), 1, "{parts:?}");
        assert_eq!((parts[0].from, parts[0].to), (100., 140.));
        // From the video at 18..26 (the song's 18..26, shift 0): a part of its own.
        note(&mut parts, true, 18., 26., 0.);
        assert_eq!(parts.len(), 2, "{parts:?}");
        // A check that finds 0 inside the +20 part: the +20 part is cut round it.
        note(&mut parts, false, 110., 118., 0.);
        let twenty: Vec<_> = parts
            .iter()
            .filter(|p| (p.shift - 20.).abs() < 0.1)
            .collect();
        assert_eq!(twenty.len(), 2, "{parts:?}");
        assert!(twenty.iter().all(|p| p.to <= 110. || p.from >= 118.));
    }
}
