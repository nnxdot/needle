//! A whole folder into a playlist, with the same rules in every app: every library song in the
//! folder and its own folders, added in one playlist change ([`add_folder_to_playlist`]), or a
//! new playlist made from the folder, as it is now or following it ([`new_playlist_from_folder`]).
//!
//! The order: folder by folder, each folder where its first song comes in path order; inside a
//! folder, by disc and track number when every song there has a track number (an album folder),
//! else by file name.
use crate::{
    database::{Library, Saved},
    model::{Playlist, Track},
};
use anyhow::{Result, bail};

/// What adding a folder did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FolderAdded {
    /// Songs put at the playlist's end.
    pub added: usize,
    /// Songs of the folder that were in the playlist already (left where they are).
    pub already: usize,
    /// Songs of the folder whose files are missing (left out).
    pub missing: usize,
    /// Where the playlist was saved (see [`Saved`]); unchanged when nothing was added.
    pub saved: Saved,
}

/// The folder with its separator at the end (`/` for a path with `/` only, else `\`), so
/// `Music/A` never matches `Music/AB`.
pub fn with_separator(path: &str) -> String {
    let separator = if path.contains('/') && !path.contains('\\') {
        '/'
    } else {
        '\\'
    };
    format!("{}{separator}", path.trim_end_matches(['\\', '/']))
}

/// The rule for every song in a folder and its own folders, in path order (a smart playlist
/// that follows the folder keeps it).
pub fn folder_rule(path: &str) -> String {
    format!(
        "path starts with {} order by path",
        crate::query::quote(&with_separator(path))
    )
}

/// The folder's own name (its last part).
pub fn folder_name(path: &str) -> String {
    let path = path.trim_end_matches(['\\', '/']);
    path.rsplit(['\\', '/'])
        .next()
        .filter(|n| !n.is_empty())
        .unwrap_or(path)
        .to_string()
}

/// Every library song in a folder and its own folders, missing ones too, in the order a
/// folder is added (see the module notes).
pub fn folder_tracks(library: &Library, path: &str) -> Result<Vec<Track>> {
    if path.trim_end_matches(['\\', '/']).is_empty() {
        bail!("Choose a folder");
    }
    let found = library.search(&folder_rule(path))?;
    // Folder by folder, each where its first song is in path order.
    let parent = |t: &Track| {
        let p = t.path.as_str();
        p.rfind(['\\', '/']).map_or("", |i| &p[..i]).to_string()
    };
    let mut groups: Vec<(String, Vec<Track>)> = vec![];
    for track in found {
        let folder = parent(&track);
        match groups.iter_mut().find(|(f, _)| *f == folder) {
            Some((_, songs)) => songs.push(track),
            None => groups.push((folder, vec![track])),
        }
    }
    let mut out = vec![];
    for (_, mut songs) in groups {
        // An album folder (every song numbered): disc and track; else file name (path order).
        if songs.iter().all(|t| t.track_number > 0) {
            songs.sort_by(|a, b| {
                (a.disc, a.track_number)
                    .cmp(&(b.disc, b.track_number))
                    .then_with(|| a.path.cmp(&b.path))
            });
        }
        out.extend(songs);
    }
    Ok(out)
}

/// Add every library song of a folder and its own folders to a playlist, at its end, in one
/// change (one save; for a playlist on a music server, one sync). Songs in the playlist already
/// and songs whose files are missing are left out and counted. A smart playlist refuses; a
/// playlist on a service or a music server takes only that source's songs, so a folder's files
/// are refused there with a plain sentence. A library of 10,000 songs takes well under a
/// second: still, call it off the interface's thread.
pub fn add_folder_to_playlist(
    library: &Library,
    playlist_id: &str,
    path: &str,
) -> Result<FolderAdded> {
    let Some(mut playlist) = library.playlist_by_id(playlist_id)? else {
        bail!("That playlist is not there any more");
    };
    if playlist.query.is_some() {
        bail!("A smart playlist picks its own songs");
    }
    let tracks = folder_tracks(library, path)?;
    if tracks.is_empty() {
        bail!("This folder has no songs in your library");
    }
    let mut result = FolderAdded::default();
    let present: std::collections::HashSet<&String> = playlist.track_ids.iter().collect();
    let mut new = vec![];
    for track in &tracks {
        if track.missing {
            result.missing += 1;
        } else if present.contains(&track.id) {
            result.already += 1;
        } else {
            new.push(track.id.clone());
        }
    }
    result.added = new.len();
    if new.is_empty() {
        result.saved = Saved {
            id: playlist.id.clone(),
            ..Default::default()
        };
        return Ok(result);
    }
    // A playlist on a service or a music server holds only its own songs.
    crate::catalogue::may_add_to_playlist(library, &playlist, &new)?;
    playlist.track_ids.extend(new);
    playlist.updated_at = chrono::Utc::now().timestamp();
    result.saved = library.save_playlist_saved(&playlist)?;
    Ok(result)
}

/// A new playlist from a folder (`name`: the folder's own name when empty). `follow` false: a
/// playlist of the folder's songs now (missing ones left out). `follow` true: a smart playlist
/// with the folder's rule, so songs that come into the folder later join by themselves. Its
/// id. Call it off the interface's thread.
pub fn new_playlist_from_folder(
    library: &Library,
    path: &str,
    name: &str,
    follow: bool,
) -> Result<String> {
    let name = match name.trim() {
        "" => folder_name(path),
        given => given.to_string(),
    };
    let tracks = folder_tracks(library, path)?;
    if tracks.iter().all(|t| t.missing) {
        bail!("This folder has no songs in your library");
    }
    let playlist = Playlist {
        id: uuid::Uuid::new_v4().to_string(),
        name,
        query: follow.then(|| folder_rule(path)),
        track_ids: if follow {
            vec![]
        } else {
            tracks
                .iter()
                .filter(|t| !t.missing)
                .map(|t| t.id.clone())
                .collect()
        },
        updated_at: chrono::Utc::now().timestamp(),
        ..Default::default()
    };
    library.save_playlist_as(&playlist)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(path: &str, track: i64, missing: bool) -> Track {
        Track {
            id: blake3::hash(path.as_bytes()).to_hex()[..16].to_string(),
            path: path.into(),
            title: folder_name(path),
            artist: "Band".into(),
            track_number: track,
            missing,
            ..Default::default()
        }
    }

    fn library() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("library")).unwrap();
        for (path, track, missing) in [
            // An album folder: track order, not file names.
            ("/Music/Band/Album/b.flac", 1, false),
            ("/Music/Band/Album/a.flac", 2, false),
            ("/Music/Band/Album/c.flac", 3, true),
            // Loose songs: file names.
            ("/Music/Band/x.mp3", 0, false),
            ("/Music/Band/w.mp3", 0, false),
            // Another folder with a name that starts the same: never in.
            ("/Music/Bandits/z.mp3", 0, false),
        ] {
            library.upsert(&song(path, track, missing)).unwrap();
        }
        (dir, library)
    }

    fn titles(library: &Library, ids: &[String]) -> Vec<String> {
        library
            .tracks_by_ids(ids)
            .unwrap()
            .into_iter()
            .map(|t| t.title)
            .collect()
    }

    #[test]
    fn a_folder_goes_in_once_in_its_order_and_counts_what_it_left_out() {
        let (_dir, library) = library();
        let mine = Playlist {
            id: "mine".into(),
            name: "Mine".into(),
            track_ids: vec![song("/Music/Band/x.mp3", 0, false).id],
            ..Default::default()
        };
        library.save_playlist(&mine).unwrap();
        let added = add_folder_to_playlist(&library, "mine", "/Music/Band/").unwrap();
        assert_eq!((added.added, added.already, added.missing), (3, 1, 1));
        let now = library.playlist_by_id("mine").unwrap().unwrap();
        assert_eq!(
            titles(&library, &now.track_ids),
            ["x.mp3", "b.flac", "a.flac", "w.mp3"]
        );
        // Again: nothing new, nothing changed.
        let again = add_folder_to_playlist(&library, "mine", "/Music/Band").unwrap();
        assert_eq!((again.added, again.already, again.missing), (0, 4, 1));
        assert_eq!(
            library.playlist_by_id("mine").unwrap().unwrap().track_ids,
            now.track_ids
        );
        // A folder with no songs, a playlist that is gone.
        assert!(add_folder_to_playlist(&library, "mine", "/Elsewhere").is_err());
        assert!(add_folder_to_playlist(&library, "gone", "/Music/Band").is_err());
        // Windows paths: the same rules.
        library
            .upsert(&song("C:\\Music\\Live\\1.flac", 0, false))
            .unwrap();
        library
            .upsert(&song("C:\\Music\\Lively\\2.flac", 0, false))
            .unwrap();
        let ids: Vec<String> = folder_tracks(&library, "C:\\Music\\Live")
            .unwrap()
            .into_iter()
            .map(|t| t.title)
            .collect();
        assert_eq!(ids, ["1.flac"]);
    }

    #[test]
    fn only_a_playlist_that_takes_the_folders_songs_gets_them() {
        let (_dir, library) = library();
        let smart = Playlist {
            id: "smart".into(),
            name: "Smart".into(),
            query: Some("rating >= 4".into()),
            ..Default::default()
        };
        library.save_playlist(&smart).unwrap();
        let error = add_folder_to_playlist(&library, "smart", "/Music/Band").unwrap_err();
        assert_eq!(error.to_string(), "A smart playlist picks its own songs");
        // A playlist on a music server holds only its own songs: a folder's files are refused,
        // and nothing changes.
        let on_server = Playlist {
            id: "srv".into(),
            name: "Road trip".into(),
            server: Some(crate::model::ServerPlaylist {
                plugin: "subsonic".into(),
                id: "1".into(),
                name: "Road trip".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        // Stored as a sync stores it (a save of an unknown server playlist makes it the listener's).
        Library::store_playlist_on(&library.connection().unwrap(), &on_server).unwrap();
        let error = add_folder_to_playlist(&library, "srv", "/Music/Band")
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("Road trip") && error.contains("Make a Needle playlist"),
            "{error}"
        );
        assert!(
            library
                .playlist_by_id("srv")
                .unwrap()
                .unwrap()
                .track_ids
                .is_empty()
        );
    }

    #[test]
    fn a_new_playlist_from_a_folder_is_as_it_is_or_follows_it() {
        let (_dir, library) = library();
        let fixed = new_playlist_from_folder(&library, "/Music/Band/", "", false).unwrap();
        let fixed = library.playlist_by_id(&fixed).unwrap().unwrap();
        assert_eq!(fixed.name, "Band");
        assert!(fixed.query.is_none());
        assert_eq!(
            titles(&library, &fixed.track_ids),
            ["b.flac", "a.flac", "w.mp3", "x.mp3"]
        );
        let follows =
            new_playlist_from_folder(&library, "/Music/Band", "Band, always", true).unwrap();
        let follows = library.playlist_by_id(&follows).unwrap().unwrap();
        assert_eq!(follows.name, "Band, always");
        assert_eq!(
            follows.query.as_deref(),
            Some("path starts with \"/Music/Band/\" order by path")
        );
        // A song that comes into the folder later is in it at once; one in Bandits never.
        library
            .upsert(&song("/Music/Band/new.mp3", 0, false))
            .unwrap();
        let songs = library.playlist_tracks(&follows).unwrap();
        assert!(songs.iter().any(|t| t.title == "new.mp3"));
        assert!(!songs.iter().any(|t| t.title == "z.mp3"));
        assert!(new_playlist_from_folder(&library, "/Nothing", "", false).is_err());
    }

    /// 10,000 songs in 100 folders: one call, one save.
    #[test]
    fn a_big_folder_is_one_quick_change() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("library")).unwrap();
        {
            let mut db = library.connection().unwrap();
            let tx = db.transaction().unwrap();
            for n in 0..10_000 {
                let path = format!("/Big/{:03}/{:05}.flac", n / 100, n);
                Library::upsert_on(&tx, &song(&path, (n % 100) + 1, false)).unwrap();
            }
            tx.commit().unwrap();
        }
        library
            .save_playlist(&Playlist {
                id: "big".into(),
                name: "Big".into(),
                ..Default::default()
            })
            .unwrap();
        let began = std::time::Instant::now();
        let added = add_folder_to_playlist(&library, "big", "/Big").unwrap();
        let took = began.elapsed();
        assert_eq!(added.added, 10_000);
        eprintln!("10,000 songs added in {took:?}");
        assert!(took < std::time::Duration::from_secs(5), "{took:?}");
        let made = std::time::Instant::now();
        new_playlist_from_folder(&library, "/Big", "", false).unwrap();
        eprintln!("a playlist of 10,000 songs made in {:?}", made.elapsed());
    }
}
