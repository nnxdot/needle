//! Lyrics, artist photos, and album art: local sources first, then optional online lookups.
//!
//! Online sources: LRCLIB for lyrics, MusicBrainz + Wikidata + Wikimedia Commons for artist
//! photos, MusicBrainz + Cover Art Archive for album covers. Results, including "nothing found",
//! are cached so a library is not re-queried on every play.
use crate::{
    database::Library,
    integrations::{client, musicbrainz_get},
    model::Track,
};
use anyhow::{Result, bail};
use lofty::{file::TaggedFileExt, tag::ItemKey};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    io::Read,
    path::{Path, PathBuf},
};

pub mod pictures;

use pictures::ArtistPicture;

const WEEK: i64 = 7 * 86400;
const IMAGE_LIMIT: u64 = 12 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LyricLine {
    /// Seconds from the start of the track.
    pub time: f64,
    pub text: String,
    /// Word timing, for karaoke. Empty when only the line is timed. The words' texts joined
    /// make `text`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<LyricWord>,
}

/// One timed word (or syllable), with the spaces after it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LyricWord {
    pub time: f64,
    pub text: String,
}

impl LyricLine {
    pub fn new(time: f64, text: impl Into<String>) -> Self {
        Self {
            time,
            text: text.into(),
            words: vec![],
        }
    }
    /// The word being sung at `position` and how far through it the singer is (0 to 1).
    /// `end` is when the line stops: the next line's start.
    pub fn word_at(&self, position: f64, end: f64) -> Option<(usize, f32)> {
        let next = self.words.partition_point(|w| w.time <= position);
        let index = next.checked_sub(1)?;
        let start = self.words[index].time;
        let stop = self
            .words
            .get(next)
            .map_or(end, |w| w.time)
            .max(start + 0.05);
        // A word is held for at most a second and a half; long gaps are rests, not singing.
        let length = (stop - start).min(1.5);
        Some((index, ((position - start) / length).clamp(0., 1.) as f32))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum LyricsSource {
    /// An `.lrc` or `.txt` file next to the audio file.
    Sidecar,
    /// The file's own lyrics tag.
    Embedded,
    Lrclib,
    /// A plugin that finds lyrics; `Lyrics::provider` names it.
    Plugin,
    /// The listener's own (written or timed in Needle), kept in the library with no file.
    Own,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lyrics {
    /// Timed lines, sorted. Empty when only plain text is known.
    pub lines: Vec<LyricLine>,
    pub plain: String,
    pub instrumental: bool,
    pub source: LyricsSource,
    /// The plugin that found them, for `LyricsSource::Plugin`.
    #[serde(default)]
    pub provider: String,
}

impl Lyrics {
    fn from_text(text: &str, source: LyricsSource) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        let lines = parse_lrc(text);
        let plain = if lines.is_empty() {
            text.to_string()
        } else {
            lines
                .iter()
                .map(|l| l.text.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        };
        Some(Self {
            lines,
            plain,
            instrumental: false,
            source,
            provider: String::new(),
        })
    }
    /// Index of the line being sung at `position` seconds.
    pub fn line_at(&self, position: f64) -> Option<usize> {
        let next = self.lines.partition_point(|l| l.time <= position);
        next.checked_sub(1)
    }
}

/// Parse LRC: `[mm:ss.xx]text`, several stamps per line, and an optional `[offset:±ms]` tag.
pub fn parse_lrc(text: &str) -> Vec<LyricLine> {
    let mut offset = 0.;
    let mut lines = vec![];
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut times = vec![];
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(end) = stripped.find(']') else { break };
            let tag = &stripped[..end];
            rest = stripped[end + 1..].trim_start();
            if let Some(ms) = tag.strip_prefix("offset:") {
                offset = ms.trim().parse::<f64>().unwrap_or(0.) / 1000.;
            } else if let Some(time) = stamp(tag) {
                times.push(time);
            }
        }
        let (text, words) = parse_words(rest);
        for time in times {
            let mut words = words.clone();
            // Words before the first stamp start with the line.
            for word in &mut words {
                if word.time < 0. {
                    word.time = time;
                }
            }
            lines.push(LyricLine {
                time,
                text: text.clone(),
                words,
            });
        }
    }
    // A positive offset makes lyrics appear sooner.
    for line in &mut lines {
        line.time = (line.time - offset).max(0.);
        for word in &mut line.words {
            word.time = (word.time - offset).max(0.);
        }
    }
    lines.sort_by(|a, b| a.time.total_cmp(&b.time));
    lines
}

/// `mm:ss.xx` as seconds.
fn stamp(tag: &str) -> Option<f64> {
    let (m, s) = tag.split_once(':')?;
    let (m, s) = (m.trim().parse::<f64>().ok()?, s.trim().parse::<f64>().ok()?);
    (m >= 0. && s >= 0.).then_some(m * 60. + s)
}

/// Enhanced LRC's word stamps: `<00:12.00>Some <00:12.40>words`. Returns the plain line and
/// its words (none when the line has no word stamps). A word with no stamp of its own gets
/// time -1, meaning "when the line starts".
fn parse_words(rest: &str) -> (String, Vec<LyricWord>) {
    if !rest.contains('<') {
        return (rest.to_string(), vec![]);
    }
    let mut words: Vec<LyricWord> = vec![];
    let mut time = -1.;
    let mut timed = false;
    let mut text = rest;
    loop {
        let (piece, next) = match text.find('<') {
            Some(open) => (&text[..open], Some(&text[open..])),
            None => (text, None),
        };
        if !piece.is_empty() {
            // Text after a "<" that was not a stamp joins the word before it.
            match words.last_mut() {
                Some(last) if last.text.ends_with('<') => last.text.push_str(piece),
                _ => words.push(LyricWord {
                    time,
                    text: piece.to_string(),
                }),
            }
        }
        let Some(next) = next else { break };
        match next
            .find('>')
            .and_then(|close| Some((stamp(&next[1..close])?, close)))
        {
            Some((stamped, close)) => {
                time = stamped;
                timed = true;
                text = &next[close + 1..];
            }
            // A "<" that is not a stamp is just text.
            None => {
                match words.last_mut() {
                    Some(last) => last.text.push('<'),
                    None => words.push(LyricWord {
                        time,
                        text: "<".into(),
                    }),
                }
                text = &next[1..];
            }
        }
    }
    if !timed {
        return (rest.to_string(), vec![]);
    }
    // Keep it tidy: no spaces before the first word or after the last.
    if let Some(first) = words.first_mut() {
        first.text = first.text.trim_start().to_string();
    }
    if let Some(last) = words.last_mut() {
        last.text = last.text.trim_end().to_string();
    }
    words.retain(|w| !w.text.is_empty());
    let line = words.iter().map(|w| w.text.as_str()).collect();
    (line, words)
}

/// Seconds as an LRC stamp, `mm:ss.xx`.
pub fn format_stamp(seconds: f64) -> String {
    let hundredths = (seconds.max(0.) * 100.).round() as u64;
    format!(
        "{:02}:{:02}.{:02}",
        hundredths / 6000,
        hundredths / 100 % 60,
        hundredths % 100
    )
}

/// Timed lines as LRC text, with word stamps where words are timed.
pub fn to_lrc(lines: &[LyricLine]) -> String {
    let mut out = String::new();
    for line in lines {
        out.push('[');
        out.push_str(&format_stamp(line.time));
        out.push(']');
        if line.words.is_empty() {
            out.push_str(&line.text);
        } else {
            for word in &line.words {
                out.push('<');
                out.push_str(&format_stamp(word.time));
                out.push('>');
                out.push_str(&word.text);
            }
        }
        out.push('\n');
    }
    out
}

/// The key of a song's own lyrics in the library.
fn own_key(song_id: &str) -> String {
    format!("own-lyrics:{song_id}")
}

/// The listener's own lyrics for a song (written or timed in Needle), kept in the library: no
/// file is needed (a music server's song, a source's song in the library or not, an Apple Music
/// song). They belong to the SONG: an app saves to `belongs_to` of what `shown_lyrics` gave,
/// so a video of the song shows them too (moved by the shift when one is known). They come
/// first, survive a library refresh and a re-add (the song's id stays), and are in the backup.
pub fn own_lyrics(library: &Library, song_id: &str) -> Option<Lyrics> {
    let text: String = library.get_json(&own_key(song_id)).ok().flatten()?;
    Lyrics::from_text(&text, LyricsSource::Own)
}

/// Lyrics shown a moment ago, by the library and whose they are, for at most [`SHOWN_FOR`].
type Shown = std::collections::VecDeque<(std::time::Instant, PathBuf, String, Lyrics)>;
static SHOWN: std::sync::Mutex<Shown> = std::sync::Mutex::new(Shown::new());
/// How long lyrics shown stay at hand, and how many items' lyrics.
const SHOWN_FOR: std::time::Duration = std::time::Duration::from_secs(600);
const SHOWN_MOST: usize = 8;

fn shown_before(library: &Library, owner: &str) -> Option<Lyrics> {
    let shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    shown
        .iter()
        .rev()
        .find(|(at, dir, id, _)| {
            id == owner && *dir == library.directory && at.elapsed() < SHOWN_FOR
        })
        .map(|(.., lyrics)| lyrics.clone())
}

fn note_shown(library: &Library, owner: &str, lyrics: &Lyrics) {
    let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    shown.retain(|(_, dir, id, _)| !(id == owner && *dir == library.directory));
    if shown.len() >= SHOWN_MOST {
        shown.pop_front();
    }
    shown.push_back((
        std::time::Instant::now(),
        library.directory.clone(),
        owner.to_string(),
        lyrics.clone(),
    ));
}

/// The lyrics of `song_id` changed (the listener's own, a file beside it): not at hand.
fn forget_shown(library: &Library, song_id: &str) {
    SHOWN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(_, dir, id, _)| !(id == song_id && *dir == library.directory));
}

/// Save the listener's own lyrics for a song as text (plain lines, or LRC with times). Empty
/// text forgets them.
pub fn save_lyrics_text(library: &Library, song_id: &str, text: &str) -> Result<()> {
    forget_shown(library, song_id);
    if text.trim().is_empty() {
        return delete_own_lyrics(library, song_id);
    }
    library.set_json(&own_key(song_id), &text.to_string())?;
    // What is shown can be searched for (Search › In the lyrics).
    if let Ok(Some(track)) = library.track(song_id) {
        let _ = library.keep_lyrics(&track, Lyrics::from_text(text, LyricsSource::Own).as_ref());
    }
    Ok(())
}

/// Save the listener's own timing of a song's lyrics (one time per line, words too).
pub fn save_lyrics_timed(library: &Library, song_id: &str, lines: &[LyricLine]) -> Result<()> {
    save_lyrics_text(library, song_id, &to_lrc(lines))
}

/// Forget the listener's own lyrics for a song (a file's own lyrics stay as they are).
pub fn delete_own_lyrics(library: &Library, song_id: &str) -> Result<()> {
    forget_shown(library, song_id);
    library.delete_json(&own_key(song_id))
}

/// Write `lines` to an `.lrc` file beside the song, where Needle looks first.
pub fn save_lrc(track: &Track, lines: &[LyricLine]) -> Result<PathBuf> {
    if track.cue.is_some() {
        bail!(
            "This song is one part of a CUE sheet, so it has no file of its own to put lyrics beside."
        );
    }
    let path = Path::new(track.file_path()).with_extension("lrc");
    std::fs::write(&path, to_lrc(lines))?;
    SHOWN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(_, _, id, _)| *id != track.id);
    Ok(path)
}

/// Lyrics from next to the file or inside it. Timed lyrics win over plain ones.
pub fn local_lyrics(track: &Track) -> Option<Lyrics> {
    let path = Path::new(track.file_path());
    let mut found = vec![];
    for extension in ["lrc", "txt"] {
        if let Ok(text) = std::fs::read_to_string(path.with_extension(extension)) {
            found.extend(Lyrics::from_text(&text, LyricsSource::Sidecar));
        }
    }
    if let Ok(file) = lofty::read_from_path(path) {
        for tag in file.tags() {
            if let Some(text) = tag.get_string(ItemKey::Lyrics) {
                found.extend(Lyrics::from_text(text, LyricsSource::Embedded));
            }
        }
    }
    found.sort_by_key(|l| l.lines.is_empty());
    found.into_iter().next()
}

fn cached<T: for<'de> Deserialize<'de>>(library: &Library, key: &str) -> Result<Option<T>> {
    let data: Option<String> = library
        .connection()?
        .query_row(
            "SELECT data FROM cache WHERE key=? AND expires>?",
            params![key, chrono::Utc::now().timestamp()],
            |r| r.get(0),
        )
        .optional()?;
    Ok(data.and_then(|d| serde_json::from_str(&d).ok()))
}
fn remember<T: Serialize>(library: &Library, key: &str, value: &T, seconds: i64) -> Result<()> {
    library.connection()?.execute(
        "INSERT INTO cache VALUES (?,?,?) ON CONFLICT(key) DO UPDATE SET expires=excluded.expires,data=excluded.data",
        params![key, chrono::Utc::now().timestamp() + seconds, serde_json::to_string(value)?],
    )?;
    Ok(())
}

/// Whether LRCLIB's answer is for `track`: its `trackName` the same title and its
/// `artistName` the same artist (each only when it says one).
fn lrclib_fits(value: &Value, track: &Track) -> bool {
    let title = value["trackName"].as_str().unwrap_or_default();
    let artist = value["artistName"].as_str().unwrap_or_default();
    (title.is_empty() || crate::lyrics_match::same_title(&track.title, title))
        && (artist.is_empty() || crate::lyrics_match::same_artist(&track.artist, artist))
}

fn lrclib_parse(value: &Value) -> Option<Lyrics> {
    if value["instrumental"].as_bool() == Some(true) {
        return Some(Lyrics {
            lines: vec![],
            plain: String::new(),
            instrumental: true,
            source: LyricsSource::Lrclib,
            provider: String::new(),
        });
    }
    let synced = value["syncedLyrics"].as_str().unwrap_or_default();
    let plain = value["plainLyrics"].as_str().unwrap_or_default();
    Lyrics::from_text(
        if synced.trim().is_empty() {
            plain
        } else {
            synced
        },
        LyricsSource::Lrclib,
    )
}

/// Local lyrics, or (when `online`) LRCLIB's, then the lyrics plugins' when LRCLIB has no
/// timed ones. Sends artist, title, album and length only.
pub fn lyrics(
    library: &Library,
    track: &Track,
    online: bool,
    plugins: Option<&crate::plugins::PluginHost>,
) -> Result<Option<Lyrics>> {
    Ok(shown_lyrics(library, track, online, plugins)?.map(|(lyrics, _)| lyrics))
}

/// `lyrics`, with whose they are: the library id an edit of them saves to (the item's own, or
/// for a video showing its song's lyrics, the song's).
///
/// A music video with a known song shows the SONG's lyrics (DESIGN part 20), found by the song's
/// own identity (its row, or what the source's lists gave), as the song shows them: the same
/// text, the same times (the song's clock), the listener's timing change; an edit is the song's.
/// The player says how to read them on the video (`PlaybackState::lyrics_shift`, and
/// `lyrics_timed` false while the pair's shift is not known). A video with no song: its own,
/// by its cleaned title and its own length.
pub fn shown_lyrics(
    library: &Library,
    track: &Track,
    online: bool,
    plugins: Option<&crate::plugins::PluginHost>,
) -> Result<Option<(Lyrics, String)>> {
    // Whose they would be: a video with a known song shows the song's.
    let owner = if crate::video::is_video(track) {
        crate::video::song_of(library, track).map(|song| song.id)
    } else {
        Some(track.id.clone())
    };
    // Shown a moment ago (the song before a switch to its video, or the other way): the same
    // lyrics at once, with no lookup and no moment with none.
    if let Some(owner) = &owner
        && let Some(lyrics) = shown_before(library, owner)
    {
        return Ok(Some((lyrics, owner.clone())));
    }
    let found = if crate::video::is_video(track) {
        video_lyrics(library, track, online, plugins)?
    } else {
        find_lyrics(library, track, online, plugins)?.map(|l| (l, track.id.clone()))
    };
    // At hand for a switch: what an app was shown (an answer asked ahead, with no lyrics
    // plugins, is not: it never hides a plugin's timed lyrics).
    if let Some((lyrics, owner)) = &found
        && crate::plugin_calls::why_now() != crate::plugin_calls::Why::Ahead
    {
        note_shown(library, owner, lyrics);
    }
    // What was shown can be searched for (Search › In the lyrics).
    if let Some((lyrics, _)) = &found {
        let _ = library.keep_lyrics(track, Some(lyrics));
    }
    Ok(found)
}

fn video_lyrics(
    library: &Library,
    track: &Track,
    online: bool,
    plugins: Option<&crate::plugins::PluginHost>,
) -> Result<Option<(Lyrics, String)>> {
    // A known song: its lyrics, as the song shows them (never a second lookup with the video's
    // own name and length: those would be the song's lines on the video's clock).
    if let Some(song) = crate::video::song_of(library, track) {
        return Ok(find_lyrics(library, &song, online, plugins)?.map(|found| (found, song.id)));
    }
    // No song: its own, by its own cleaned name and its own length.
    let mut own = track.clone();
    own.title = crate::video::clean_title(&track.title);
    Ok(find_lyrics(library, &own, online, plugins)?.map(|found| (found, track.id.clone())))
}

fn find_lyrics(
    library: &Library,
    track: &Track,
    online: bool,
    plugins: Option<&crate::plugins::PluginHost>,
) -> Result<Option<Lyrics>> {
    // The listener's own come first (a song with no file too).
    if let Some(own) = own_lyrics(library, &track.id) {
        return Ok(Some(own));
    }
    if let Some(local) = local_lyrics(track) {
        return Ok(Some(local));
    }
    // A music server's song: the server's own lyrics. It is the person's own server, so it
    // is asked even with online lookups off.
    if let (Some(host), Some((owner, id))) = (plugins, track.source()) {
        // Kept a day, so opening the lyrics again does not ask the server again.
        let key = format!("server-lyrics:{owner}:{id}");
        let found = match cached::<Option<Lyrics>>(library, &key)? {
            Some(hit) => hit,
            None => match host.source_lyrics(owner, &id) {
                Ok(found) => {
                    let found = found.and_then(from_plugin);
                    remember(library, &key, &found, 86400)?;
                    found
                }
                Err(problem) => {
                    crate::logfile::warn(format!("Lyrics from {owner}: {problem:#}"));
                    None
                }
            },
        };
        if found.is_some() {
            return Ok(found);
        }
    }
    // A test build pointed at a fake lyrics server: only it is asked, lookups on or off.
    if let Some(base) = test_lyrics_server() {
        if track.title.is_empty() || track.artist.is_empty() {
            return Ok(None);
        }
        return lrclib_from(library, track, &base, false);
    }
    if !online || track.title.is_empty() || track.artist.is_empty() {
        return Ok(None);
    }
    // LRCLIB being down is no reason to skip the lyrics plugins; with none, it is an error.
    let lrclib = match lrclib(library, track) {
        Ok(found) => found,
        Err(problem) if plugins.is_some_and(|host| !host.lyrics_plugins().is_empty()) => {
            crate::logfile::warn(format!("LRCLIB: {problem:#}"));
            None
        }
        Err(problem) => return Err(problem),
    };
    if lrclib
        .as_ref()
        .is_some_and(|l| !l.lines.is_empty() || l.instrumental)
    {
        return Ok(lrclib);
    }
    let Some(host) = plugins else {
        return Ok(lrclib);
    };
    // Timed lyrics from a plugin win over plain ones from LRCLIB.
    match plugin_lyrics(library, host, track)? {
        Some(found) if !found.lines.is_empty() || found.instrumental || lrclib.is_none() => {
            Ok(Some(found))
        }
        _ => Ok(lrclib),
    }
}

/// Answers kept before the lyrics plugins' versions were part of the key: let go, once a run.
/// The listener's own lyrics (files, timed or edited lyrics) are never in this table.
fn forget_unversioned_plugin_lyrics(library: &Library) {
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(|| {
        if let Ok(n) = forget_old_plugin_lyrics(library)
            && n > 0
        {
            crate::logfile::info(format!(
                "Let go of {n} lyrics kept from older lyrics plugins"
            ));
        }
    });
}

/// Let go of the lyrics plugins' answers kept without the plugins' versions in their key; how
/// many there were.
pub(crate) fn forget_old_plugin_lyrics(library: &Library) -> Result<usize> {
    Ok(library.connection()?.execute(
        "DELETE FROM cache WHERE key LIKE 'plugin-lyrics:%' AND key NOT LIKE '%@%'",
        [],
    )?)
}

/// The lyrics plugins' answer, kept a month (a day when none had any).
fn plugin_lyrics(
    library: &Library,
    host: &crate::plugins::PluginHost,
    track: &Track,
) -> Result<Option<Lyrics>> {
    // By id and version: a new version of a plugin asks again, and what an old one gave (the
    // NetEase plugin before 1.1.0 took another song's lyrics) is never used again.
    let providers = host.lyrics_plugin_versions();
    if providers.is_empty() {
        return Ok(None);
    }
    forget_unversioned_plugin_lyrics(library);
    // Each part in JSON, so no two songs share a key ("a:b" + "c" is not "a" + "b:c").
    let key = format!(
        "plugin-lyrics:{}",
        serde_json::to_string(&(
            &providers,
            &track.artist,
            &track.title,
            &track.album,
            track.duration.round() as i64
        ))?
    );
    if let Some(hit) = cached::<Option<Lyrics>>(library, &key)? {
        return Ok(hit);
    }
    // A failure is not an answer: nothing is kept, and the next play asks again.
    let found = match host.lyrics(track) {
        Ok(found) => found,
        Err(problem) => {
            crate::logfile::warn(format!("Lyrics plugins: {problem:#}"));
            return Ok(None);
        }
    };
    let found = found.and_then(from_plugin);
    remember(
        library,
        &key,
        &found,
        if found.is_some() { 30 * 86400 } else { 86400 },
    )?;
    Ok(found)
}

/// A plugin's lyrics, as Needle shows them.
fn from_plugin(found: crate::plugins::PluginLyrics) -> Option<Lyrics> {
    if found.instrumental {
        return Some(Lyrics {
            lines: vec![],
            plain: String::new(),
            instrumental: true,
            source: LyricsSource::Plugin,
            provider: found.provider,
        });
    }
    Lyrics::from_text(&found.text, LyricsSource::Plugin).map(|mut l| {
        l.provider = found.provider;
        l
    })
}

/// LRCLIB's lyrics for `track`, kept a month (a week when it has none).
fn lrclib(library: &Library, track: &Track) -> Result<Option<Lyrics>> {
    lrclib_from(library, track, "https://lrclib.net", true)
}

/// Test builds only (the `test-hooks` feature): the address of a fake LRCLIB (it answers
/// `{base}/api/get` as LRCLIB does).
#[cfg(all(feature = "test-hooks", not(test)))]
static TEST_LYRICS: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

// The app hook spans worker threads. In unit tests the fake is used synchronously
// and must never redirect another test's lookups, even on an assertion failure.
#[cfg(all(feature = "test-hooks", test))]
std::thread_local! {
    static TEST_LYRICS: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Point the lyrics lookup at a fake LRCLIB on the test machine (`base` such as
/// "http://10.0.2.2:8085"; `None` goes back to normal). While it is set, it is the ONLY place
/// lyrics are looked up (no LRCLIB, no lyrics plugin), whatever "Look up lyrics and artists"
/// says, and its answers are not kept. Only in a build made with the `test-hooks` feature; any
/// other build refuses with a plain line and holds none of it.
pub fn set_test_lyrics_server(base: Option<String>) -> Result<()> {
    #[cfg(feature = "test-hooks")]
    {
        let base = base
            .map(|b| b.trim().trim_end_matches('/').to_string())
            .filter(|b| !b.is_empty());
        if let Some(b) = &base
            && !(b.starts_with("http://") || b.starts_with("https://"))
        {
            bail!("The test lyrics server needs an http:// or https:// address");
        }
        #[cfg(not(test))]
        {
            *TEST_LYRICS.lock().unwrap_or_else(|e| e.into_inner()) = base;
        }
        #[cfg(test)]
        TEST_LYRICS.set(base);
        Ok(())
    }
    #[cfg(not(feature = "test-hooks"))]
    {
        let _ = base;
        bail!("This build has no test lyrics server: only test builds made with test-hooks do")
    }
}

fn test_lyrics_server() -> Option<String> {
    #[cfg(all(feature = "test-hooks", test))]
    {
        TEST_LYRICS.with_borrow(Clone::clone)
    }
    #[cfg(all(feature = "test-hooks", not(test)))]
    {
        TEST_LYRICS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    #[cfg(not(feature = "test-hooks"))]
    None
}

/// LRCLIB's (or a test build's fake's) lyrics for `track`; kept when `keep`.
fn lrclib_from(library: &Library, track: &Track, base: &str, keep: bool) -> Result<Option<Lyrics>> {
    let key = format!(
        "lrclib:{}:{}:{}:{:.0}",
        track.artist, track.title, track.album, track.duration
    );
    if keep && let Some(hit) = cached::<Option<Lyrics>>(library, &key)? {
        return Ok(hit);
    }
    #[cfg(feature = "test-hooks")]
    if !keep {
        crate::logfile::info(format!(
            "Lyrics asked of the test server {base} for {}",
            track.title
        ));
    }
    // A length not known (a source's item that did not say): never `duration=0` (LRCLIB
    // refuses it, 400): its search by title and artist, the first answer that is this song
    // (timed ones first).
    let known_length = track.duration >= 1.;
    let duration = format!("{:.0}", track.duration);
    let request = if known_length {
        client()?.get(format!("{base}/api/get")).query(&[
            ("artist_name", track.artist.as_str()),
            ("track_name", track.title.as_str()),
            ("album_name", track.album.as_str()),
            ("duration", duration.as_str()),
        ])
    } else {
        client()?.get(format!("{base}/api/search")).query(&[
            ("artist_name", track.artist.as_str()),
            ("track_name", track.title.as_str()),
        ])
    };
    let response = request.send()?;
    // Not found, or refused for what was asked (a 4xx): no lyrics there; kept as a miss, so
    // it is not asked again and again.
    let found = if response.status().is_client_error() {
        if response.status() != reqwest::StatusCode::NOT_FOUND {
            crate::logfile::warn(format!(
                "LRCLIB refused the lookup of {} ({}): kept as no lyrics",
                track.title,
                response.status()
            ));
        }
        None
    } else {
        let value = response.error_for_status()?.json::<Value>()?;
        if known_length {
            // LRCLIB's `get` looks the song up by its names: what it gives must be that song.
            if lrclib_fits(&value, track) {
                lrclib_parse(&value)
            } else {
                None
            }
        } else {
            let answers = value.as_array().cloned().unwrap_or_default();
            let fitting = || answers.iter().filter(|a| lrclib_fits(a, track));
            fitting()
                .find(|a| {
                    a["syncedLyrics"]
                        .as_str()
                        .is_some_and(|s| !s.trim().is_empty())
                })
                .or_else(|| fitting().next())
                .and_then(lrclib_parse)
        }
    };
    if keep {
        remember(
            library,
            &key,
            &found,
            if found.is_some() { 30 * 86400 } else { WEEK },
        )?;
    }
    Ok(found)
}

fn download_image(url: &str, destination: &Path) -> Result<()> {
    let url = reqwest::Url::parse(url)?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        bail!("Artwork requires an HTTPS address without embedded credentials");
    }
    let response = crate::integrations::image_client()?
        .get(url)
        .send()?
        .error_for_status()?;
    if !response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|s| s.starts_with("image/"))
    {
        bail!("The image service did not return an image");
    }
    let mut bytes = vec![];
    response.take(IMAGE_LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > IMAGE_LIMIT {
        bail!("Image exceeds 12 MB");
    }
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Each picture its own part file: an artist's photo, logo, and wide picture are fetched at
    // the same time, and one shared part file mixed them up.
    let kind = destination
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("img");
    let partial = destination.with_extension(format!("{kind}.part"));
    std::fs::write(&partial, bytes)?;
    std::fs::rename(partial, destination)?;
    Ok(())
}

/// A photo of the artist: one someone chose, else one in the artist's own folder, else one
/// cached under `artwork/artists`. Online lookups use MusicBrainz (the artist's id from the
/// tags, or a search), then the artist's Wikidata image on Wikimedia Commons.
pub fn artist_image(library: &Library, name: &str, online: bool) -> Result<Option<PathBuf>> {
    if name.trim().is_empty() {
        return Ok(None);
    }
    if let Some(chosen) = pictures::own_picture(library, name, ArtistPicture::Photo)
        .or_else(|| pictures::folder_picture(library, name, ArtistPicture::Photo))
    {
        return Ok(Some(chosen));
    }
    let file = library
        .directory
        .join("artwork")
        .join("artists")
        .join(format!(
            "{}.img",
            blake3::hash(name.to_lowercase().as_bytes()).to_hex()
        ));
    if file.is_file() {
        return Ok(Some(file));
    }
    if !online {
        return Ok(None);
    }
    let key = format!("artist-image:{}", name.to_lowercase());
    if cached::<bool>(library, &key)?.is_some() {
        return Ok(None);
    }
    let url = find_artist_image(library, name)?;
    match url {
        Some(url) => {
            download_image(&url, &file)?;
            Ok(Some(file))
        }
        None => {
            remember(library, &key, &false, WEEK * 4)?;
            Ok(None)
        }
    }
}

/// The artist's MusicBrainz id, kept three months (a week when none matched).
fn musicbrainz_artist_kept(library: &Library, name: &str) -> Result<Option<String>> {
    // One search for an artist even when the photo, logo, and picture ask at once.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let key = format!("mb-artist:{}", name.to_lowercase());
    if let Some(hit) = cached::<Option<String>>(library, &key)? {
        return Ok(hit);
    }
    // The tags often know the artist's id: then no search, and no wrong namesake.
    if let Some(id) = tagged_artist_id(library, name)? {
        remember(library, &key, &Some(id.clone()), WEEK * 13)?;
        return Ok(Some(id));
    }
    let found = musicbrainz_artist(name)?;
    remember(
        library,
        &key,
        &found,
        if found.is_some() { WEEK * 13 } else { WEEK },
    )?;
    Ok(found)
}

/// The artist's MusicBrainz id as a song's tags give it (MUSICBRAINZ_ARTISTID for a song the
/// artist alone is credited on, or MUSICBRAINZ_ALBUMARTISTID for an album of theirs).
fn tagged_artist_id(library: &Library, name: &str) -> Result<Option<String>> {
    let db = library.connection()?;
    Ok(db
        .query_row(
            "SELECT coalesce(
                (SELECT json_extract(data,'$.musicbrainz_artist_id') FROM tracks
                 WHERE artist=?1 COLLATE NOCASE AND json_extract(data,'$.musicbrainz_artist_id') IS NOT NULL LIMIT 1),
                (SELECT json_extract(data,'$.musicbrainz_album_artist_id') FROM tracks
                 WHERE album_artist=?1 COLLATE NOCASE AND json_extract(data,'$.musicbrainz_album_artist_id') IS NOT NULL LIMIT 1))",
            [name.trim()],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten())
}

/// The artist's MusicBrainz id: a close match by name, or by one of their other names (a
/// group's name in Hangul, say).
fn musicbrainz_artist(name: &str) -> Result<Option<String>> {
    let query = format!(
        "artist:\"{}\"",
        name.replace('\\', "\\\\").replace('"', "\\\"")
    );
    let search = musicbrainz_get("artist/", &[("query", query.as_str()), ("limit", "3")])?;
    let same = |n: &str| n.to_lowercase() == name.to_lowercase();
    Ok(search["artists"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|a| {
            a["score"].as_i64().unwrap_or(0) >= 90
                && (a["name"].as_str().is_some_and(same)
                    || a["aliases"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|alias| alias["name"].as_str().is_some_and(same)))
        })
        .and_then(|a| a["id"].as_str())
        .map(String::from))
}

/// Whether picture bytes move: an animated WebP, or a GIF of more than one frame.
fn moves(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() > 20
        && &bytes[0..4] == b"RIFF"
        && &bytes[8..12] == b"WEBP"
        && &bytes[12..16] == b"VP8X"
        && bytes[20] & 0x02 != 0
    {
        return Some("webp");
    }
    (bytes.starts_with(b"GIF8")
        && bytes
            .windows(3)
            .filter(|w| *w == [0x21, 0xF9, 0x04])
            .nth(1)
            .is_some())
    .then_some("gif")
}

/// One cover per album. A song without an album has its own.
pub(crate) fn server_moving_cover_key(track: &Track) -> Option<String> {
    let (plugin, id) = track.source()?;
    Some(if track.album.is_empty() {
        format!("{plugin}/{id}")
    } else {
        format!(
            "{plugin}/{}/{}",
            track.album_artist.to_lowercase(),
            track.album.to_lowercase()
        )
    })
}

fn server_moving_base(library: &Library, key: &str) -> PathBuf {
    let folder = library.directory.join("artwork").join("moving");
    forget_old_still_marks(&folder);
    folder.join(&blake3::hash(key.as_bytes()).to_hex()[..32])
}

/// Where a music server's moving cover for this song's album is kept, without its
/// extension, and whether it was looked for already: `(base, found)`. `found` is the kept
/// picture, or `None` when the server's cover was still (or not looked for yet).
fn server_moving_kept(
    library: &Library,
    track: &Track,
) -> Option<(PathBuf, Option<PathBuf>, bool)> {
    let base = server_moving_base(library, &server_moving_cover_key(track)?);
    let found = ["webp", "gif"]
        .iter()
        .map(|kind| base.with_extension(kind))
        .find(|p| p.is_file());
    // A still cover is asked for again after a week: the server's cover may have changed.
    let still_lately = std::fs::metadata(base.with_extension("still"))
        .and_then(|m| m.modified())
        .is_ok_and(|at| {
            at.elapsed()
                .is_ok_and(|age| age < std::time::Duration::from_secs(7 * 86_400))
        });
    let known = found.is_some() || still_lately;
    Some((base, found, known))
}

/// "Still" marks made before Needle asked by the album's id (a song's id often gives the
/// still picture inside the file) are forgotten once, so those albums are asked again now,
/// not a week later. A small file in the folder says it was done.
fn forget_old_still_marks(folder: &Path) {
    static DONE: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
    let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    if done.iter().any(|f| f == folder) {
        return;
    }
    done.push(folder.to_path_buf());
    let marker = folder.join("asked-by-album");
    if marker.is_file() {
        return;
    }
    if !folder.is_dir() {
        let _ = std::fs::create_dir_all(folder);
        let _ = std::fs::write(&marker, b"");
        return;
    }
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.path().extension().is_some_and(|e| e == "still") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let _ = std::fs::write(&marker, b"");
}

/// A music server song's moving cover: its album's cover as the server keeps it (not the
/// smaller still copy Needle shows elsewhere), when that is an animated WebP or GIF. Asked
/// once per album and kept; a still cover is remembered as still. This waits for the
/// network the first time, so call it off the main thread.
pub fn fetch_server_moving_cover(library: &Library, track: &Track) -> Option<PathBuf> {
    let (base, found, known) = server_moving_kept(library, track)?;
    if known {
        return found;
    }
    // The still cover may be the moving picture already (Navidrome gives a moving WebP
    // whole, even when a smaller copy is asked for): use that file, with no second download.
    if let Some(kept) = keep_moving_still_cover(library, track) {
        return Some(kept);
    }
    let (plugin, id) = track.source()?;
    if plugin != crate::subsonic::ID {
        return None;
    }
    // The album's own picture first (a moving one lives in the album's folder), else the
    // song's.
    let server = crate::subsonic::Subsonic::new(library.clone());
    let link = server
        .original_album_cover(&id)
        .or_else(|_| server.original_cover(&id))
        .ok()?;
    let bytes = (|| -> Result<Vec<u8>> {
        let response = crate::integrations::client()?
            .get(&link)
            .timeout(std::time::Duration::from_secs(20))
            .send()?
            .error_for_status()?;
        let mut bytes = vec![];
        response.take(40 * 1024 * 1024).read_to_end(&mut bytes)?;
        Ok(bytes)
    })();
    let folder = base.parent()?;
    std::fs::create_dir_all(folder).ok()?;
    match bytes {
        Ok(bytes) => match moves(&bytes) {
            Some(kind) => {
                let path = base.with_extension(kind);
                std::fs::write(&path, &bytes).ok()?;
                Some(path)
            }
            None => {
                let _ = std::fs::write(base.with_extension("still"), b"");
                None
            }
        },
        // No answer now (offline, say): ask again another time.
        Err(_) => None,
    }
}

/// Forget a music server song's album's moving cover, and that it was looked for, so it is
/// asked for again (Refresh everything).
pub fn forget_server_moving_cover(library: &Library, track: &Track) {
    if let Some(key) = server_moving_cover_key(track) {
        forget_server_moving_cover_by_key(library, &key);
    }
}

pub(crate) fn forget_server_moving_cover_by_key(library: &Library, key: &str) {
    let base = server_moving_base(library, key);
    for kind in ["webp", "gif", "still"] {
        let _ = std::fs::remove_file(base.with_extension(kind));
    }
}

/// When a music server song's still cover is itself a moving picture, keep it as the album's
/// moving cover too: the same file (a hard link, so no second copy where the system allows
/// one, else a copy). Returns the moving cover's path.
pub fn keep_moving_still_cover(library: &Library, track: &Track) -> Option<PathBuf> {
    let artwork = PathBuf::from(track.artwork.as_deref()?);
    let mut file = std::fs::File::open(&artwork).ok()?;
    // Most covers are JPEG or PNG: a look at the first bytes is enough to pass them by.
    let mut head = [0u8; 16];
    file.read_exact(&mut head).ok()?;
    let webp = &head[0..4] == b"RIFF" && &head[8..12] == b"WEBP";
    if !webp && !head.starts_with(b"GIF8") {
        return None;
    }
    let mut bytes = head.to_vec();
    file.take(60 * 1024 * 1024).read_to_end(&mut bytes).ok()?;
    let kind = moves(&bytes)?;
    let (base, _, _) = server_moving_kept(library, track)?;
    std::fs::create_dir_all(base.parent()?).ok()?;
    let path = base.with_extension(kind);
    if !path.is_file() && std::fs::hard_link(&artwork, &path).is_err() {
        std::fs::copy(&artwork, &path).ok()?;
    }
    let _ = std::fs::remove_file(base.with_extension("still"));
    Some(path)
}

/// A music server song's moving cover if it was fetched already, and whether it was looked
/// for: `(picture, looked)`. Never waits for the network.
pub fn server_moving_cover_kept(library: &Library, track: &Track) -> (Option<PathBuf>, bool) {
    server_moving_kept(library, track).map_or((None, true), |(_, found, known)| (found, known))
}

/// Whether a picture moves: an animated WebP, or a GIF of more than one frame. A still WebP
/// or GIF (a plain cover) does not.
pub fn is_animated_image(path: &Path) -> bool {
    let kind = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_lowercase();
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    match kind.as_str() {
        // RIFF....WEBPVP8X, whose flags (byte 20) mark an animation.
        "webp" => {
            let mut head = [0u8; 21];
            file.read_exact(&mut head).is_ok()
                && &head[0..4] == b"RIFF"
                && &head[8..12] == b"WEBP"
                && &head[12..16] == b"VP8X"
                && head[20] & 0x02 != 0
        }
        // Each frame of a moving GIF has its own graphic control block (21 F9 04).
        "gif" => {
            let mut bytes = vec![];
            file.take(60 * 1024 * 1024).read_to_end(&mut bytes).is_ok()
                && bytes.starts_with(b"GIF8")
                && bytes
                    .windows(3)
                    .filter(|w| *w == [0x21, 0xF9, 0x04])
                    .nth(1)
                    .is_some()
        }
        _ => false,
    }
}

/// A moving cover beside a song's file: a short video, such as `cover.mp4` or `animated.mov`,
/// as some downloads of Apple Music's moving covers are saved, or a moving picture
/// (`cover.webp` or `cover.gif` that is animated). A video comes first when there are both.
pub fn animated_cover(library: &Library, track: &Track) -> Option<PathBuf> {
    moving_cover(library, track, true)
}

/// A moving picture beside a song's file (an animated `cover.webp` or `cover.gif`), for an
/// app that shows pictures but plays no video.
pub fn animated_picture(library: &Library, track: &Track) -> Option<PathBuf> {
    moving_cover(library, track, false)
}

fn moving_cover(library: &Library, track: &Track, with_videos: bool) -> Option<PathBuf> {
    // A music server's song: the moving cover fetched from the server, if it was.
    if track.source().is_some() {
        return server_moving_cover_kept(library, track).0;
    }
    if track.path.starts_with("http") {
        return None;
    }
    let folder = Path::new(track.file_path()).parent()?;
    let names = ["cover", "animated", "folder", "front", "album", "motion"];
    let videos = ["mp4", "m4v", "mov"];
    let pictures = ["webp", "gif"];
    let mut found: Vec<(bool, PathBuf)> = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter_map(|p| {
            let stem = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_lowercase();
            let kind = p
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_lowercase();
            // A moving cover is a short loop, not a whole music video.
            let small = std::fs::metadata(&p).is_ok_and(|m| m.len() <= 60 * 1024 * 1024);
            if !names.contains(&stem.as_str()) || !small {
                return None;
            }
            if with_videos && videos.contains(&kind.as_str()) {
                Some((true, p))
            } else if pictures.contains(&kind.as_str()) && is_animated_image(&p) {
                Some((false, p))
            } else {
                None
            }
        })
        .collect();
    // Videos first, then by name, so the choice does not depend on the folder's order.
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let video = found.into_iter().next()?.1;
    // Only a folder of one album: in a folder of many (an iPhone's own, say) one cover.mp4
    // would be every song's.
    let inside = format!("{}/", folder.to_string_lossy());
    let length = inside.chars().count() as i64;
    let albums: i64 = library
        .connection()
        .ok()?
        .query_row(
            "SELECT COUNT(DISTINCT album COLLATE NOCASE) FROM tracks
             WHERE substr(path, 1, ?2) = ?1 AND instr(substr(path, ?2 + 1), '/') = 0 AND album != ''",
            params![inside, length],
            |r| r.get(0),
        )
        .ok()?;
    (albums <= 1).then_some(video)
}

/// One fanart.tv lookup at a time: an artist page asks for the logo and the picture together,
/// and the second then finds the first's answer kept.
static FANART: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Forgets fanart.tv's kept answers, so a new key (or none) is asked with at once: a refused
/// key's "nothing" was kept a day.
pub fn forget_fanart(library: &Library) -> Result<()> {
    library
        .connection()?
        .execute("DELETE FROM cache WHERE key LIKE 'fanart:%'", [])?;
    Ok(())
}

/// A web error without its address: fanart.tv's carries the key.
fn without_address(error: reqwest::Error) -> anyhow::Error {
    anyhow::anyhow!("{}", error.without_url())
}

fn fanart_kept(name: &str) -> String {
    format!("fanart:{}", name.to_lowercase())
}

/// What fanart.tv has for an artist, when online lookups are on and there is a fanart.tv key:
/// its answer, kept a month (nothing, also kept a month, when it does not know the artist; a
/// day when it refused the key).
fn fanart(library: &Library, name: &str, online: bool) -> Result<Option<Value>> {
    let Some(key) = online.then(crate::integrations::fanart_key).flatten() else {
        return Ok(None);
    };
    let remembered = fanart_kept(name);
    if let Some(hit) = cached::<Value>(library, &remembered)? {
        return Ok((!hit.is_null()).then_some(hit));
    }
    let _one = FANART.lock().unwrap_or_else(|e| e.into_inner());
    // Asked by another page while this one waited.
    if let Some(hit) = cached::<Value>(library, &remembered)? {
        return Ok((!hit.is_null()).then_some(hit));
    }
    let found = match musicbrainz_artist_kept(library, name)? {
        Some(id) => {
            let response = client()?
                .get(format!("https://webservice.fanart.tv/v3/music/{id}"))
                .query(&[("api_key", key.as_str())])
                .send()
                .map_err(without_address)?;
            match response.status().as_u16() {
                404 => Value::Null,
                status @ (401 | 403) => {
                    remember(library, &remembered, &Value::Null, 86400)?;
                    bail!("fanart.tv refused the key ({status})");
                }
                _ => response
                    .error_for_status()
                    .map_err(without_address)?
                    .json()
                    .map_err(without_address)?,
            }
        }
        None => Value::Null,
    };
    crate::logfile::info(format!(
        "fanart.tv for {name}: {}",
        if found.is_null() { "nothing" } else { "found" }
    ));
    remember(library, &remembered, &found, WEEK * 4)?;
    Ok((!found.is_null()).then_some(found))
}

/// One of fanart.tv's pictures of an artist, chosen by `pick`, kept beside their photo.
fn fanart_picture(
    library: &Library,
    name: &str,
    online: bool,
    kind: &str,
    pick: fn(&Value) -> Option<String>,
) -> Result<Option<PathBuf>> {
    let may_ask = online && crate::integrations::fanart_key().is_some();
    picture_in_order(library, name, online, may_ask, kind, pick)
}

/// An artist's wide picture or logo, in this order: the listener's choice; fanart.tv's while
/// Needle `may_ask` it (online lookups on, a key set); the one in the artist's folder.
fn picture_in_order(
    library: &Library,
    name: &str,
    online: bool,
    may_ask: bool,
    kind: &str,
    pick: fn(&Value) -> Option<String>,
) -> Result<Option<PathBuf>> {
    if name.trim().is_empty() {
        return Ok(None);
    }
    let picture = if kind == "logo" {
        ArtistPicture::Logo
    } else {
        ArtistPicture::Banner
    };
    // The listener's own choice for this artist comes first, always.
    if let Some(chosen) = pictures::own_picture(library, name, picture) {
        return Ok(Some(chosen));
    }
    let folder = || pictures::folder_picture(library, name, picture);
    let file = pictures::kept_file(library, name, picture);
    let kept = file.is_file();
    // Then fanart.tv's, while Needle may ask it; a picture in the artist's folder only when it
    // may not, or when fanart.tv has none.
    if !may_ask {
        return Ok(folder().or_else(|| kept.then_some(file)));
    }
    // The one kept, while fanart.tv's answer is fresh; with a new answer (each month) the
    // choice is made again, so a newer picture comes in.
    let fresh = cached::<Value>(library, &fanart_kept(name))?.is_some();
    if kept && fresh {
        return Ok(Some(file));
    }
    let data = match fanart(library, name, online) {
        Ok(data) => data,
        Err(problem) if kept => {
            crate::logfile::warn(format!("fanart.tv for {name}: {problem:#}"));
            return Ok(Some(file));
        }
        Err(problem) => match folder() {
            Some(found) => {
                crate::logfile::warn(format!("fanart.tv for {name}: {problem:#}"));
                return Ok(Some(found));
            }
            None => return Err(problem),
        },
    };
    let Some(url) = data.as_ref().and_then(pick) else {
        return Ok(kept.then_some(file).or_else(folder));
    };
    // fanart.tv's answers can give its pictures as http://: the same, over https.
    let url = match url.strip_prefix("http://assets.fanart.tv/") {
        Some(rest) => format!("https://assets.fanart.tv/{rest}"),
        None => url,
    };
    // Only fanart.tv's own pictures are fetched.
    if !url.starts_with("https://assets.fanart.tv/") {
        bail!("fanart.tv gave a picture from elsewhere");
    }
    download_image(&url, &file)?;
    Ok(Some(file))
}

/// An artist's logo, with a clear background, from fanart.tv.
pub fn artist_logo(library: &Library, name: &str, online: bool) -> Result<Option<PathBuf>> {
    fanart_picture(library, name, online, "logo", best_logo)
}

/// A wide picture of an artist, for the top of their page, from fanart.tv: its newest
/// background, or else its newest photo. Looked at again each month, with fanart.tv's answer.
pub fn artist_banner(library: &Library, name: &str, online: bool) -> Result<Option<PathBuf>> {
    let found = fanart_picture(library, name, online, "banner", best_banner)?;
    // The one chosen before pictures were dated (the last one fanart.tv listed) goes.
    if let Some(file) = &found {
        let _ = std::fs::remove_file(file.with_extension("wide"));
    }
    Ok(found)
}

/// The most liked of fanart.tv's pictures of one kind; in English or with no language first.
fn best_of(data: &Value, kind: &str) -> Option<String> {
    let mut found: Vec<&Value> = data[kind].as_array().into_iter().flatten().collect();
    let likes = |v: &Value| {
        v["likes"]
            .as_str()
            .and_then(|n| n.parse::<i64>().ok())
            .unwrap_or(0)
    };
    let english = |v: &Value| matches!(v["lang"].as_str(), Some("en" | "" | "00") | None);
    found.sort_by_key(|v| (!english(v), -likes(v)));
    found
        .first()
        .and_then(|v| v["url"].as_str())
        .map(String::from)
}

/// The logo to show from fanart.tv's answer: the high-definition ones first.
fn best_logo(data: &Value) -> Option<String> {
    best_of(data, "hdmusiclogo").or_else(|| best_of(data, "musiclogo"))
}

/// The newest of fanart.tv's pictures of one kind, by `picture_date`; the one uploaded last
/// when none can be dated.
fn newest_of(data: &Value, kind: &str) -> Option<String> {
    let id = |v: &Value| {
        v["id"]
            .as_str()
            .and_then(|n| n.parse::<i64>().ok())
            .or_else(|| v["id"].as_i64())
            .unwrap_or(0)
    };
    data[kind]
        .as_array()
        .into_iter()
        .flatten()
        .max_by_key(|v| (picture_date(v).unwrap_or(0), id(v)))
        .and_then(|v| v["url"].as_str())
        .map(String::from)
}

/// How much older than its upload a picture without a photo date counts as. Pictures reach
/// fanart.tv months after they come out (and old ones years later), so a photo with a date
/// beats one without, unless that one was uploaded more than a year after it.
const UNDATED_AGE: i64 = 365 * 86_400;

/// About when one of fanart.tv's pictures is from (Unix seconds). fanart.tv keeps no date for
/// a picture, so this is when the photo was first posted, from the link it was copied from
/// (`copyright_link`), or else a year before it was uploaded to fanart.tv, from its file name.
fn picture_date(picture: &Value) -> Option<i64> {
    let now = chrono::Utc::now().timestamp() + 86_400;
    // Nothing before 2010 or in the future: such a "date" was misread.
    let real = |t: i64| (1_262_304_000..now).contains(&t).then_some(t);
    picture["copyright_link"]
        .as_str()
        .and_then(posted_at)
        .and_then(real)
        .or_else(|| {
            picture["url"]
                .as_str()
                .and_then(uploaded_at)
                .and_then(real)
                .map(|t| t - UNDATED_AGE)
        })
}

/// When a photo was first posted, from its link:
/// - Twitter and X: the picture's name is its id in base64, and the id holds the time.
/// - A year folder, then a month folder, as WordPress and many picture sites keep them:
///   `/wp-content/uploads/2021/11/`, `/kpics/2026/02/`.
/// - File names that start with the date, as Korean photo sites name them: `251201-...`.
fn posted_at(link: &str) -> Option<i64> {
    let day = |year: i32, month: u32, date: u32| {
        chrono::NaiveDate::from_ymd_opt(year, month, date)
            .and_then(|d| d.and_hms_opt(12, 0, 0))
            .map(|t| t.and_utc().timestamp())
    };
    let digits = |text: &str| !text.is_empty() && text.chars().all(|c| c.is_ascii_digit());
    if let Some(rest) = link.split("pbs.twimg.com/media/").nth(1) {
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            .collect();
        let bits = name.chars().take(11).try_fold(0u128, |all, c| {
            let n = match c {
                'A'..='Z' => c as u32 - 'A' as u32,
                'a'..='z' => c as u32 - 'a' as u32 + 26,
                '0'..='9' => c as u32 - '0' as u32 + 52,
                '-' => 62,
                _ => 63,
            };
            Some((all << 6) | n as u128)
        });
        if let Some(bits) = bits.filter(|_| name.len() == 15) {
            // 11 letters hold 66 bits; the id is the first 64. Its time is in milliseconds
            // since Twitter's own start (2010-11-04).
            let id = (bits >> 2) as u64;
            return Some((((id >> 22) + 1_288_834_974_657) / 1000) as i64);
        }
    }
    let path = link.split(['?', '#']).next()?;
    let parts: Vec<&str> = path.split('/').collect();
    for pair in parts.windows(2) {
        if let [year, month] = pair
            && year.len() == 4
            && month.len() == 2
            && digits(year)
            && digits(month)
            && year.starts_with("20")
            && let Some(date) = day(year.parse().ok()?, month.parse().ok()?, 1)
        {
            return Some(date);
        }
    }
    let file = parts.last()?;
    let (start, after) = (file.get(..6)?, file.get(6..7)?);
    if digits(start) && matches!(after, "-" | "_") {
        let n = |i: usize| start[i..i + 2].parse::<u32>().ok();
        return day(2000 + n(0)? as i32, n(2)?, n(4)?);
    }
    None
}

/// When a picture was uploaded to fanart.tv: its file name ends in a PHP `uniqid`, whose first
/// eight hex digits are the time (`ive-61a7f2f0dcee2.jpg`).
fn uploaded_at(url: &str) -> Option<i64> {
    let stem = url.rsplit('/').next()?.split('.').next()?;
    let id = stem.rsplit('-').next()?;
    if id.len() != 13 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    i64::from_str_radix(&id[..8], 16).ok()
}

/// The picture for the top of the page: the newest wide background, then the newest photo.
fn best_banner(data: &Value) -> Option<String> {
    newest_of(data, "artistbackground").or_else(|| newest_of(data, "artistthumb"))
}

fn find_artist_image(library: &Library, name: &str) -> Result<Option<String>> {
    let Some(id) = musicbrainz_artist_kept(library, name)? else {
        return Ok(None);
    };
    let detail = musicbrainz_get(&format!("artist/{id}"), &[("inc", "url-rels")])?;
    let relations = detail["relations"].as_array().cloned().unwrap_or_default();
    let url = |kind: &str| {
        relations
            .iter()
            .find(|r| r["type"].as_str() == Some(kind))
            .and_then(|r| r["url"]["resource"].as_str())
            .map(String::from)
    };
    let commons_file =
        if let Some(image) = url("image").filter(|u| u.contains("commons.wikimedia.org")) {
            image.rsplit("File:").next().map(String::from)
        } else if let Some(wikidata) = url("wikidata") {
            let entity = wikidata.rsplit('/').next().unwrap_or_default().to_string();
            let data: Value = client()?
                .get("https://www.wikidata.org/w/api.php")
                .query(&[
                    ("action", "wbgetclaims"),
                    ("entity", entity.as_str()),
                    ("property", "P18"),
                    ("format", "json"),
                ])
                .send()?
                .error_for_status()?
                .json()?;
            data["claims"]["P18"][0]["mainsnak"]["datavalue"]["value"]
                .as_str()
                .map(String::from)
        } else {
            None
        };
    Ok(commons_file.map(|file| {
        format!(
            "https://commons.wikimedia.org/w/index.php?title=Special:FilePath/{}&width=600",
            file.replace(' ', "_")
        )
    }))
}

/// Find a front cover on the Cover Art Archive for tracks that have none, and apply it to every
/// track of the same album. Returns the number of tracks updated.
pub fn fetch_album_art(library: &Library, track: &Track) -> Result<usize> {
    if track.album.trim().is_empty() {
        return Ok(0);
    }
    let artist = if track.album_artist.is_empty() {
        &track.artist
    } else {
        &track.album_artist
    };
    let key = format!(
        "album-art:{}:{}",
        artist.to_lowercase(),
        track.album.to_lowercase()
    );
    if cached::<bool>(library, &key)?.is_some() {
        return Ok(0);
    }
    let escape = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let query = format!(
        "release:\"{}\" AND artist:\"{}\"",
        escape(&track.album),
        escape(artist)
    );
    let search = musicbrainz_get("release/", &[("query", query.as_str()), ("limit", "5")])?;
    let mut releases: Vec<&Value> = search["releases"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["score"].as_i64().unwrap_or(0) >= 90)
        .collect();
    // Releases that say they have front art first.
    releases.sort_by_key(|r| r["cover-art-archive"]["front"].as_bool() != Some(true));
    for release in releases {
        let id = release["id"].as_str().unwrap_or_default();
        let Ok(uuid) = uuid::Uuid::parse_str(id) else {
            continue;
        };
        let file = library
            .directory
            .join("artwork")
            .join(format!("caa-{uuid}.jpg"));
        if !file.is_file()
            && download_image(
                &format!("https://coverartarchive.org/release/{uuid}/front-500"),
                &file,
            )
            .is_err()
        {
            continue;
        }
        let path = file.to_string_lossy().to_string();
        let mut updated = 0;
        for mut sibling in library.search(&format!(
            "album_artist = {} and album = {}",
            crate::query::quote(artist),
            crate::query::quote(&track.album)
        ))? {
            if sibling.artwork.is_none() {
                sibling.artwork = Some(path.clone());
                library.upsert(&sibling)?;
                updated += 1;
            }
        }
        return Ok(updated.max(usize::from(track.artwork.is_none())));
    }
    remember(library, &key, &false, WEEK * 4)?;
    Ok(0)
}

#[cfg(test)]
mod tests {

    /// A server song whose still cover is already a moving picture: that file is its
    /// album's moving cover too, with no second download (no server is even set up here).
    #[test]
    fn a_moving_still_cover_is_the_moving_cover_too() {
        let dir = tempfile::tempdir().unwrap();
        let library = crate::database::Library::open(dir.path()).unwrap();
        let mut bytes = b"RIFF\0\0\0\0WEBPVP8X".to_vec();
        bytes.extend_from_slice(&[10, 0, 0, 0, 0x12, 0, 0, 0]);
        bytes.resize(400, 7);
        let cover = dir.path().join("artwork").join("cover.img");
        std::fs::write(&cover, &bytes).unwrap();
        let track = crate::model::Track {
            path: "source://subsonic/s1".into(),
            album: "Get Up".into(),
            album_artist: "NewJeans".into(),
            artwork: Some(cover.to_string_lossy().into()),
            ..Default::default()
        };
        let moving = super::fetch_server_moving_cover(&library, &track).unwrap();
        assert_eq!(moving.extension().unwrap(), "webp");
        assert_eq!(std::fs::read(&moving).unwrap(), bytes);
        assert_eq!(
            super::server_moving_cover_kept(&library, &track),
            (Some(moving), true)
        );
        // A still JPEG cover is not a moving one.
        let jpeg = dir.path().join("artwork").join("still.img");
        std::fs::write(&jpeg, b"\xFF\xD8\xFF\xE0 still picture").unwrap();
        let other = crate::model::Track {
            path: "source://subsonic/s2".into(),
            album: "Plain".into(),
            artwork: Some(jpeg.to_string_lossy().into()),
            ..Default::default()
        };
        assert_eq!(super::keep_moving_still_cover(&library, &other), None);
    }

    /// An animated WebP and a GIF of two frames move; a still WebP, a GIF of one frame, and
    /// a picture of another kind do not.
    #[test]
    fn moving_pictures_are_told_from_still_ones() {
        let dir = tempfile::tempdir().unwrap();
        let webp = |flags: u8| {
            let mut b = b"RIFF\0\0\0\0WEBPVP8X".to_vec();
            b.extend_from_slice(&[10, 0, 0, 0, flags, 0, 0, 0]);
            b
        };
        let write = |name: &str, bytes: &[u8]| {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        let frame = [0x21u8, 0xF9, 0x04, 0, 0, 0, 0, 0, 0x2C];
        let mut two = b"GIF89a".to_vec();
        two.extend_from_slice(&frame);
        two.extend_from_slice(&frame);
        let mut one = b"GIF89a".to_vec();
        one.extend_from_slice(&frame);
        assert!(super::is_animated_image(&write("moving.webp", &webp(0x02))));
        assert!(!super::is_animated_image(&write("still.webp", &webp(0x10))));
        assert!(!super::is_animated_image(&write(
            "plain.webp",
            b"RIFF\0\0\0\0WEBPVP8 "
        )));
        assert!(super::is_animated_image(&write("moving.gif", &two)));
        assert!(!super::is_animated_image(&write("still.gif", &one)));
        assert!(!super::is_animated_image(&write("cover.jpg", &two)));
    }

    #[test]
    fn the_best_logo_is_high_definition_english_and_liked() {
        let data = serde_json::json!({
            "musiclogo": [{ "url": "old", "lang": "en", "likes": "50" }],
            "hdmusiclogo": [
                { "url": "korean", "lang": "ko", "likes": "40" },
                { "url": "few", "lang": "en", "likes": "2" },
                { "url": "liked", "lang": "en", "likes": "9" },
            ],
        });
        assert_eq!(super::best_logo(&data).as_deref(), Some("liked"));
        let only_old = serde_json::json!({ "musiclogo": [{ "url": "old", "likes": "1" }] });
        assert_eq!(super::best_logo(&only_old).as_deref(), Some("old"));
        assert_eq!(super::best_logo(&serde_json::json!({})), None);
    }

    #[test]
    fn the_banner_is_the_newest_background_then_photo() {
        // As fanart.tv lists IVE's: all uploaded on one day, the photos posted months apart.
        let both = serde_json::json!({
            "artistthumb": [{ "id": "9", "url": "https://assets.fanart.tv/fanart/ive-69935e86c350f.jpg" }],
            "artistbackground": [
                { "id": "465470", "url": "december", "copyright_link": "https://legacy.kpopping.com/f4/0/251201-MAMA-Awards-2.jpeg" },
                { "id": "465482", "url": "august", "copyright_link": "https://pbs.twimg.com/media/GxqKZcyawAIF0Ff?format=jpg&name=4096x4096" },
                { "id": "465484", "url": "july", "copyright_link": "https://pbs.twimg.com/media/Gu6-afuXsAAfcPL?format=jpg&name=large" },
            ],
        });
        assert_eq!(super::best_banner(&both).as_deref(), Some("december"));
        let photo = serde_json::json!({ "artistthumb": [{ "id": "1", "url": "photo" }] });
        assert_eq!(super::best_banner(&photo).as_deref(), Some("photo"));
        // Undated: the one uploaded last (by its file name), then the last by id.
        let undated = serde_json::json!({ "artistbackground": [
            { "id": "3", "url": "https://assets.fanart.tv/fanart/a-61a7f2f0dcee2.jpg" },
            { "id": "2", "url": "https://assets.fanart.tv/fanart/a-69935e86c350f.jpg" },
            { "id": "1", "url": "https://assets.fanart.tv/fanart/a.jpg" },
        ]});
        assert!(
            super::best_banner(&undated)
                .unwrap()
                .ends_with("69935e86c350f.jpg")
        );
        // As aespa's: a photo posted in September 2025 beats one without a date that was
        // uploaded in March 2026 (from a 2024 page).
        let mixed = serde_json::json!({ "artistbackground": [
            { "id": "2", "url": "https://assets.fanart.tv/fanart/aespa-69a62480c0d2e.jpg", "copyright_link": "https://aespa-official.jp/aspect/wp-content/themes/hotmess2/img/slider/09.webp" },
            { "id": "1", "url": "dated", "copyright_link": "https://legacy.kpopping.com/1/2/250910-aespa.jpeg" },
        ]});
        assert_eq!(super::best_banner(&mixed).as_deref(), Some("dated"));
    }

    #[test]
    fn pictures_are_dated_by_where_they_were_posted() {
        let date = |t: i64| {
            chrono::DateTime::from_timestamp(t, 0)
                .unwrap()
                .date_naive()
                .to_string()
        };
        let posted = |link: &str| super::posted_at(link).map(date);
        assert_eq!(
            posted("https://pbs.twimg.com/media/GxqKZcyawAIF0Ff?format=jpg").as_deref(),
            Some("2025-08-06")
        );
        assert_eq!(
            posted("https://dbkpop.com/wp-content/uploads/2021/11/ive_eleven.jpg").as_deref(),
            Some("2021-11-01")
        );
        assert_eq!(
            posted("https://legacy.kpopping.com/98/5/251231-IVE-at-the-show.jpeg").as_deref(),
            Some("2025-12-31")
        );
        assert_eq!(
            posted("https://cdn.kpopping.com/kpics/2026/02/1771156810354-ds9qhe-0.jpg").as_deref(),
            Some("2026-02-01")
        );
        assert_eq!(
            posted("https://example.com/123456-photo.jpg"),
            None,
            "not a date"
        );
        assert_eq!(
            posted("https://example.com/2026/13/photo.jpg"),
            None,
            "no 13th month"
        );
        assert_eq!(posted("https://example.com/photo.jpg"), None);
        assert_eq!(
            super::uploaded_at("https://assets.fanart.tv/fanart/ive-61a7f2f0dcee2.jpg")
                .map(date)
                .as_deref(),
            Some("2021-12-01")
        );
        assert_eq!(
            super::uploaded_at("https://assets.fanart.tv/fanart/ive.jpg"),
            None
        );
    }
    use super::*;

    #[test]
    fn artwork_requires_https_without_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("image");
        for url in [
            "http://example.invalid/image",
            "https://user@example.invalid/image",
            "file:///image",
        ] {
            let error = download_image(url, &path).unwrap_err();
            assert!(error.to_string().contains("Artwork requires"));
        }
        assert!(!path.exists());
    }

    #[test]
    fn parses_lrc_with_repeats_offset_and_metadata() {
        let lines = parse_lrc(
            "[ar:Someone]\n[offset:500]\n[00:12.50][01:02.00]Chorus\n[00:05.00] First line\nnot timed\n",
        );
        assert_eq!(
            lines,
            vec![
                LyricLine::new(4.5, "First line"),
                LyricLine::new(12.0, "Chorus"),
                LyricLine::new(61.5, "Chorus"),
            ]
        );
    }

    #[test]
    fn reads_and_writes_word_timing() {
        let lines = parse_lrc(
            "[00:10.00]<00:10.00>Hold <00:10.50>on <00:11.25>tight<00:12.00>\n[00:13.00]plain line\n[00:20.00] Say <00:21.00>it\n",
        );
        assert_eq!(lines[0].text, "Hold on tight");
        let words: Vec<(f64, &str)> = lines[0]
            .words
            .iter()
            .map(|w| (w.time, w.text.as_str()))
            .collect();
        assert_eq!(
            words,
            vec![(10.0, "Hold "), (10.5, "on "), (11.25, "tight")]
        );
        assert!(lines[1].words.is_empty());
        assert_eq!(lines[1].text, "plain line");
        // An unstamped first word starts with the line.
        assert_eq!(lines[2].words[0].time, 20.0);
        assert_eq!(lines[2].text, "Say it");
        // The word being sung, and how far into it.
        assert_eq!(lines[0].word_at(9.0, 13.0), None);
        assert_eq!(lines[0].word_at(10.25, 13.0), Some((0, 0.5)));
        assert_eq!(lines[0].word_at(11.25, 13.0).unwrap().0, 2);
        // Writing and reading back gives the same thing.
        let text = to_lrc(&lines);
        assert!(text.starts_with(
            "[00:10.00]<00:10.00>Hold <00:10.50>on <00:11.25>tight\n[00:13.00]plain line\n"
        ));
        assert_eq!(parse_lrc(&text), lines);
        assert_eq!(format_stamp(59.999), "01:00.00");
        assert_eq!(format_stamp(83.456), "01:23.46");
        // A "<" that is not a stamp stays as text.
        assert_eq!(parse_lrc("[00:01.00]a <3 b")[0].text, "a <3 b");
        let mixed = parse_lrc("[00:01.00]<00:01.00>a <3 <00:02.00>b");
        assert_eq!(mixed[0].text, "a <3 b");
        assert_eq!(mixed[0].words.len(), 2);
    }

    #[test]
    fn finds_the_current_line() {
        let lyrics = Lyrics::from_text(
            "[00:01.00]a\n[00:03.00]b\n[00:07.00]c",
            LyricsSource::Sidecar,
        )
        .unwrap();
        assert_eq!(lyrics.line_at(0.5), None);
        assert_eq!(lyrics.line_at(1.0), Some(0));
        assert_eq!(lyrics.line_at(5.0), Some(1));
        assert_eq!(lyrics.line_at(90.0), Some(2));
    }

    #[test]
    fn plain_text_is_kept_when_untimed() {
        let lyrics = Lyrics::from_text("Line one\nLine two\n", LyricsSource::Embedded).unwrap();
        assert!(lyrics.lines.is_empty());
        assert_eq!(lyrics.plain, "Line one\nLine two");
        assert!(Lyrics::from_text("  \n", LyricsSource::Embedded).is_none());
    }

    #[test]
    fn reads_lrclib_responses() {
        let synced: Value = serde_json::from_str(r#"{"instrumental":false,"plainLyrics":"a\nb","syncedLyrics":"[00:01.00]a\n[00:02.00]b"}"#).unwrap();
        let lyrics = lrclib_parse(&synced).unwrap();
        assert_eq!(lyrics.lines.len(), 2);
        assert_eq!(lyrics.source, LyricsSource::Lrclib);
        let plain: Value = serde_json::from_str(
            r#"{"instrumental":false,"plainLyrics":"just text","syncedLyrics":null}"#,
        )
        .unwrap();
        assert_eq!(lrclib_parse(&plain).unwrap().plain, "just text");
        let instrumental: Value =
            serde_json::from_str(r#"{"instrumental":true,"plainLyrics":null,"syncedLyrics":null}"#)
                .unwrap();
        assert!(lrclib_parse(&instrumental).unwrap().instrumental);
    }

    #[test]
    fn sidecar_lrc_beats_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("song.flac");
        std::fs::write(&audio, b"not audio").unwrap();
        std::fs::write(dir.path().join("song.lrc"), "[00:01.00]hello").unwrap();
        let track = Track {
            path: audio.to_string_lossy().into(),
            ..Default::default()
        };
        let lyrics = local_lyrics(&track).unwrap();
        assert_eq!(lyrics.source, LyricsSource::Sidecar);
        assert_eq!(lyrics.lines[0].text, "hello");
    }
}

#[cfg(test)]
mod video_lyrics_tests {
    use super::*;
    use crate::catalogue::{self, CatalogueSong, CatalogueVideo, ItemSource, SourceKind};

    fn source() -> ItemSource {
        ItemSource {
            id: "video-lyrics-test".into(),
            name: "Pretend Videos".into(),
            mark: None,
            kind: SourceKind::Catalogue,
        }
    }

    /// What LRCLIB "said" for a name and a length (kept as its answer is: no request goes out).
    fn lrclib_says(
        library: &Library,
        artist: &str,
        title: &str,
        album: &str,
        length: f64,
        text: Option<&str>,
    ) {
        let key = format!("lrclib:{artist}:{title}:{album}:{length:.0}");
        let found = text.and_then(|t| Lyrics::from_text(t, LyricsSource::Lrclib));
        remember(library, &key, &found, 3600).unwrap();
    }

    fn video(id: &str, title: &str, length: f64) -> Track {
        catalogue::video_track(&CatalogueVideo {
            source: source(),
            id: id.into(),
            title: title.into(),
            duration: length,
            song_id: "s1".into(),
            song_duration: 179.,
            ..Default::default()
        })
    }

    /// A video with a known song shows its song's lyrics (DESIGN part 20 rule 1), found by the
    /// song's own name, never the video's "MV" title: the song's text and the song's times, also
    /// when the video is longer (the player's `lyrics_shift` reads them on the video); an edit
    /// is the song's. A video with no song: its own.
    #[test]
    fn a_video_shows_its_songs_lyrics() {
        catalogue::describe_sources([source()]);
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("library")).unwrap();
        let song = catalogue::song_track(&CatalogueSong {
            source: source(),
            id: "s1".into(),
            title: "BANG BANG".into(),
            artist: "IVE".into(),
            album: "REVIVE+".into(),
            duration: 179.,
            video_id: "v1".into(),
            video_duration: 179.,
            ..Default::default()
        });
        library.upsert(&song).unwrap();
        let timed = "[00:10.00]First line\n[00:20.00]Second line";
        lrclib_says(&library, "IVE", "BANG BANG", "REVIVE+", 179., Some(timed));
        // The video, 179 s: nothing of its own; the song's, timed.
        let same = video("v1", "IVE 아이브 'BANG BANG' MV", 179.);
        lrclib_says(&library, "IVE", "BANG BANG", "", 179., None);
        let (found, owner) = shown_lyrics(&library, &same, true, None).unwrap().unwrap();
        assert_eq!(found.lines.len(), 2, "the song's timed lyrics");
        assert_eq!(owner, song.id, "an edit is the song's");
        // A video 20 s longer: the song's lines, on the song's times.
        let longer = video("v1", "BANG BANG (Official MV)", 199.);
        lrclib_says(&library, "IVE", "BANG BANG", "", 199., None);
        let (found, owner) = shown_lyrics(&library, &longer, true, None)
            .unwrap()
            .unwrap();
        assert_eq!(found.lines.len(), 2);
        assert!((found.lines[0].time - 10.).abs() < 1e-9, "the song's time");
        assert_eq!(owner, song.id);
        // Lyrics found by the video's own name and length are never asked for: the song's.
        let own = video("v1", "BANG BANG [Performance Video]", 181.);
        lrclib_says(
            &library,
            "IVE",
            "BANG BANG",
            "",
            181.,
            Some("[00:05.00]Its own"),
        );
        let (found, owner) = shown_lyrics(&library, &own, true, None).unwrap().unwrap();
        assert_eq!(found.lines[0].text, "First line");
        assert_eq!(owner, song.id);
        // A video with no song: its own cleaned name only.
        let mut lone = video("v9", "Solo (Official Video)", 100.);
        lone.catalogue.as_mut().unwrap().song_id.clear();
        lone.artist = "IVE".into();
        lrclib_says(&library, "IVE", "Solo", "", 100., Some("Plain words"));
        let (found, owner) = shown_lyrics(&library, &lone, true, None).unwrap().unwrap();
        assert_eq!(found.plain, "Plain words");
        assert_eq!(owner, lone.id);
    }

    /// A switch from a song to its video (or back) keeps the lyrics: the same, at once, with no
    /// lookup (here none could be made: lookups off for the second call).
    #[test]
    fn a_switch_keeps_the_lyrics_with_no_lookup() {
        catalogue::describe_sources([source()]);
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("library")).unwrap();
        let song = catalogue::song_track(&CatalogueSong {
            source: source(),
            id: "s40".into(),
            title: "Take on Me".into(),
            artist: "a-ha".into(),
            album: "Hunting High and Low".into(),
            duration: 225.,
            video_id: "v40".into(),
            video_duration: 243.,
            ..Default::default()
        });
        library.upsert(&song).unwrap();
        lrclib_says(
            &library,
            "a-ha",
            "Take on Me",
            "Hunting High and Low",
            225.,
            Some("[00:10.00]Talking away"),
        );
        let (first, owner) = shown_lyrics(&library, &song, true, None).unwrap().unwrap();
        assert_eq!(owner, song.id);
        let mut video = catalogue::video_track(&CatalogueVideo {
            source: source(),
            id: "v40".into(),
            title: "a-ha - Take On Me (Official Video)".into(),
            artist: "a-ha".into(),
            duration: 243.,
            song_id: "s40".into(),
            song_duration: 225.,
            ..Default::default()
        });
        video.album.clear();
        let (again, owner) = shown_lyrics(&library, &video, false, None)
            .unwrap()
            .expect("the song's lyrics at once");
        assert_eq!(owner, song.id);
        assert_eq!(again.lines, first.lines);
        // Saving the listener's own lyrics lets go of what was at hand.
        save_lyrics_text(&library, &song.id, "[00:05.00]Mine").unwrap();
        let (own, _) = shown_lyrics(&library, &video, false, None)
            .unwrap()
            .unwrap();
        assert_eq!(own.lines[0].text, "Mine");
    }

    /// A source's item whose length is not known: LRCLIB's search by title and artist, never
    /// `duration=0` (LRCLIB refuses that with a 400); the answer that is this song, timed first.
    #[test]
    fn a_lookup_with_no_length_never_sends_duration_0() {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            let body = r#"[{"trackName":"Other","artistName":"aespa","syncedLyrics":"[00:01.00]No"},{"trackName":"KISS N TELL","artistName":"aespa","plainLyrics":"Plain"},{"trackName":"KISS N TELL","artistName":"aespa","syncedLyrics":"[00:02.00]Timed"}]"#;
            let mut stream = stream;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            line
        });
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("library")).unwrap();
        let track = Track {
            id: "kiss".into(),
            title: "KISS N TELL".into(),
            artist: "aespa".into(),
            album: "KISS N TELL".into(),
            duration: 0.,
            ..Default::default()
        };
        let found = lrclib_from(&library, &track, &base, false)
            .unwrap()
            .unwrap();
        let line = asked.join().unwrap();
        assert!(line.contains("/api/search?"), "{line}");
        assert!(!line.contains("duration"), "{line}");
        assert_eq!(found.lines[0].text, "Timed");
    }

    /// Two videos one after the other (a queue of an artist's videos): the first has lyrics,
    /// the second none. The second gets none, never the first's lines; every answer is kept by
    /// the item's own names and length (or its id), never shared.
    #[test]
    fn two_videos_never_share_lyrics() {
        catalogue::describe_sources([source()]);
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("library")).unwrap();
        let song = |id: &str, title: &str, video: &str| {
            catalogue::song_track(&CatalogueSong {
                source: source(),
                id: id.into(),
                title: title.into(),
                artist: "LE SSERAFIM".into(),
                duration: 180.,
                video_id: video.into(),
                video_duration: 180.,
                ..Default::default()
            })
        };
        library.upsert(&song("s20", "CRAZY", "v20")).unwrap();
        library
            .upsert(&song("s21", "Made My Night", "v21"))
            .unwrap();
        let video = |id: &str, title: &str, song_id: &str| {
            let mut track = catalogue::video_track(&CatalogueVideo {
                source: source(),
                id: id.into(),
                title: title.into(),
                artist: "LE SSERAFIM".into(),
                duration: 180.,
                song_id: song_id.into(),
                song_duration: 180.,
                ..Default::default()
            });
            track.album.clear();
            track
        };
        let crazy = video("v20", "LE SSERAFIM (르세라핌) 'CRAZY' OFFICIAL MV", "s20");
        let night = video("v21", "LE SSERAFIM 'Made My Night' MV", "s21");
        lrclib_says(
            &library,
            "LE SSERAFIM",
            "CRAZY",
            "",
            180.,
            Some("[00:10.00]Crazy line"),
        );
        lrclib_says(&library, "LE SSERAFIM", "Made My Night", "", 180., None);
        let (first, owner) = shown_lyrics(&library, &crazy, true, None).unwrap().unwrap();
        assert_eq!(first.lines[0].text, "Crazy line");
        assert_eq!(
            owner,
            song("s20", "CRAZY", "v20").id,
            "its song's (DESIGN part 20)"
        );
        assert!(
            shown_lyrics(&library, &night, true, None)
                .unwrap()
                .is_none(),
            "none for the second, never the first's lines"
        );
        // The first again: still its own (nothing was overwritten).
        let (again, _) = shown_lyrics(&library, &crazy, true, None).unwrap().unwrap();
        assert_eq!(again.lines[0].text, "Crazy line");
        // An item with no artist is never looked up or kept (no key from empty names).
        let mut nameless = video("v22", "Untitled", "");
        nameless.artist.clear();
        nameless.catalogue.as_mut().unwrap().song_id.clear();
        assert!(
            shown_lyrics(&library, &nameless, true, None)
                .unwrap()
                .is_none()
        );
    }

    /// A video's lyrics keep the song's times, whatever is kept of the pair's shift (the
    /// player's `lyrics_shift` reads them on the video, DESIGN part 20).
    #[test]
    fn a_videos_lyrics_keep_the_songs_times() {
        catalogue::describe_sources([source()]);
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("library")).unwrap();
        let song = catalogue::song_track(&CatalogueSong {
            source: source(),
            id: "s30".into(),
            title: "Under Arrest".into(),
            artist: "ILLIT".into(),
            duration: 182.,
            video_id: "v30".into(),
            video_duration: 190.,
            ..Default::default()
        });
        library.upsert(&song).unwrap();
        lrclib_says(
            &library,
            "ILLIT",
            "Under Arrest",
            "",
            182.,
            Some("[00:10.00]A line"),
        );
        let mut video = catalogue::video_track(&CatalogueVideo {
            source: source(),
            id: "v30".into(),
            title: "ILLIT 'Under Arrest' MV".into(),
            artist: "ILLIT".into(),
            duration: 190.,
            song_id: "s30".into(),
            song_duration: 182.,
            ..Default::default()
        });
        video.album.clear();
        lrclib_says(&library, "ILLIT", "Under Arrest", "", 190., None);
        // No shift known (the lengths differ by 8 s): the song's times.
        let (first, _) = shown_lyrics(&library, &video, true, None).unwrap().unwrap();
        assert!((first.lines[0].time - 10.).abs() < 1e-9);
        // A shift kept on the video (the song's place is the video's minus 8 s): the same.
        let ids = video.catalogue.as_mut().unwrap();
        ids.other_shift = Some(-8.);
        ids.shift_lengths = Some((190., 182.));
        let (timed, owner) = shown_lyrics(&library, &video, true, None).unwrap().unwrap();
        assert_eq!(owner, song.id);
        assert!(
            (timed.lines[0].time - 10.).abs() < 1e-9,
            "{}",
            timed.lines[0].time
        );
    }
}

/// Local lyrics tests with online lookups off. Only the test-hooks build can use a fake LRCLIB.
#[cfg(test)]
mod test_lyrics_server {
    use super::*;

    #[cfg(not(feature = "test-hooks"))]
    #[test]
    fn a_build_without_the_hook_refuses_it() {
        assert!(set_test_lyrics_server(Some("http://127.0.0.1:9".into())).is_err());
        assert!(test_lyrics_server().is_none());
    }

    /// A fake LRCLIB: `(track_name, duration)` → synced lyrics; 404 for anything else.
    #[cfg(feature = "test-hooks")]
    fn fake_lrclib(answers: Vec<((String, String), String)>) -> String {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                let _ = reader.read_line(&mut line);
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
                        break;
                    }
                }
                let path = line.split_whitespace().nth(1).unwrap_or_default();
                let url = reqwest::Url::parse(&format!("http://x{path}")).unwrap();
                let field = |name: &str| {
                    url.query_pairs()
                        .find(|(k, _)| k == name)
                        .map(|(_, v)| v.into_owned())
                        .unwrap_or_default()
                };
                let (title, artist, duration) =
                    (field("track_name"), field("artist_name"), field("duration"));
                let found = answers
                    .iter()
                    .find(|((t, d), _)| *t == title && *d == duration)
                    .map(|(_, lrc)| lrc.clone());
                let (status, body) = match found {
                    Some(lrc) => (
                        200,
                        serde_json::json!({"trackName": title, "artistName": artist, "syncedLyrics": lrc})
                            .to_string(),
                    ),
                    None => (404, "{}".to_string()),
                };
                let mut stream = stream;
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        base
    }

    /// A paired video keeps its song's clock. A standalone video uses its own length.
    /// The fake does not populate the LRCLIB cache, and can be turned off.
    #[cfg(feature = "test-hooks")]
    #[test]
    fn fake_lyrics_follow_the_song_for_pairs_and_the_video_otherwise() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("library")).unwrap();
        let source = crate::catalogue::ItemSource::plain("test-lyrics-source");
        let song = crate::catalogue::song_track(&crate::catalogue::CatalogueSong {
            source: source.clone(),
            id: "s1".into(),
            title: "Girls".into(),
            artist: "Band".into(),
            duration: 30.,
            video_id: "v1".into(),
            video_duration: 40.,
            ..Default::default()
        });
        let video = crate::catalogue::video_track(&crate::catalogue::CatalogueVideo {
            source: source.clone(),
            id: "v1".into(),
            title: "Girls (Official MV)".into(),
            artist: "Band".into(),
            duration: 40.,
            song_id: "s1".into(),
            song_duration: 30.,
            ..Default::default()
        });
        let base = fake_lrclib(vec![
            (
                ("Girls".into(), "30".into()),
                "[00:01.00]The song's first line".into(),
            ),
            (
                ("Girls".into(), "40".into()),
                "[00:11.00]The video's own line".into(),
            ),
        ]);
        set_test_lyrics_server(Some(base)).unwrap();
        assert!(
            std::thread::spawn(test_lyrics_server)
                .join()
                .unwrap()
                .is_none()
        );
        let (found, owner) = shown_lyrics(&library, &song, false, None).unwrap().unwrap();
        assert_eq!(
            found.lines[0].text, "The song's first line",
            "timed, lookups off"
        );
        assert_eq!(owner, song.id);
        let (shown, owner) = shown_lyrics(&library, &video, false, None)
            .unwrap()
            .unwrap();
        assert_eq!(shown.lines, found.lines);
        assert_eq!(owner, song.id, "an edit goes to the song");
        let solo = crate::catalogue::video_track(&crate::catalogue::CatalogueVideo {
            source,
            id: "standalone".into(),
            title: "Girls (Official MV)".into(),
            artist: "Band".into(),
            duration: 40.,
            ..Default::default()
        });
        let (own, owner) = shown_lyrics(&library, &solo, false, None).unwrap().unwrap();
        assert_eq!(own.lines[0].text, "The video's own line");
        assert_eq!(owner, solo.id);
        // Clear the short-lived switch buffer before testing a fresh lookup.
        for item in [&song, &solo] {
            let key = format!("lrclib:Band:Girls:{}:{:.0}", item.album, item.duration);
            assert!(cached::<Option<Lyrics>>(&library, &key).unwrap().is_none());
            forget_shown(&library, &item.id);
        }
        set_test_lyrics_server(None).unwrap();
        assert!(
            shown_lyrics(&library, &song, false, None)
                .unwrap()
                .is_none()
        );
        assert!(set_test_lyrics_server(Some("ftp://x".into())).is_err());
    }

    /// The listener's own lyrics for a song with no file: kept in the library, first in the
    /// order, shown for its video (on the song's times, DESIGN part 20), there after the
    /// library opens again, gone when deleted.
    #[test]
    fn own_lyrics_need_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("library")).unwrap();
        let source = crate::catalogue::ItemSource::plain("own-lyrics-test");
        let song = crate::catalogue::song_track(&crate::catalogue::CatalogueSong {
            source: source.clone(),
            id: "s1".into(),
            title: "Girls".into(),
            artist: "Band".into(),
            duration: 30.,
            video_id: "v1".into(),
            video_duration: 40.,
            ..Default::default()
        });
        let line = |time: f64, text: &str| LyricLine {
            time,
            text: text.into(),
            words: vec![],
        };
        save_lyrics_timed(&library, &song.id, &[line(1., "Mine")]).unwrap();
        let library = Library::open(dir.path().join("library")).unwrap();
        let (found, owner) = shown_lyrics(&library, &song, false, None).unwrap().unwrap();
        assert_eq!(found.source, LyricsSource::Own);
        assert_eq!(
            (found.lines[0].text.as_str(), owner.as_str()),
            ("Mine", song.id.as_str())
        );
        let mut video = crate::video::other_version(&song).unwrap();
        crate::video::fill_from_song(&mut video, &song);
        video.duration = 40.;
        let ids = video.catalogue.as_mut().unwrap();
        ids.other_shift = Some(-10.);
        ids.shift_lengths = Some((40., 30.));
        let (shown, owner) = shown_lyrics(&library, &video, false, None)
            .unwrap()
            .unwrap();
        assert_eq!(owner, song.id, "they belong to the song");
        assert!(
            (shown.lines[0].time - 1.).abs() < 1e-9,
            "the song's time: {}",
            shown.lines[0].time
        );
        delete_own_lyrics(&library, &song.id).unwrap();
        assert!(
            shown_lyrics(&library, &song, false, None)
                .unwrap()
                .is_none()
        );
    }
}
