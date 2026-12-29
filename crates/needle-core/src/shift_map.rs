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
use crate::model::{CatalogueIds, ShiftPart, Track};
use serde::{Deserialize, Serialize};

/// Pairs whose map is kept beside the library (for a pair not in it: a source's video only in
/// the queue); past it, the pair unused longest goes first.
pub const KEPT_PAIRS: usize = 300;
/// The list of the kept pairs (their keys and when each was last used, Unix seconds).
const KEPT_INDEX: &str = "shift-maps";

/// A pair's map as kept: in the song's time; the video's place = the song's + `song_shift`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct KeptMap {
    song_length: f64,
    video_length: f64,
    song_shift: f64,
    parts: Vec<ShiftPart>,
}

/// The key a pair is kept under: its song's id (the same from the song and from its video).
fn pair_key(track: &Track) -> Option<String> {
    crate::video::other_version(track)?;
    Some(format!("shift-map:{}", crate::video::listen_key(track)))
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Note `key` as used now in the list of kept pairs; the unused longest go past the limit.
fn note_used(library: &crate::database::Library, key: &str) {
    let mut index: Vec<(String, i64)> = library
        .get_json(KEPT_INDEX)
        .ok()
        .flatten()
        .unwrap_or_default();
    index.retain(|(k, _)| k != key);
    index.push((key.to_string(), now()));
    index.sort_by_key(|(_, used)| std::cmp::Reverse(*used));
    for (gone, _) in index.drain(KEPT_PAIRS.min(index.len())..) {
        let _ = library.delete_json(&gone);
    }
    let _ = library.set_json(KEPT_INDEX, &index);
}

/// Keep the pair's map of `track` (as its ids hold it now: they were just written) beside the
/// library, for good (DESIGN part 20 rule 3). A shift thrown away is forgotten there too.
pub fn keep(library: &crate::database::Library, track: &Track) {
    let Some(key) = pair_key(track) else {
        return;
    };
    let video = crate::video::is_video(track);
    let Some(ids) = track.catalogue.as_ref() else {
        return;
    };
    let (Some(shift), Some((this, other))) = (ids.other_shift, ids.shift_lengths) else {
        let _ = library.delete_json(&key);
        return;
    };
    let kept = if video {
        KeptMap {
            song_length: other,
            video_length: this,
            song_shift: -shift,
            parts: ids.shift_parts.clone(),
        }
    } else {
        KeptMap {
            song_length: this,
            video_length: other,
            song_shift: shift,
            parts: ids.shift_parts.clone(),
        }
    };
    let known: Option<KeptMap> = library.get_json(&key).ok().flatten();
    if known.as_ref() == Some(&kept) {
        return;
    }
    let new = known.is_none();
    let _ = library.set_json(&key, &kept);
    if new {
        note_used(library, &key);
    }
}

/// A playing item with no map of its pair on it: the one kept beside the library, while the
/// two lengths are still those it was found for. True when it took one.
pub fn fill(library: &crate::database::Library, track: &mut Track) -> bool {
    let Some(ids) = updated(library, track) else {
        return false;
    };
    track.catalogue = Some(ids);
    true
}

/// Leave the session's shared allocation intact unless there is a new map.
pub(crate) fn fill_shared(
    library: &crate::database::Library,
    track: &mut crate::model::SharedTrack,
) -> bool {
    let Some(ids) = updated(library, track) else {
        return false;
    };
    track.catalogue = Some(ids);
    true
}

fn updated(library: &crate::database::Library, track: &Track) -> Option<CatalogueIds> {
    let key = pair_key(track)?;
    if track
        .catalogue
        .as_ref()
        .is_some_and(|ids| ids.shift_lengths.is_some() && !ids.shift_parts.is_empty())
    {
        return None;
    }
    let kept = library.get_json::<KeptMap>(&key).ok().flatten()?;
    let video = crate::video::is_video(track);
    let (this, other, shift) = if video {
        (kept.video_length, kept.song_length, -kept.song_shift)
    } else {
        (kept.song_length, kept.video_length, kept.song_shift)
    };
    if (this - track.duration).abs() > 0.5 {
        return None;
    }
    let mut ids = track.catalogue.clone().unwrap_or_default();
    ids.other_shift = Some(shift);
    ids.shift_lengths = Some((this, other));
    ids.shift_parts = kept.parts;
    if track.catalogue.as_ref() == Some(&ids) {
        return None;
    }
    note_used(library, &key);
    Some(ids)
}

/// Two shifts closer than this are the same.
const SAME: f64 = 0.1;
/// Parts kept for a pair, at most.
const MOST: usize = 32;
/// Guesses closer than this are one search (a search looks 15 s either way).
const ONE_SEARCH: f64 = 10.;
/// THE RULE for a switch that cannot be checked by sound: a part found by sound also covers the
/// [`BEFORE`] seconds before it and the [`AFTER`] seconds after it. Why: a switch starts a new
/// copy of what is heard, so just after a switch (and just after a seek) less than 6 s is heard
/// and no search can tell; the place is then most often just past the part the last switch
/// found. Without this, a quick switch back would jump by the whole shift (17 s in the owner's
/// song). A scene that starts in those 10 s is the price, and only when the search cannot tell.
const BEFORE: f64 = 2.;
const AFTER: f64 = 10.;
/// For the lyrics, a part covers [`LYRICS_AFTER`] seconds after the seconds it was found for:
/// the background check listens again every 3 s (`audio_lyrics`), so the next part comes before
/// that ends while what is heard still fits (with time for the check itself).
const LYRICS_AFTER: f64 = 6.;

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

/// The shift to use for a switch at `at` of the heard version when the check by sound cannot
/// decide (DESIGN part 21 rule 3): `guess` (the best guess), but never one that puts the other
/// version before what was heard. Between two parts where the heard version has a scene of its
/// own (the other's time stands still there), the other goes on where it goes on after that
/// scene: at most where the next part starts in its time.
pub fn unsure_shift(ids: &CatalogueIds, heard_is_video: bool, at: f64, guess: f64) -> f64 {
    // Each part in the heard version's time: its range, and the heard → other shift.
    let mut parts: Vec<(f64, f64, f64)> = ids
        .shift_parts
        .iter()
        .map(|p| {
            if heard_is_video {
                (p.from + p.shift, p.to + p.shift, -p.shift)
            } else {
                (p.from, p.to, p.shift)
            }
        })
        .collect();
    parts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let before = parts.iter().rev().find(|p| p.1 <= at);
    let after = parts.iter().find(|p| p.0 > at);
    match (before, after) {
        // The heard version has more there (its shift drops): a scene of its own.
        (Some(&(_, _, s_before)), Some(&(from_after, _, s_after))) if s_after < s_before - SAME => {
            (at + s_before).min(from_after + s_after) - at
        }
        _ => guess,
    }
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

/// The parts kept on a video for its pair while they still fit its real length.
fn parts_of(track: &Track) -> &[ShiftPart] {
    track
        .catalogue
        .as_ref()
        .filter(|ids| {
            ids.shift_lengths
                .is_some_and(|(this, _)| (this - track.duration).abs() <= 0.5)
        })
        .map_or(&[], |ids| ids.shift_parts.as_slice())
}

/// The lyrics' clock (DESIGN part 20) of a playing item at `position` seconds: the seconds to
/// ADD to `position` to get the time on the lyrics' clock (`PlaybackState::lyrics_shift`), and
/// whether that is known (`lyrics_timed`; false: the lyrics show with no lit line).
/// - A song, and a video with no song (it shows its own lyrics): 0, known.
/// - A video with a song: the shift of the part of the pair's map that covers this place (the
///   seconds it was found for, and [`LYRICS_AFTER`] after them). Two lengths within 2 s with no
///   part: 0, known (the same second).
/// - A place no part covers, once the pair has parts: still known (the owner: "slow and
///   buggy", a lit line that went off and on between checks): the shift of the part before
///   it (the last one known in play order), else of the part after it. Between two parts where
///   the video has more (a scene the song does not have), the song's time never runs past
///   where the next part starts: the lit line waits there.
/// - Not known: a pair with no part (nothing found or kept yet), and a place no part covers
///   after a seek (`sought`) until the next find there.
pub fn lyrics_clock(track: &Track, position: f64, sought: bool) -> (f64, bool) {
    let has_song = track
        .catalogue
        .as_ref()
        .is_some_and(|ids| !ids.song_id.is_empty());
    if !crate::video::is_video(track) || !has_song {
        return (0., true);
    }
    let parts = parts_of(track);
    if let Some(part) = parts
        .iter()
        .find(|p| (p.from - BEFORE..=p.to + LYRICS_AFTER).contains(&(position - p.shift)))
    {
        return (-part.shift, true);
    }
    let song_length = track.catalogue.as_ref().map_or(0., |ids| ids.other_length);
    if parts.is_empty()
        && song_length > 0.
        && crate::video::same_length(track.duration, song_length)
    {
        return (0., true);
    }
    if parts.is_empty() || sought {
        return (0., false);
    }
    // The parts before and after this place, by where they start on the video.
    let video_from = |p: &&ShiftPart| p.from + p.shift;
    let before = parts
        .iter()
        .filter(|p| video_from(p) <= position)
        .max_by(|a, b| video_from(a).total_cmp(&video_from(b)));
    let after = parts
        .iter()
        .filter(|p| video_from(p) > position)
        .min_by(|a, b| video_from(a).total_cmp(&video_from(b)));
    match (before, after) {
        // The video has more there: the song's time waits where the next part starts.
        (Some(b), Some(a)) if a.shift > b.shift + SAME => {
            ((position - b.shift).min(a.from) - position, true)
        }
        (Some(part), _) | (None, Some(part)) => (-part.shift, true),
        (None, None) => (0., false),
    }
}

/// `seek_lyrics`: the place of `track` for `seconds` of its lyrics' clock (DESIGN part 20 rule
/// 5: the line's time moved back by the shift). A part of the map that covers that time of the
/// song gives it; else the clock of now (`now`: `lyrics_clock` at the place of now) when it is
/// known; else the same second.
pub fn video_place(track: &Track, seconds: f64, now: (f64, bool)) -> f64 {
    if !crate::video::is_video(track) {
        return seconds;
    }
    if let Some(part) = parts_of(track)
        .iter()
        .find(|p| (p.from - BEFORE..=p.to + LYRICS_AFTER).contains(&seconds))
    {
        return seconds + part.shift;
    }
    match now {
        (shift, true) => seconds - shift,
        _ => seconds,
    }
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

    /// The lyrics' clock on a video with a 20 s scene (the song 150 s, its video 170 s).
    #[test]
    fn the_lyrics_clock_follows_the_parts() {
        let mut video = crate::catalogue::video_track(&crate::catalogue::CatalogueVideo {
            source: crate::catalogue::ItemSource {
                id: "shift-map-test".into(),
                name: "Pretend Videos".into(),
                mark: None,
                kind: crate::catalogue::SourceKind::Catalogue,
            },
            id: "v1".into(),
            title: "A song".into(),
            duration: 170.,
            song_id: "s1".into(),
            song_duration: 150.,
            ..Default::default()
        });
        let ids = video.catalogue.as_mut().unwrap();
        ids.shift_parts = [(10., 60., 0.), (90., 150., 20.)]
            .iter()
            .map(|&(from, to, shift)| ShiftPart { from, to, shift })
            .collect();
        ids.shift_lengths = Some((170., 150.));
        assert_eq!(lyrics_clock(&video, 30., false), (0., true));
        assert_eq!(
            lyrics_clock(&video, 65., false),
            (0., true),
            "6 s past the part"
        );
        // Between the parts (the scene is somewhere there): still timed; the song's time waits
        // at the next part's start (the song's 90 s).
        assert_eq!(lyrics_clock(&video, 70., false), (0., true));
        assert_eq!(lyrics_clock(&video, 107., false), (-17., true));
        // After a seek there (nothing known there): not timed until the next find.
        assert_eq!(lyrics_clock(&video, 70., true), (0., false));
        // After the scene: the song is the video - 20 s.
        assert_eq!(lyrics_clock(&video, 120., false), (-20., true));
        // Before every part: the first part's shift.
        assert_eq!(lyrics_clock(&video, 3., false), (0., true));
        // A tap on a line: its place in the video.
        assert_eq!(video_place(&video, 100., (0., false)), 120.);
        assert_eq!(video_place(&video, 30., (0., false)), 30.);
        // Past the last part: its shift (the last one known), never off.
        let mut first_only = video.clone();
        first_only
            .catalogue
            .as_mut()
            .unwrap()
            .shift_parts
            .truncate(1);
        assert_eq!(lyrics_clock(&first_only, 127., false), (0., true));
        // A video changed since (another length): the parts are not used.
        video.duration = 180.;
        assert_eq!(lyrics_clock(&video, 120., true), (0., false));
    }

    /// A scene of 20 s in the video at 40 s (the song is the video before it, the video - 20 s
    /// after it): a switch from inside it that cannot be checked puts the song where it goes
    /// on after the scene (40 s), never before; before the scene, the guess.
    #[test]
    fn in_a_scene_the_song_goes_on_after_it() {
        let map = ids(&[(0., 40., 0.), (40., 100., 20.)], None);
        assert_eq!(52. + unsure_shift(&map, true, 52., 0.), 40.);
        assert_eq!(52. + unsure_shift(&map, true, 52., -20.), 40.);
        assert_eq!(36. + unsure_shift(&map, true, 36., 0.), 36.);
        // From the song (it has no scene): the guess.
        assert_eq!(unsure_shift(&map, false, 30., 0.), 0.);
    }

    /// A pair's map is kept beside the library for good: a video only in the queue finds it
    /// again (also from its song); at most `KEPT_PAIRS` pairs, the unused longest go first.
    #[test]
    fn a_pairs_map_is_kept_beside_the_library() {
        let dir = tempfile::tempdir().unwrap();
        let library = crate::database::Library::open(dir.path().join("library")).unwrap();
        let source = crate::catalogue::ItemSource {
            id: "shift-map-kept-test".into(),
            name: "Pretend Videos".into(),
            mark: None,
            kind: crate::catalogue::SourceKind::Catalogue,
        };
        let video = |n: usize| {
            crate::catalogue::video_track(&crate::catalogue::CatalogueVideo {
                source: source.clone(),
                id: format!("v{n}"),
                title: "A song".into(),
                duration: 80.,
                song_id: format!("s{n}"),
                song_duration: 60.,
                ..Default::default()
            })
        };
        let mut learnt = video(0);
        let ids = learnt.catalogue.as_mut().unwrap();
        ids.other_shift = Some(-17.);
        ids.shift_lengths = Some((80., 60.));
        ids.shift_parts = vec![ShiftPart {
            from: 20.,
            to: 40.,
            shift: 17.,
        }];
        keep(&library, &learnt);
        // The same video, fresh from the source: it takes the map.
        let mut fresh = video(0);
        assert!(fill(&library, &mut fresh));
        assert_eq!(
            fresh.catalogue.as_ref().unwrap().shift_parts,
            learnt.catalogue.as_ref().unwrap().shift_parts
        );
        assert_eq!(fresh.catalogue.as_ref().unwrap().other_shift, Some(-17.));
        // Its song too, turned round.
        let mut song = crate::video::other_version(&video(0)).unwrap();
        song.duration = 60.;
        assert!(fill(&library, &mut song));
        assert_eq!(song.catalogue.as_ref().unwrap().other_shift, Some(17.));
        assert_eq!(
            song.catalogue.as_ref().unwrap().shift_lengths,
            Some((60., 80.))
        );
        // Another length (the video changed): not taken.
        let mut changed = video(0);
        changed.duration = 90.;
        assert!(!fill(&library, &mut changed));
        // The limit: the oldest go.
        for n in 1..=KEPT_PAIRS + 5 {
            let mut other = video(n);
            let ids = other.catalogue.as_mut().unwrap();
            ids.other_shift = Some(-2.);
            ids.shift_lengths = Some((80., 60.));
            ids.shift_parts = vec![ShiftPart {
                from: 0.,
                to: 8.,
                shift: 2.,
            }];
            keep(&library, &other);
        }
        let index: Vec<(String, i64)> = library.get_json(KEPT_INDEX).unwrap().unwrap();
        assert_eq!(index.len(), KEPT_PAIRS);
    }
}
