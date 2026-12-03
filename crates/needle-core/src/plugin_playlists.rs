//! The listener's playlists on a catalogue source's account (a plugin with "playlists" in its
//! capabilities, signed in: see [`crate::web_sign_in`]), kept in Needle both ways by the
//! server-playlist sync ([`crate::server_playlists`]), as a music server's are.
//!
//! # What the plugin gives
//!
//! - `library(page, kinds)`'s `playlists`: each `#{ id, title, count, can, changed }`. The sync
//!   asks `kinds` = `["playlists"]` only (a list of "songs", "albums", "artists", "playlists";
//!   none given, as the apps' library page asks: all four). `can` is what
//!   the account may do to it, a list of "rename", "delete", "add", "remove", "reorder" (none:
//!   Needle only reads it). `changed` (optional) is any text that changes when the playlist
//!   does; without it, its title and count stand in, and a playlist only moved around on the
//!   service is read again at its next other change.
//! - `playlist(id, page)`: its rows, each with `set_video_id` (the entry's own id: a song can be
//!   in a playlist twice), and `playlist.can` as above. The rows are one list, `songs`, in the
//!   playlist's order, with songs and music videos (a video is a map with its video `type`, as
//!   in other lists: "omv", "uvc", "ugc", "video", "music_video"). A video is a video item in
//!   Needle's playlist (kept for playlists, never a library row) and plays as one. A plugin
//!   that gives videos in a list of their own (`videos`) gives each its `index`: its place in
//!   the whole playlist, from 0. Without it they go at the end, and Needle never reorders that
//!   playlist (the order is not known).
//! - `create_playlist(title, ids)` → `#{ id }` (or the id as text): a new playlist with these
//!   songs (service ids), in one request.
//! - `edit_playlist(id, actions)` → `#{ added: [#{ id, set_video_id }] }`: one request for all
//!   of a change. The actions, in this order: `#{ action: "rename", title }`, `#{ action:
//!   "remove", id, set_video_id, video }`, `#{ action: "move", set_video_id, before }`
//!   (`before`: the `set_video_id` of the entry it goes before, "" for the end), `#{ action:
//!   "add", id, video }` (at the end, in order). `id` is the service's own id; `video` is true
//!   for a music video.
//! - `delete_playlist(id)`.
//!
//! A refusal is an answer `#{ error: "a sentence" }`: the change is not sent again, and the
//! listener's version stays as a playlist of their own. A thrown error (no network, the session
//! ended) is "try again later": the change waits, and is sent again once the source is signed
//! in and reachable. A plugin never writes without the account: with its session ended it
//! throws (and calls `answers_changed()`).
//!
//! # Under the service's limits
//!
//! A sync only lists the playlists (one `library` call): a new or changed one is a playlist
//! whose songs wait (`ServerPlaylist::songs_waiting`, with the list's name and count). Their
//! songs are read one playlist at a time in the background, 5 s apart; one the listener opens
//! or plays is read first and at once (`PluginHost::read_playlist_now`). Background work uses
//! at most half of the plugin's requests a minute (`plugin_net::BACKGROUND_PER_MINUTE`), so the
//! listener's own calls always go. While the source rests (`{ error, retry_after }`), nothing
//! asks it. Covers come a few at a time (`crate::cover_line`).
//!
//! # One request per change
//!
//! Each change the listener makes is one `edit_playlist` (a batch of added songs is one call
//! with an action each). Only when new songs must go before old ones does a second call move
//! them (with their `set_video_id`s from the first call's `added`). Nothing is sent in a loop:
//! a change the service did not keep is the sync's "changed on both sides".
use crate::{
    model::PlaylistRights,
    server_playlists::{Listed, Remote, Server, ServerError},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

/// Ask the plugin one of its functions (from a thread beside the plugin thread): its answer,
/// or the plain error.
pub type Call = Arc<dyn Fn(&str, Vec<Value>) -> Result<Value, String> + Send + Sync>;

/// The most pages of a list read in one go.
const MOST_PAGES: u32 = 50;

/// What the account may do to a playlist, from its `can` (none given: nothing).
pub fn rights_of(value: &Value) -> PlaylistRights {
    let words: Vec<String> = value["can"]
        .as_array()
        .map(|all| {
            all.iter()
                .filter_map(|w| w.as_str().map(|w| w.trim().to_ascii_lowercase()))
                .collect()
        })
        .unwrap_or_default();
    let has = |word: &str| words.iter().any(|w| w == word);
    PlaylistRights {
        rename: has("rename"),
        reorder: has("reorder"),
        remove: has("remove"),
        delete: has("delete"),
        add: has("add"),
    }
}

/// What the list said of a playlist.
#[derive(Clone, Debug, Default)]
struct ListedPlaylist {
    rights: PlaylistRights,
    changed: String,
    title: String,
    count: usize,
}

/// A source's account playlists, as a server that keeps playlists.
pub struct PluginPlaylists {
    plugin: String,
    call: Call,
    /// What the list said of each: its rights and its "changed".
    listed: Mutex<HashMap<String, ListedPlaylist>>,
    /// What the last read of each playlist gave: its entries in order (the song's id, the
    /// entry's own id).
    entries: Mutex<HashMap<String, Vec<(String, String)>>>,
}

impl PluginPlaylists {
    pub fn new(plugin: &str, call: Call) -> Self {
        Self {
            plugin: plugin.to_string(),
            call,
            listed: Mutex::default(),
            entries: Mutex::default(),
        }
    }

    /// One call: a thrown error is "try again later", the plugin's own `error` a refusal. None
    /// while the source is signed out: what a plugin answers without the account is not the
    /// account's (an empty list is not "all deleted"), and nothing is written without it.
    fn ask(&self, function: &str, args: Vec<Value>) -> Result<Value, ServerError> {
        if !crate::web_sign_in::account(&self.plugin).can().playlists {
            return Err(ServerError::Unreachable("Signed out".into()));
        }
        // While it rests, it is not asked: the change or the read waits (never refused).
        if let Some(rest) = crate::sources::rest_line(&self.plugin) {
            return Err(ServerError::Unreachable(rest.message));
        }
        let value = (self.call)(function, args)
            .map_err(|e| ServerError::Unreachable(crate::logfile::hide_secrets(&e)))?;
        if let Some(error) = value["error"].as_str().filter(|e| !e.trim().is_empty()) {
            // "Try again in N s" is a wait, not a no.
            if let Some(seconds) = value["retry_after"]
                .as_f64()
                .filter(|s| s.is_finite() && *s > 0.)
            {
                crate::sources::rest(&self.plugin, seconds.ceil() as u64, error);
                return Err(ServerError::Unreachable(error.trim().to_string()));
            }
            return Err(ServerError::Refused(error.trim().to_string()));
        }
        Ok(value)
    }

    fn source(&self) -> crate::catalogue::ItemSource {
        crate::catalogue::known_source(&self.plugin)
            .unwrap_or_else(|| crate::catalogue::ItemSource::plain(&self.plugin))
    }

    /// The playlist's entries now: from this sync's read of it, else read now.
    fn entries_of(&self, id: &str) -> Result<Vec<(String, String)>, ServerError> {
        let known = self
            .entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned();
        match known {
            Some(entries) => Ok(entries),
            None => {
                self.playlist(id)?;
                Ok(self
                    .entries
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(id)
                    .cloned()
                    .unwrap_or_default())
            }
        }
    }
}

impl Server for PluginPlaylists {
    fn playlists(&self) -> Result<Vec<Listed>, ServerError> {
        let mut all = vec![];
        let mut listed = HashMap::new();
        for page in 0..MOST_PAGES {
            // Only its playlists (each other kind is more requests for the plugin).
            let value = self.ask("library", vec![page.into(), json!(["playlists"])])?;
            for p in value["playlists"].as_array().into_iter().flatten() {
                let Some(id) = p["id"].as_str().filter(|id| !id.is_empty()) else {
                    continue;
                };
                let rights = rights_of(p);
                let count = p["count"].as_u64().map(|c| c as usize);
                let changed = match p["changed"].as_str().filter(|c| !c.is_empty()) {
                    Some(changed) => changed.to_string(),
                    None => format!(
                        "{}\u{1f}{}",
                        p["title"].as_str().unwrap_or_default(),
                        count.unwrap_or_default()
                    ),
                };
                listed.insert(
                    id.to_string(),
                    ListedPlaylist {
                        rights,
                        changed: changed.clone(),
                        title: p["title"].as_str().unwrap_or_default().to_string(),
                        count: count.unwrap_or_default(),
                    },
                );
                all.push(Listed {
                    id: id.to_string(),
                    read_only: rights == PlaylistRights::default(),
                    changed,
                    song_count: count,
                });
            }
            if value["more"].as_bool() != Some(true) {
                break;
            }
        }
        *self.listed.lock().unwrap_or_else(|e| e.into_inner()) = listed;
        Ok(all)
    }

    fn playlist(&self, id: &str) -> Result<Remote, ServerError> {
        let source = self.source();
        let (mut name, mut comment, mut rights) = (String::new(), String::new(), None);
        let mut songs = vec![];
        let mut unread = vec![];
        let mut entries = vec![];
        // The rows of `songs` in order, and videos given apart with their place (or none).
        let (mut listed, mut placed, mut tail) = (vec![], vec![], vec![]);
        for page in 0..MOST_PAGES {
            let value = self.ask("playlist", vec![id.into(), page.into()])?;
            if page == 0 {
                let about = &value["playlist"];
                name = about["title"].as_str().unwrap_or_default().to_string();
                comment = about["description"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                if about["can"].is_array() {
                    rights = Some(rights_of(about));
                }
            }
            listed.extend(value["songs"].as_array().into_iter().flatten().cloned());
            for video in value["videos"].as_array().into_iter().flatten() {
                match video["index"].as_u64() {
                    Some(at) => placed.push((at as usize, video.clone())),
                    None => tail.push(video.clone()),
                }
            }
            if value["more"].as_bool() != Some(true) {
                break;
            }
        }
        let guessed = !tail.is_empty();
        for row in in_order(listed, placed, tail) {
            let Some(own) = row["id"].as_str().filter(|id| !id.is_empty()) else {
                continue;
            };
            let key = if crate::catalogue::is_video_row(&row) {
                format!("{}{own}", crate::video::PREFIX)
            } else {
                own.to_string()
            };
            let entry = row["set_video_id"].as_str().unwrap_or_default().to_string();
            let at = entries.len();
            entries.push((key.clone(), entry));
            match crate::catalogue::source_song_of(&source, &row) {
                Some(song) => songs.push(song),
                None => unread.push((at, key)),
            }
        }
        let ListedPlaylist {
            rights: listed_rights,
            changed,
            ..
        } = self
            .listed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
            .unwrap_or_default();
        let mut rights = rights.unwrap_or(listed_rights);
        // Videos with no place: the order is not known, so Needle never moves anything there.
        if guessed {
            rights.reorder = false;
        }
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.to_string(), entries);
        Ok(Remote {
            id: id.to_string(),
            name,
            comment,
            songs,
            unread,
            read_only: rights == PlaylistRights::default(),
            append_only: false,
            changed,
            rights: Some(rights),
            songs_waiting: false,
            listed_count: 0,
        })
    }

    fn save_playlist(
        &self,
        id: &str,
        name: Option<&str>,
        songs: &[String],
    ) -> Result<(), ServerError> {
        let entries = self.entries_of(id)?;
        let mut plan = plan(&entries, name, songs);
        if plan.first.is_empty() {
            return Ok(());
        }
        let first = std::mem::take(&mut plan.first);
        let answer = self.ask("edit_playlist", vec![id.into(), Value::Array(first)])?;
        // New songs that go before old ones: moved once their entries have ids.
        if !plan.added_places.is_empty() {
            let added: Vec<String> = answer["added"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|a| a["set_video_id"].as_str().unwrap_or_default().to_string())
                .collect();
            if added.len() == plan.added_count && added.iter().all(|a| !a.is_empty()) {
                let moves = moves_for_added(&plan, &added);
                if !moves.is_empty() {
                    self.ask("edit_playlist", vec![id.into(), Value::Array(moves)])?;
                }
            }
        }
        // Read again at the next look: its entries changed.
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        Ok(())
    }

    fn delete_playlist(&self, id: &str) -> Result<(), ServerError> {
        self.ask("delete_playlist", vec![id.into()]).map(|_| ())
    }

    fn account(&self) -> String {
        String::new()
    }

    fn songs_later(&self) -> bool {
        true
    }

    /// The list's name, rights, count and "changed"; no songs yet (they are read later).
    fn listed_remote(&self, entry: &Listed) -> Option<Remote> {
        let listed = self
            .listed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&entry.id)
            .cloned()?;
        Some(Remote {
            id: entry.id.clone(),
            name: listed.title,
            read_only: listed.rights == PlaylistRights::default(),
            rights: Some(listed.rights),
            listed_count: listed.count,
            changed: listed.changed,
            songs_waiting: true,
            ..Default::default()
        })
    }

    fn paused(&self) -> bool {
        crate::sources::resting(&self.plugin).is_some()
    }
}

/// A playlist's rows in its order: the rows of `songs`, with the videos given apart put at their
/// places (`index`), and the ones with no place at the end. A video given in both is there once.
fn in_order(listed: Vec<Value>, mut placed: Vec<(usize, Value)>, tail: Vec<Value>) -> Vec<Value> {
    let same = |a: &Value, b: &Value| {
        let entry = a["set_video_id"].as_str().filter(|e| !e.is_empty());
        match entry {
            Some(entry) => b["set_video_id"].as_str() == Some(entry),
            None => a["id"] == b["id"],
        }
    };
    placed.retain(|(_, v)| !listed.iter().any(|row| same(row, v)));
    placed.sort_by_key(|(at, _)| *at);
    let mut placed = placed.into_iter().peekable();
    let mut out = Vec::with_capacity(listed.len());
    for row in listed {
        while placed.peek().is_some_and(|(at, _)| *at <= out.len()) {
            out.extend(placed.next().map(|(_, v)| v));
        }
        out.push(row);
    }
    out.extend(placed.map(|(_, v)| v));
    for video in tail {
        if !out.iter().any(|row| same(row, &video)) {
            out.push(video);
        }
    }
    out
}

/// What the plugin is told of an entry: the service's own id, and whether it is a music video.
fn own_id(id: &str) -> (&str, bool) {
    match id.strip_prefix(crate::video::PREFIX) {
        Some(own) => (own, true),
        None => (id, false),
    }
}

/// What one save sends: the first call's actions, and where the added songs go when they do not
/// all go at the end.
#[derive(Debug, Default)]
struct Plan {
    first: Vec<Value>,
    added_count: usize,
    /// The final order, when added songs go between old ones: each place is an old entry's id,
    /// or the number of an added song (in the order they are added).
    added_places: Vec<Place>,
}

#[derive(Clone, Debug, PartialEq)]
enum Place {
    Old(String),
    New(usize),
}

/// The actions that make `entries` into `songs` (and the name, when one is given).
fn plan(entries: &[(String, String)], name: Option<&str>, songs: &[String]) -> Plan {
    let mut first = vec![];
    if let Some(name) = name {
        first.push(json!({ "action": "rename", "title": name }));
    }
    // Each wanted song takes the first entry of that song not taken yet.
    let mut used = vec![false; entries.len()];
    let mut places: Vec<Place> = vec![];
    let mut added: Vec<&String> = vec![];
    for song in songs {
        match (0..entries.len()).find(|&i| !used[i] && entries[i].0 == *song) {
            Some(i) => {
                used[i] = true;
                places.push(Place::Old(entries[i].1.clone()));
            }
            None => {
                places.push(Place::New(added.len()));
                added.push(song);
            }
        }
    }
    for (i, (song, entry)) in entries.iter().enumerate() {
        if !used[i] {
            let (id, video) = own_id(song);
            first.push(
                json!({ "action": "remove", "id": id, "set_video_id": entry, "video": video }),
            );
        }
    }
    // The old entries that stay, in the wanted order, moved into it.
    let wanted: Vec<String> = places
        .iter()
        .filter_map(|p| match p {
            Place::Old(entry) => Some(entry.clone()),
            Place::New(_) => None,
        })
        .collect();
    let now: Vec<String> = entries
        .iter()
        .zip(&used)
        .filter(|(_, used)| **used)
        .map(|((_, entry), _)| entry.clone())
        .collect();
    first.extend(moves(&now, &wanted));
    for song in &added {
        let (id, video) = own_id(song);
        first.push(json!({ "action": "add", "id": id, "video": video }));
    }
    // Added songs all at the end: nothing more to do.
    let at_end = places
        .iter()
        .skip_while(|p| matches!(p, Place::Old(_)))
        .all(|p| matches!(p, Place::New(_)));
    Plan {
        first,
        added_count: added.len(),
        added_places: if at_end { vec![] } else { places },
    }
}

/// The moves that make `now` into `wanted` (the same entries): the longest run already in order
/// stays; each other one goes before the one that follows it in `wanted` (from the end, so that
/// one is in its place already).
fn moves(now: &[String], wanted: &[String]) -> Vec<Value> {
    if now == wanted {
        return vec![];
    }
    let position: HashMap<&String, usize> = now.iter().enumerate().map(|(i, e)| (e, i)).collect();
    let order: Vec<usize> = wanted
        .iter()
        .filter_map(|e| position.get(e).copied())
        .collect();
    let stay = longest_rising(&order);
    let mut out = vec![];
    for i in (0..wanted.len()).rev() {
        if stay.contains(&i) {
            continue;
        }
        let before = wanted.get(i + 1).cloned().unwrap_or_default();
        out.push(json!({ "action": "move", "set_video_id": wanted[i], "before": before }));
    }
    out
}

/// The places in `values` of one longest rising run (not always next to each other).
fn longest_rising(values: &[usize]) -> std::collections::HashSet<usize> {
    let n = values.len();
    let mut length = vec![1usize; n];
    let mut previous = vec![usize::MAX; n];
    for i in 0..n {
        for j in 0..i {
            if values[j] < values[i] && length[j] + 1 > length[i] {
                length[i] = length[j] + 1;
                previous[i] = j;
            }
        }
    }
    let mut out = std::collections::HashSet::new();
    let Some(mut at) = (0..n).max_by_key(|&i| length[i]) else {
        return out;
    };
    loop {
        out.insert(at);
        if previous[at] == usize::MAX {
            break;
        }
        at = previous[at];
    }
    out
}

/// After the first call (old entries in order, added songs at the end): the moves that put the
/// added songs in their places.
fn moves_for_added(plan: &Plan, added: &[String]) -> Vec<Value> {
    let wanted: Vec<String> = plan
        .added_places
        .iter()
        .map(|p| match p {
            Place::Old(entry) => entry.clone(),
            Place::New(n) => added[*n].clone(),
        })
        .collect();
    let mut now: Vec<String> = plan
        .added_places
        .iter()
        .filter_map(|p| match p {
            Place::Old(entry) => Some(entry.clone()),
            Place::New(_) => None,
        })
        .collect();
    now.extend(added.iter().cloned());
    moves(&now, &wanted)
}

/// Make a playlist on the source's account with these songs (service ids): one request. Its
/// Needle id, which the sync then brings in (it is asked to at once).
pub fn create(
    host: &crate::plugins::PluginHost,
    source: &str,
    title: &str,
    songs: &[String],
) -> anyhow::Result<String> {
    let name = crate::catalogue::source_name(source).unwrap_or_else(|| source.to_string());
    if !crate::web_sign_in::account(source).can().playlists {
        anyhow::bail!("Sign in to {name} to make a playlist there");
    }
    let title = title.trim();
    if title.is_empty() {
        anyhow::bail!("A playlist needs a name");
    }
    let ids: Vec<Value> = songs.iter().map(|s| Value::from(s.as_str())).collect();
    let answer = host
        .catalogue_call(source, "create_playlist", vec![title.into(), ids.into()])
        .map_err(|_| anyhow::anyhow!("{name} did not make the playlist"))?;
    if let Some(error) = answer["error"].as_str().filter(|e| !e.trim().is_empty()) {
        anyhow::bail!("{name} did not make the playlist: {}", error.trim());
    }
    let id = answer["id"]
        .as_str()
        .or_else(|| answer.as_str())
        .filter(|id| !id.is_empty())
        .ok_or_else(|| anyhow::anyhow!("{name} did not make the playlist"))?;
    host.send(crate::plugins::PluginEvent::SourcePlaylists {
        plugin: source.to_string(),
        only_edited: false,
    });
    Ok(crate::server_playlists::playlist_id(source, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(s, e)| (s.to_string(), e.to_string()))
            .collect()
    }

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    /// Apply actions as a service does, to check them.
    fn apply(
        entries: &[(String, String)],
        actions: &[Value],
        new_id: &mut u32,
    ) -> Vec<(String, String)> {
        let mut list = entries.to_vec();
        for a in actions {
            match a["action"].as_str().unwrap() {
                "remove" => list.retain(|(_, e)| e != a["set_video_id"].as_str().unwrap()),
                "move" => {
                    let entry = a["set_video_id"].as_str().unwrap();
                    let at = list.iter().position(|(_, e)| e == entry).unwrap();
                    let item = list.remove(at);
                    match a["before"].as_str().unwrap() {
                        "" => list.push(item),
                        before => {
                            let to = list.iter().position(|(_, e)| e == before).unwrap();
                            list.insert(to, item);
                        }
                    }
                }
                "add" => {
                    *new_id += 1;
                    list.push((a["id"].as_str().unwrap().into(), format!("new{new_id}")));
                }
                _ => {}
            }
        }
        list
    }

    #[test]
    fn a_save_is_one_call_of_actions_that_makes_the_new_order() {
        let now = entries(&[("a", "e1"), ("b", "e2"), ("c", "e3"), ("b", "e4")]);
        for wanted in [
            vec!["a", "b", "c", "b"],
            vec!["c", "a", "b"],
            vec!["b", "a", "c", "b", "x", "y"],
            vec!["x"],
            vec![],
            vec!["b", "b", "a"],
        ] {
            let wanted = ids(&wanted);
            let plan = plan(&now, None, &wanted);
            assert!(plan.added_places.is_empty(), "{wanted:?}");
            let mut n = 0;
            let after: Vec<String> = apply(&now, &plan.first, &mut n)
                .into_iter()
                .map(|(s, _)| s)
                .collect();
            assert_eq!(after, wanted);
        }
        // Nothing changed: nothing sent.
        assert!(
            plan(&now, None, &ids(&["a", "b", "c", "b"]))
                .first
                .is_empty()
        );
        // A rename is an action of the same call.
        let renamed = plan(&now, Some("Road trip"), &ids(&["a", "b", "c", "b"]));
        assert_eq!(
            renamed.first,
            vec![json!({ "action": "rename", "title": "Road trip" })]
        );
        // A removal names the entry, so the right one of two goes.
        let one = plan(&now, None, &ids(&["a", "b", "c"]));
        assert_eq!(
            one.first,
            vec![json!({ "action": "remove", "id": "b", "set_video_id": "e4", "video": false })]
        );
    }

    #[test]
    fn new_songs_before_old_ones_take_a_second_call() {
        let now = entries(&[("a", "e1"), ("b", "e2")]);
        let wanted = ids(&["x", "a", "y", "b"]);
        let plan = plan(&now, None, &wanted);
        assert_eq!(plan.added_count, 2);
        let mut n = 0;
        let between = apply(&now, &plan.first, &mut n);
        let added: Vec<String> = between[2..].iter().map(|(_, e)| e.clone()).collect();
        let second = moves_for_added(&plan, &added);
        let after: Vec<String> = apply(&between, &second, &mut n)
            .into_iter()
            .map(|(s, _)| s)
            .collect();
        assert_eq!(after, wanted);
    }

    #[test]
    fn rights_come_from_can() {
        let liked = rights_of(&json!({ "can": ["add", "Remove"] }));
        assert!(liked.add && liked.remove && !liked.rename && !liked.delete && !liked.reorder);
        assert_eq!(rights_of(&json!({})), PlaylistRights::default());
    }

    #[test]
    fn videos_given_apart_go_to_their_places() {
        let row = |id: &str| json!({ "id": id, "set_video_id": format!("e-{id}") });
        let video = |id: &str, at: Option<usize>| {
            let mut v = json!({ "id": id, "type": "omv", "set_video_id": format!("e-{id}") });
            if let Some(at) = at {
                v["index"] = json!(at);
            }
            v
        };
        let ids = |rows: Vec<Value>| -> Vec<String> {
            rows.iter()
                .map(|r| r["id"].as_str().unwrap().to_string())
                .collect()
        };
        // Places: the video at 0 and at 2 among songs a, b.
        let out = in_order(
            vec![row("a"), row("b")],
            vec![(2, video("v2", Some(2))), (0, video("v0", Some(0)))],
            vec![],
        );
        assert_eq!(ids(out), ["v0", "a", "v2", "b"]);
        // One given in both lists is there once; one with no place goes at the end.
        let out = in_order(
            vec![row("a"), video("v1", None)],
            vec![(1, video("v1", Some(1)))],
            vec![video("v9", None)],
        );
        assert_eq!(ids(out), ["a", "v1", "v9"]);
    }

    #[test]
    fn a_video_entry_is_sent_with_its_own_id() {
        let now = entries(&[("a", "e1"), ("video:mv1", "e2")]);
        let plan = plan(&now, None, &ids(&["a", "video:mv7"]));
        assert_eq!(
            plan.first,
            vec![
                json!({ "action": "remove", "id": "mv1", "set_video_id": "e2", "video": true }),
                json!({ "action": "add", "id": "mv7", "video": true }),
            ]
        );
    }
}
