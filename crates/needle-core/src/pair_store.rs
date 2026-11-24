//! A song and its music video are one fact, kept in one place and readable from both sides
//! (the tester: "When I switch to Video, the button to toggle back to cover art disappears").
//!
//! Each pair a source named, or a switch went across, is kept beside the library under both
//! ids: the song's (its video, the video's length) and the video's (its song, the song's
//! length). A song the source said has no video is kept too ("no video", with when and which
//! version of the plugin said it: the same rule as a library row's). A playing or next item
//! that does not carry its pair takes it from here, in this run and after a start of the app;
//! a pair kept is never asked of the source again.
use crate::database::Library;
use crate::model::Track;
use serde::{Deserialize, Serialize};

/// Entries kept (two for a pair); past it, the one unused longest goes first.
pub const KEPT: usize = 2000;
const INDEX: &str = "pairs";

/// One side of a pair: the other version's id (a song's service id, or a video's own id), its
/// length; or, for a song, "no video" as the source said it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Side {
    other: String,
    other_length: f64,
    no_video: bool,
    looked_up_at: i64,
    looked_up_by: String,
}

/// The key of a track's side: its source, whether it is a video, its id at the source.
fn key_of(track: &Track) -> Option<String> {
    let (source, id) = track.source()?;
    let video = crate::video::is_video(track);
    let own = if video {
        id.strip_prefix(crate::video::PREFIX)?.to_string()
    } else {
        id
    };
    Some(key(source, video, &own))
}

fn key(source: &str, video: bool, id: &str) -> String {
    format!(
        "pair:{source}:{}:{id}",
        if video { "video" } else { "song" }
    )
}

fn note_used(library: &Library, keys: &[String]) {
    let now = chrono::Utc::now().timestamp();
    let mut index: Vec<(String, i64)> = library.get_json(INDEX).ok().flatten().unwrap_or_default();
    index.retain(|(k, _)| !keys.contains(k));
    index.extend(keys.iter().map(|k| (k.clone(), now)));
    index.sort_by_key(|(_, used)| std::cmp::Reverse(*used));
    for (gone, _) in index.drain(KEPT.min(index.len())..) {
        let _ = library.delete_json(&gone);
    }
    let _ = library.set_json(INDEX, &index);
}

fn set(library: &Library, key: &str, side: &Side) -> bool {
    let known: Option<Side> = library.get_json(key).ok().flatten();
    if known.as_ref() == Some(side) {
        return false;
    }
    let _ = library.set_json(key, side);
    true
}

/// Keep the pair `track` carries (its ids as they are now), on both sides; or, for a song the
/// source said has no video, that answer.
pub fn keep(library: &Library, track: &Track) {
    let Some(ids) = track.catalogue.as_ref() else {
        return;
    };
    let Some((source, _)) = track.source() else {
        return;
    };
    let Some(own_key) = key_of(track) else {
        return;
    };
    let own_id = own_key.rsplit(':').next().unwrap_or_default().to_string();
    let video = crate::video::is_video(track);
    let other = if video { &ids.song_id } else { &ids.video_id };
    if other.is_empty() {
        // A song the source said has no video.
        if !video && ids.looked_up && ids.looked_up_at > 0 {
            let side = Side {
                no_video: true,
                looked_up_at: ids.looked_up_at,
                looked_up_by: ids.looked_up_by.clone(),
                ..Default::default()
            };
            if set(library, &own_key, &side) {
                note_used(library, &[own_key]);
            }
        }
        return;
    }
    let other_key = key(source, !video, other);
    let mine = Side {
        other: other.clone(),
        other_length: ids.other_length,
        ..Default::default()
    };
    let theirs = Side {
        other: own_id,
        other_length: track.duration,
        ..Default::default()
    };
    // The other side's own length is not known here: keep what it had.
    let theirs = match library.get_json::<Side>(&other_key).ok().flatten() {
        Some(known) if theirs.other_length <= 0. => Side {
            other_length: known.other_length,
            ..theirs
        },
        _ => theirs,
    };
    let changed = set(library, &own_key, &mine) | set(library, &other_key, &theirs);
    if changed {
        note_used(library, &[own_key, other_key]);
    }
}

/// Whether a source's track does not carry its pair (a video's song; a song's video, or the
/// source's answer that it has none).
pub fn lacks(track: &Track) -> bool {
    let video = crate::video::is_video(track);
    crate::catalogue::is_catalogue_track(track)
        && track.catalogue.as_ref().is_none_or(|ids| {
            if video {
                ids.song_id.is_empty()
            } else {
                ids.video_id.is_empty() && !ids.looked_up
            }
        })
}

/// A track that does not carry its pair: the one kept, put on it (a video's song, a song's
/// video or its "no video" answer). True when it took something.
pub fn fill(library: &Library, track: &mut Track) -> bool {
    if !lacks(track) {
        return false;
    }
    let video = crate::video::is_video(track);
    let Some(own_key) = key_of(track) else {
        return false;
    };
    let Some(side) = library.get_json::<Side>(&own_key).ok().flatten() else {
        return false;
    };
    let ids = track.catalogue.get_or_insert_with(Default::default);
    if side.no_video {
        ids.looked_up = true;
        ids.looked_up_at = side.looked_up_at;
        ids.looked_up_by = side.looked_up_by;
    } else if video {
        ids.song_id = side.other;
        if ids.other_length <= 0. {
            ids.other_length = side.other_length;
        }
    } else {
        ids.video_id = side.other;
        if ids.other_length <= 0. {
            ids.other_length = side.other_length;
        }
    }
    note_used(library, &[own_key]);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogue::{CatalogueSong, CatalogueVideo, ItemSource, SourceKind};

    fn source() -> ItemSource {
        ItemSource {
            id: "pair-store-test".into(),
            name: "Pretend Videos".into(),
            mark: None,
            kind: SourceKind::Catalogue,
        }
    }

    /// A pair kept from one side is read from the other; a video from a list that does not
    /// name its song gets it back; a song's "no video" answer is kept; the limit holds.
    #[test]
    fn a_pair_is_one_fact_read_from_both_sides() {
        crate::catalogue::describe_sources([source()]);
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("library")).unwrap();
        let song = crate::catalogue::song_track(&CatalogueSong {
            source: source(),
            id: "s1".into(),
            title: "THIS IS FOR".into(),
            artist: "TWICE".into(),
            duration: 180.,
            video_id: "v1".into(),
            video_duration: 200.,
            ..Default::default()
        });
        keep(&library, &song);
        // The video, as a search result gives it (no song named).
        let mut video = crate::catalogue::video_track(&CatalogueVideo {
            source: source(),
            id: "v1".into(),
            title: "TWICE 'THIS IS FOR' M/V".into(),
            duration: 200.,
            ..Default::default()
        });
        assert!(
            crate::video::other_version(&video).is_none(),
            "no way back yet"
        );
        assert!(fill(&library, &mut video));
        let back = crate::video::other_version(&video).expect("its song");
        assert_eq!(back.id, song.id);
        // The song, fresh from a list that does not name its video.
        let mut fresh = crate::catalogue::song_track(&CatalogueSong {
            source: source(),
            id: "s1".into(),
            title: "THIS IS FOR".into(),
            artist: "TWICE".into(),
            duration: 180.,
            ..Default::default()
        });
        assert!(fill(&library, &mut fresh));
        assert_eq!(fresh.catalogue.as_ref().unwrap().video_id, "v1");
        // "No video", kept with when and by which version.
        let mut lone = crate::catalogue::song_track(&CatalogueSong {
            source: source(),
            id: "s2".into(),
            title: "Heart Shaker".into(),
            artist: "TWICE".into(),
            duration: 190.,
            ..Default::default()
        });
        {
            let ids = lone.catalogue.get_or_insert_with(Default::default);
            ids.looked_up = true;
            ids.looked_up_at = 1_800_000_000;
            ids.looked_up_by = "0.6.9".into();
        }
        keep(&library, &lone);
        let mut again = crate::catalogue::song_track(&CatalogueSong {
            source: source(),
            id: "s2".into(),
            title: "Heart Shaker".into(),
            artist: "TWICE".into(),
            duration: 190.,
            ..Default::default()
        });
        assert!(fill(&library, &mut again));
        let ids = again.catalogue.unwrap();
        assert!(ids.looked_up && ids.looked_up_at == 1_800_000_000 && ids.looked_up_by == "0.6.9");
        // The limit.
        for n in 0..KEPT {
            let song = crate::catalogue::song_track(&CatalogueSong {
                source: source(),
                id: format!("m{n}"),
                title: "Many".into(),
                artist: "A".into(),
                duration: 100.,
                video_id: format!("mv{n}"),
                ..Default::default()
            });
            keep(&library, &song);
        }
        let index: Vec<(String, i64)> = library.get_json(INDEX).unwrap().unwrap();
        assert_eq!(index.len(), KEPT);
    }
}
