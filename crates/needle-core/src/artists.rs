//! Artists as people see them: who a credit names ("A feat. B" is A and B), the key they sort
//! by (a file's sort tag, accents folded, a leading "The" left out), the letter they file under,
//! and the artist list in the order chosen.
use crate::{browse::ArtistSummary, database::Library};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use unicode_normalization::UnicodeNormalization;

/// How the artist list is ordered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtistOrder {
    /// A to Z by sort name.
    #[default]
    Name,
    MostPlayed,
    MostSongs,
    /// The artist with the newest song first.
    RecentlyAdded,
}

impl ArtistOrder {
    /// Settings value, the name people see.
    pub const ALL: [(ArtistOrder, &'static str, &'static str); 4] = [
        (ArtistOrder::Name, "name", "Name"),
        (ArtistOrder::MostPlayed, "most_played", "Most played"),
        (ArtistOrder::MostSongs, "most_songs", "Most songs"),
        (
            ArtistOrder::RecentlyAdded,
            "recently_added",
            "Recently added",
        ),
    ];

    pub fn from_name(name: &str) -> Self {
        Self::ALL
            .iter()
            .find(|(_, key, _)| *key == name)
            .map_or(Self::Name, |(order, _, _)| *order)
    }

    pub fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(order, _, _)| *order == self)
            .map_or("name", |(_, key, _)| key)
    }
}

/// What the artist list shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ArtistChoice {
    pub order: ArtistOrder,
    /// Only artists who are an album's artist somewhere, not those only on someone else's song.
    pub album_artists_only: bool,
    /// Leave out artists whose every song is on a Various Artists album (a compilation).
    pub compilations_hidden: bool,
}

/// An album artist that means "many artists", as compilations are tagged.
fn is_various(name: &str) -> bool {
    matches!(
        name.trim().to_lowercase().as_str(),
        "various artists" | "various artist" | "various" | "va" | "v.a." | "v/a"
    )
}

/// Words that bring in a guest: everything after one is someone else's part.
const GUESTS: [&str; 6] = [
    " feat. ",
    " feat ",
    " ft. ",
    " ft ",
    " featuring ",
    " (feat. ",
];
/// Separators that only a list of names uses (tags with several values come joined by these).
const LISTS: [&str; 3] = ["; ", " / ", "\u{0}"];
/// Fast ASCII scan: true only if `s` could contain any marker in [`GUESTS`] (case-insensitive).
#[inline]
fn maybe_has_guest(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() < 4 {
        return false;
    }
    for i in 0..b.len() - 2 {
        if b[i] == b' '
            && matches!(b[i + 1], b'f' | b'F')
            && matches!(b[i + 2], b'e' | b'E' | b't' | b'T')
        {
            return true;
        }
        if b[i] == b'(' && matches!(b[i + 1], b'f' | b'F') && matches!(b[i + 2], b'e' | b'E') {
            return true;
        }
    }
    false
}

#[inline]
fn has_list_sep(s: &str) -> bool {
    s.contains("; ") || s.contains(" / ") || s.contains('\0')
}

#[inline]
fn has_split_sep(s: &str) -> bool {
    SPLITS_AT.iter().any(|j| s.contains(j))
}

/// The names a credit holds, the main one first, without splitting at `SPLITS_AT` ("Jay & Kay
/// feat. Bo" → ["Jay & Kay", "Bo"]).
pub fn credits(credit: &str) -> Vec<String> {
    let mut main = credit.trim();
    if main.is_empty() {
        return Vec::new();
    }
    let has_guest = maybe_has_guest(main);
    if !has_guest && !has_list_sep(main) {
        return vec![main.to_string()];
    }
    let mut guests = "";
    if has_guest {
        // Slice the original name at this offset, even when Unicode casing changes length.
        let lower = main.to_ascii_lowercase();
        if let Some(at) = GUESTS.iter().filter_map(|g| lower.find(g)).min() {
            guests = &main[at..];
            main = main[..at].trim();
            // Leave the word itself out ("feat. ", or "(feat. " with its closing bracket).
            let word = GUESTS
                .iter()
                .find(|g| lower[at..].starts_with(*g))
                .map_or(0, |g| g.len());
            guests = guests[word..].trim().trim_end_matches(')').trim();
        }
    }
    let mut names = vec![];
    for (idx, part) in [main, guests].into_iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        let mut pieces: Vec<&str> = vec![part];
        if has_list_sep(part) {
            for list in LISTS {
                if pieces.iter().any(|p| p.contains(list)) {
                    pieces = pieces.into_iter().flat_map(|p| p.split(list)).collect();
                }
            }
        }
        // A guest part is a list of guests: "B & C" after "feat." is two people.
        if idx == 1 {
            for join in [" & ", ", ", " and "] {
                if pieces.iter().any(|p| p.contains(join)) {
                    pieces = pieces.into_iter().flat_map(|p| p.split(join)).collect();
                }
            }
        }
        for piece in pieces {
            let piece = piece.trim();
            if !piece.is_empty() && !names.iter().any(|n: &String| n.eq_ignore_ascii_case(piece)) {
                names.push(piece.to_string());
            }
        }
    }
    names
}

/// Well-known names that hold a separator and are ONE artist (lowercase): never split by the
/// guess.
const ONE_ARTIST: &[&str] = &[
    "earth, wind & fire",
    "earth wind & fire",
    "tyler, the creator",
    "crosby, stills, nash & young",
    "crosby, stills & nash",
    "emerson, lake & palmer",
    "blood, sweat & tears",
    "peter, paul and mary",
    "simon & garfunkel",
    "hall & oates",
    "daryl hall & john oates",
    "florence + the machine",
    "kool & the gang",
    "now, now",
    "me first and the gimme gimmes",
    "chase & status",
    "years & years",
    "above & beyond",
    "she & him",
    "tegan and sara",
    "angus & julia stone",
    "matt and kim",
    "macklemore & ryan lewis",
    "ike & tina turner",
    "sam & dave",
    "brooks & dunn",
    "big & rich",
    "dan + shay",
    "aly & aj",
    "mumford & sons",
    "iron & wine",
    "of monsters and men",
    "belle and sebastian",
    "love and rockets",
    "for king & country",
    "captain & tennille",
    "ashford & simpson",
    "peaches & herb",
    "eric b. & rakim",
    "derek and the dominos",
    "the mamas & the papas",
    "bob marley & the wailers",
    "sly & the family stone",
    "echo & the bunnymen",
    "siouxsie and the banshees",
    "hootie & the blowfish",
    "huey lewis and the news",
    "tom petty and the heartbreakers",
    "katrina and the waves",
    "marina and the diamonds",
    "nick cave & the bad seeds",
    "kc and the sunshine band",
    "martha and the vandellas",
    "gladys knight & the pips",
    "smokey robinson & the miracles",
    "booker t. & the m.g.'s",
    "dj jazzy jeff & the fresh prince",
    "rob base & dj e-z rock",
    "edward sharpe and the magnetic zeros",
    "prince & the revolution",
    "the naked and famous",
    "panic! at the disco",
    "salt & pepa",
    "zager & evans",
    "jan & dean",
    "chad & jeremy",
    "brooks & dunn",
    "seals & crofts",
    "loggins & messina",
    "england dan & john ford coley",
    "bachman–turner overdrive",
    "maze featuring frankie beverly",
];

/// Parts too generic to be a name on their own: a joined name with one of them is one artist
/// ("Kool & the Gang", "Earth, Wind & Fire").
const NOT_A_NAME: &[&str] = &[
    "fire",
    "wind",
    "the creator",
    "the gang",
    "the machine",
    "the band",
    "the boys",
    "the girls",
    "friends",
    "sons",
    "daughters",
    "brothers",
    "sisters",
    "co.",
    "company",
    "orchestra",
    "his orchestra",
    "her orchestra",
    "the orchestra",
    "the family",
    "family",
    "the crew",
    "the news",
    "the waves",
    "the wailers",
    "the heartbreakers",
    "the e street band",
    "now",
    "lake",
    "sweat & tears",
    "tears",
];

/// The joins a credit is split at, by the guess, in the order tried.
const SPLITS_AT: [&str; 6] = [", ", " & ", " and ", " x ", " X ", " + "];

/// The parts of a joined name ("A, B & C" → ["A", "B", "C"]), or none when it holds no join.
fn parts_of(name: &str) -> Vec<String> {
    let trimmed = name.trim();
    if !has_split_sep(trimmed) {
        return Vec::new();
    }
    let mut parts: Vec<&str> = vec![trimmed];
    for join in SPLITS_AT {
        if parts.iter().any(|p| p.contains(join)) {
            parts = parts
                .into_iter()
                .flat_map(|p| p.split(join).map(str::trim))
                .filter(|p| !p.is_empty())
                .collect();
        }
    }
    if parts.len() > 1 {
        parts.into_iter().map(str::to_string).collect()
    } else {
        Vec::new()
    }
}

/// What a joined credit is, as a listener chose or MusicBrainz said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreditChoice {
    /// One artist ("Simon & Garfunkel").
    One,
    /// Separate artists ("LE SSERAFIM, ILLIT, KATSEYE").
    Separate,
}

impl CreditChoice {
    pub fn name(self) -> &'static str {
        match self {
            CreditChoice::One => "one",
            CreditChoice::Separate => "separate",
        }
    }
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "one" => Some(CreditChoice::One),
            "separate" => Some(CreditChoice::Separate),
            _ => None,
        }
    }
}

/// What decides how joined credits split, read once for a list: the listener's choices,
/// MusicBrainz's answers, the names with songs of their own, the album artists' albums.
#[derive(Default)]
pub(crate) struct CreditRules {
    choices: HashMap<String, CreditChoice>,
    answers: HashMap<String, CreditChoice>,
    known: HashSet<String>,
    own_albums: HashMap<String, HashSet<String>>,
}

impl CreditRules {
    /// The names a joined credit stands for (DESIGN: the listener's choice; MusicBrainz's kept
    /// answer; the careful guess). A credit with no join is itself.
    pub(crate) fn split(&self, name: &str) -> Vec<String> {
        let trimmed = name.trim();
        let parts = parts_of(trimmed);
        if parts.is_empty() {
            return vec![trimmed.to_string()];
        }
        let key = trimmed.to_lowercase();
        let decided = self
            .choices
            .get(&key)
            .or_else(|| self.answers.get(&key))
            .copied()
            .unwrap_or_else(|| guess(trimmed, &parts, &self.known, &self.own_albums));
        match decided {
            CreditChoice::One => vec![trimmed.to_string()],
            CreditChoice::Separate => parts,
        }
    }
}

/// The careful guess for a joined name with no data and no answer: one artist when the name is
/// protected (a well-known name; one with albums of its own as album artist, two or more; a
/// part too short or too generic to be a name; "X & the Y"), else separate artists when at least
/// one part is an artist the library knows (a song credits it alone, as its artist or a guest,
/// or names it in an exact list), else one artist.
pub(crate) fn guess(
    name: &str,
    parts: &[String],
    known: &HashSet<String>,
    own_albums: &HashMap<String, HashSet<String>>,
) -> CreditChoice {
    let key = name.trim().to_lowercase();
    let band_style = [" & ", " and ", " + "].iter().any(|j| name.contains(j));
    let protected = ONE_ARTIST.contains(&key.as_str())
        || own_albums.get(&key).is_some_and(|albums| albums.len() >= 2)
        || parts.iter().any(|p| {
            let p = p.to_lowercase();
            p.chars().filter(|c| c.is_alphanumeric()).count() < 2
                || NOT_A_NAME.contains(&p.as_str())
                || (band_style && p.starts_with("the ") && !known.contains(&p))
        });
    if protected {
        return CreditChoice::One;
    }
    if parts.iter().any(|p| known.contains(&p.to_lowercase())) {
        CreditChoice::Separate
    } else {
        CreditChoice::One
    }
}

/// The splits the last artist list made, by joined name (lowercase), for links from a song
/// (`names_of`) with no library read.
static SPLITS: std::sync::LazyLock<std::sync::Mutex<HashMap<String, Vec<String>>>> =
    std::sync::LazyLock::new(Default::default);

/// The artists a song names, one by one, for links: its exact list when it has one; else its
/// credits ("A feat. B"), each joined one split as the artist list splits it.
pub fn names_of(track: &crate::model::Track) -> Vec<String> {
    if !track.artists.is_empty() {
        return track.artists.iter().map(|a| a.name.clone()).collect();
    }
    let raw = track.artist.trim();
    if raw.is_empty() {
        return Vec::new();
    }
    if !maybe_has_guest(raw) && !has_list_sep(raw) && !has_split_sep(raw) {
        return vec![raw.to_string()];
    }
    let list = credits(raw);
    if !list.iter().any(|c| has_split_sep(c)) {
        return list;
    }
    let splits = SPLITS.lock().unwrap_or_else(|e| e.into_inner());
    let mut names: Vec<String> = Vec::with_capacity(list.len());
    for credit in list {
        // Kept whole: the song's own spelling.
        let parts = if has_split_sep(&credit) {
            splits
                .get(&credit.to_lowercase())
                .filter(|parts| parts.len() > 1)
                .cloned()
        } else {
            None
        };
        match parts {
            Some(parts) => {
                for part in parts {
                    if !names.iter().any(|n| n.eq_ignore_ascii_case(&part)) {
                        names.push(part);
                    }
                }
            }
            None => {
                if !names.iter().any(|n| n.eq_ignore_ascii_case(&credit)) {
                    names.push(credit);
                }
            }
        }
    }
    names
}

/// The key of a listener's choice for a joined name, and of MusicBrainz's answer.
fn choice_key(name: &str) -> String {
    format!("artist-credit:{}", name.trim().to_lowercase())
}
fn answer_key(name: &str) -> String {
    format!("artist-credit-mb:{}", name.trim().to_lowercase())
}

/// What MusicBrainz's artist search says of a joined name: one artist when an artist of exactly
/// that name scores 90 or more; `None` when it does not say.
pub(crate) fn one_artist_by_search(found: &serde_json::Value, name: &str) -> bool {
    found["artists"].as_array().is_some_and(|list| {
        list.iter().any(|a| {
            a["score"].as_i64().unwrap_or(0) >= 90
                && a["name"]
                    .as_str()
                    .is_some_and(|n| n.trim().eq_ignore_ascii_case(name.trim()))
        })
    })
}

/// Ask MusicBrainz about joined credits with no exact list, no choice and no answer yet: once
/// each, one request a second (`integrations::musicbrainz_get`), on a thread of its own, only
/// with "Look up lyrics and artists" on. Answers are kept for good.
fn ask_musicbrainz(library: Library, credits: Vec<String>) {
    static RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if credits.is_empty() || RUNNING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        for name in credits.into_iter().take(50) {
            if !library.settings().is_ok_and(|s| s.online_media) {
                break;
            }
            let query = format!("artist:\"{}\"", name.replace('"', ""));
            let Ok(found) = crate::integrations::musicbrainz_get(
                "artist/",
                &[("query", query.as_str()), ("limit", "5"), ("fmt", "json")],
            ) else {
                continue;
            };
            let answer = if one_artist_by_search(&found, &name) {
                CreditChoice::One
            } else {
                // Each part one artist of its own: separate.
                let parts = parts_of(&name);
                let all = !parts.is_empty()
                    && parts.iter().all(|part| {
                        let query = format!("artist:\"{}\"", part.replace('"', ""));
                        crate::integrations::musicbrainz_get(
                            "artist/",
                            &[("query", query.as_str()), ("limit", "5"), ("fmt", "json")],
                        )
                        .is_ok_and(|found| one_artist_by_search(&found, part))
                    });
                if !all {
                    // Not said either way: the guess goes on deciding (kept, not asked again).
                    let _ = library.set_json(&answer_key(&name), &"unknown");
                    continue;
                }
                CreditChoice::Separate
            };
            let _ = library.set_json(&answer_key(&name), &answer.name());
        }
        RUNNING.store(false, std::sync::atomic::Ordering::SeqCst);
    });
}

impl Library {
    /// The listener's choice for a joined artist name ("one artist" or "separate artists"), or
    /// none (the core decides).
    pub fn artist_credit_choice(&self, name: &str) -> Option<CreditChoice> {
        let kept: Option<String> = self.get_json(&choice_key(name)).ok().flatten();
        kept.as_deref().and_then(CreditChoice::from_name)
    }

    /// Set (or, with `None`, take back) the listener's choice for a joined artist name. It
    /// survives a library refresh and is in the backup.
    pub fn set_artist_credit_choice(&self, name: &str, choice: Option<CreditChoice>) -> Result<()> {
        // Links from songs follow at once (the artist list reads it all again).
        {
            let mut splits = SPLITS.lock().unwrap_or_else(|e| e.into_inner());
            let key = name.trim().to_lowercase();
            match choice {
                Some(CreditChoice::Separate) if !parts_of(name).is_empty() => {
                    splits.insert(key, parts_of(name));
                }
                Some(_) => {
                    splits.insert(key, vec![name.trim().to_string()]);
                }
                None => {
                    splits.remove(&key);
                }
            }
        }
        match choice {
            Some(choice) => self.set_json(&choice_key(name), &choice.name()),
            None => self.delete_json(&choice_key(name)),
        }
    }

    pub(crate) fn credit_rules_on(db: &rusqlite::Connection) -> CreditRules {
        let mut rules = CreditRules::default();
        if let Ok(mut stmt) =
            db.prepare_cached("SELECT key, value FROM settings WHERE key LIKE 'artist-credit%'")
        {
            let kept: Vec<(String, String)> = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default();
            for (key, value) in kept {
                let value: String = serde_json::from_str(&value).unwrap_or_default();
                let Some(choice) = CreditChoice::from_name(&value) else {
                    continue;
                };
                if let Some(name) = key.strip_prefix("artist-credit-mb:") {
                    rules.answers.insert(name.to_string(), choice);
                } else if let Some(name) = key.strip_prefix("artist-credit:") {
                    rules.choices.insert(name.to_string(), choice);
                }
            }
        }
        rules
    }
}

/// The key an artist sorts by: the file's sort tag when it has one, else the name without a
/// leading "The "; accents folded ("Ólafur" sorts with the O's), lowercase. Names in other
/// scripts keep their letters and sort after the Latin ones; katakana sort with hiragana.
pub fn sort_key(name: &str, sort_tag: Option<&str>) -> String {
    let base = sort_tag
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(name);
    let folded: String = base
        .nfkd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .map(hiragana)
        .collect::<String>()
        .to_lowercase();
    let folded = folded.trim();
    let folded = if sort_tag.is_some_and(|s| !s.trim().is_empty()) {
        folded
    } else {
        folded.strip_prefix("the ").unwrap_or(folded)
    };
    // Leading quotes and brackets do not count ("'Til Tuesday", "(Hed) P.E.").
    folded
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .to_string()
}

/// The letter an artist is filed under in an A–Z bar: "A"–"Z", "#" for digits and signs, or the
/// first letter of another script. As phones file contacts: Korean under its first consonant
/// (ㄱ for 김 and 까), Japanese kana under its row (か for き, ぎ, and キ), and Chinese
/// characters and kanji, whose reading is not known without a sort tag, together under 漢.
pub fn index_letter(sort: &str) -> String {
    match sort.chars().next() {
        None => "#".into(),
        Some(c) if c.is_ascii_alphabetic() => c.to_ascii_uppercase().to_string(),
        Some(c @ '\u{1100}'..='\u{1112}') => korean_initial(c).to_string(),
        Some(c @ '\u{3041}'..='\u{3096}') => kana_row(c).to_string(),
        Some(c) if is_han(c) => "漢".into(),
        Some(c) if c.is_alphabetic() => c.to_uppercase().collect(),
        Some(_) => "#".into(),
    }
}

/// Katakana as hiragana (キ → き), so both sort and file together.
fn hiragana(c: char) -> char {
    match c {
        '\u{30A1}'..='\u{30F6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
        _ => c,
    }
}

/// A Korean syllable's first consonant (after decomposition, U+1100–U+1112) as the letter
/// people know, doubled ones under their single one (ㄲ under ㄱ).
fn korean_initial(c: char) -> char {
    const LETTERS: [char; 19] = [
        'ㄱ', 'ㄱ', 'ㄴ', 'ㄷ', 'ㄷ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅂ', 'ㅅ', 'ㅅ', 'ㅇ', 'ㅈ', 'ㅈ', 'ㅊ',
        'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
    ];
    LETTERS[(c as usize - 0x1100).min(18)]
}

/// The gojūon row a hiragana belongs to: あ か さ た な は ま や ら わ.
fn kana_row(c: char) -> char {
    match c as u32 {
        0x3041..=0x304A => 'あ',
        0x304B..=0x3054 => 'か',
        0x3055..=0x305E => 'さ',
        0x305F..=0x3069 => 'た',
        0x306A..=0x306E => 'な',
        0x306F..=0x307D => 'は',
        0x307E..=0x3082 => 'ま',
        0x3083..=0x3088 => 'や',
        0x3089..=0x308D => 'ら',
        0x3094 => 'あ',
        _ => 'わ',
    }
}

/// Chinese characters, as Chinese, Japanese kanji, and Korean hanja write them.
fn is_han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..='\u{2FFFF}')
}

/// The sort key for comparing: digits and signs first, then Latin letters, then other scripts.
fn order_key(sort: &str) -> (u8, String) {
    let class = match sort.chars().next() {
        Some(c) if c.is_ascii_alphabetic() => 1,
        Some(c) if c.is_alphabetic() => 2,
        _ => 0,
    };
    (class, sort.to_string())
}

#[derive(Default)]
struct Tally {
    name: String,
    sort_tag: Option<String>,
    albums: HashSet<String>,
    tracks: usize,
    duration: f64,
    play_count: i64,
    added_at: i64,
    artwork: Option<String>,
    album_artist: bool,
    /// Some song of theirs is not on a compilation.
    own: bool,
}

/// Fast-path extraction of top-level `"artwork"` from compact `serde_json::to_string(&Track)`
/// output, verified by the mandatory immediately-following `,"replay_gain":` key.
/// Returns `Some(artwork)` on a verified match, or `None` to signal full `serde_json` fallback.
fn fast_artwork(data: &str) -> Option<Option<String>> {
    let needle = ",\"artwork\":";
    let start = data.find(needle)? + needle.len();
    let rest = &data[start..];
    let end_needle = ",\"replay_gain\":";
    let end = rest.find(end_needle)?;
    let val = &rest[..end];
    if val == "null" {
        return Some(None);
    }
    if val.len() >= 2 && val.starts_with('"') && val.ends_with('"') {
        let inner = &val[1..val.len() - 1];
        if !inner.as_bytes().contains(&b'\\') && !inner.as_bytes().contains(&b'"') {
            return Some(Some(inner.to_string()));
        }
        return serde_json::from_str::<String>(val).ok().map(Some);
    }
    None
}

impl Library {
    /// The artist list: one row per person or band a song credits (guests after "feat." too,
    /// and both halves of "A & B" when both have songs of their own), filtered by an
    /// expression, in the order chosen.
    pub fn artists_by(&self, expression: &str, choice: ArtistChoice) -> Result<Vec<ArtistSummary>> {
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct ArtistMeta {
            artwork: Option<String>,
            artist_sort: Option<String>,
            album_artist_sort: Option<String>,
            compilation: bool,
            artists: Vec<ArtistMetaCredit>,
        }
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct ArtistMetaCredit {
            name: String,
        }

        let (source, parameters) = crate::browse::filtered_source(expression)?;
        let db = self.connection()?;
        let sql = format!(
            "SELECT t.artist, t.album_artist, t.album, t.duration, t.play_count, t.added_at, t.data
             FROM {source}"
        );
        let mut stmt = db.prepare_cached(&sql)?;
        struct Row {
            artist: String,
            album_artist: String,
            album: String,
            tracks: usize,
            duration: f64,
            play_count: i64,
            added_at: i64,
            artwork: Option<String>,
            artist_sort: Option<String>,
            album_artist_sort: Option<String>,
            compilation: bool,
            /// The exact list, when the song has one.
            exact: Vec<String>,
        }
        let mut rows: Vec<Row> = Vec::new();
        {
            let mut cursor = stmt.query(rusqlite::params_from_iter(parameters))?;
            // Pre-aggregate common rows (no rare JSON metadata) by (artist, album_artist, album)
            // directly while streaming the cursor, avoiding per-track String clones and JSON parses.
            let mut group_idx: HashMap<String, usize> = HashMap::new();
            let mut key_buf = String::with_capacity(128);
            while let Some(r) = cursor.next()? {
                let artist = r.get_ref(0)?.as_str()?;
                let album_artist = r.get_ref(1)?.as_str()?;
                let album = r.get_ref(2)?.as_str()?;
                let duration: f64 = r.get(3)?;
                let play_count: i64 = r.get(4)?;
                let added_at: i64 = r.get(5)?;
                let data = r.get_ref(6)?.as_str()?;
                let has_rare = data.contains("\"artists\":")
                    || data.contains("\"artist_sort\":")
                    || data.contains("\"album_artist_sort\":")
                    || data.contains("\"compilation\":");
                // A NUL can itself separate artists, so do not conflate it with a key boundary.
                if !has_rare
                    && !artist.contains('\0')
                    && !album_artist.contains('\0')
                    && !album.contains('\0')
                {
                    key_buf.clear();
                    key_buf.push_str(artist);
                    key_buf.push('\0');
                    key_buf.push_str(album_artist);
                    key_buf.push('\0');
                    key_buf.push_str(album);
                    if let Some(&idx) = group_idx.get(key_buf.as_str()) {
                        let g = &mut rows[idx];
                        g.tracks += 1;
                        g.duration += duration;
                        g.play_count += play_count;
                        g.added_at = g.added_at.max(added_at);
                        continue;
                    }
                    if let Some(artwork) = fast_artwork(data) {
                        let idx = rows.len();
                        // A later row must not supply a cover ahead of an intervening
                        // album by the same artist. Only fold rows into a known cover.
                        if artwork.is_some() {
                            group_idx.insert(key_buf.clone(), idx);
                        }
                        rows.push(Row {
                            artist: artist.to_string(),
                            album_artist: album_artist.to_string(),
                            album: album.to_string(),
                            tracks: 1,
                            duration,
                            play_count,
                            added_at,
                            artwork,
                            artist_sort: None,
                            album_artist_sort: None,
                            compilation: false,
                            exact: Vec::new(),
                        });
                        continue;
                    }
                }
                let meta: ArtistMeta = serde_json::from_str(data).unwrap_or_default();
                let exact = if meta.artists.is_empty() {
                    Vec::new()
                } else {
                    meta.artists
                        .into_iter()
                        .filter_map(|a| {
                            let name = a.name.trim();
                            (!name.is_empty()).then(|| name.to_string())
                        })
                        .collect()
                };
                rows.push(Row {
                    artist: artist.to_string(),
                    album_artist: album_artist.to_string(),
                    album: album.to_string(),
                    tracks: 1,
                    duration,
                    play_count,
                    added_at,
                    artwork: meta.artwork,
                    artist_sort: meta.artist_sort,
                    album_artist_sort: meta.album_artist_sort,
                    compilation: meta.compilation,
                    exact,
                });
            }
        }
        // Memoize `credits()` and `album.to_lowercase()` across repeated artist/album strings
        // (typically a few hundred unique strings across 10,000+ tracks).
        let mut credits_cache: HashMap<String, Vec<String>> = HashMap::new();
        let mut album_lower_cache: HashMap<String, String> = HashMap::new();
        for row in &rows {
            if row.exact.is_empty() && !credits_cache.contains_key(&row.artist) {
                credits_cache.insert(row.artist.clone(), credits(&row.artist));
            }
            if !row.album_artist.is_empty() && !credits_cache.contains_key(&row.album_artist) {
                credits_cache.insert(row.album_artist.clone(), credits(&row.album_artist));
            }
            if !album_lower_cache.contains_key(&row.album) {
                album_lower_cache.insert(row.album.clone(), row.album.to_lowercase());
            }
        }
        // What decides how joined credits split: the listener's choices, MusicBrainz's answers,
        // the names with songs of their own (as the main credit, or in an exact list), the
        // album artists' own albums.
        let mut rules = Self::credit_rules_on(&db);
        for row in &rows {
            if row.exact.is_empty() {
                if let Some(list) = credits_cache.get(&row.artist) {
                    for n in list {
                        rules.known.insert(n.to_lowercase());
                    }
                }
            } else {
                for n in &row.exact {
                    rules.known.insert(n.to_lowercase());
                }
            }
            if !row.album_artist.trim().is_empty() {
                let alb = album_lower_cache
                    .get(&row.album)
                    .map(String::as_str)
                    .unwrap_or("");
                let aa_key = row.album_artist.trim().to_lowercase();
                let set = rules.own_albums.entry(aa_key).or_default();
                if !set.contains(alb) {
                    set.insert(alb.to_string());
                }
            }
        }
        // Precompute split results once per unique credit string and update SPLITS once.
        let mut split_cache: HashMap<String, Vec<String>> = HashMap::new();
        let mut ask = vec![];
        {
            // Each read puts its own splits over the kept ones (a search lists some songs only).
            let mut splits = SPLITS.lock().unwrap_or_else(|e| e.into_inner());
            let mut seen = HashSet::new();
            for list in credits_cache.values() {
                for credit in list {
                    if !split_cache.contains_key(credit) {
                        let resolved = rules.split(credit);
                        if !parts_of(credit).is_empty() {
                            let key = credit.to_lowercase();
                            if seen.insert(key.clone()) {
                                if !rules.choices.contains_key(&key)
                                    && !rules.answers.contains_key(&key)
                                {
                                    ask.push(credit.clone());
                                }
                                splits.insert(key, resolved.clone());
                            }
                        }
                        split_cache.insert(credit.clone(), resolved);
                    }
                }
            }
        }
        if !ask.is_empty()
            && Self::get_json_on::<crate::model::Settings>(&db, "settings")
                .ok()
                .flatten()
                .unwrap_or_default()
                .online_media
        {
            let asked: HashSet<String> = {
                let mut stmt = db.prepare_cached(
                    "SELECT key FROM settings WHERE key LIKE 'artist-credit-mb:%'",
                )?;
                stmt.query_map([], |r| r.get::<_, String>(0))?
                    .flatten()
                    .collect()
            };
            ask.retain(|c| !asked.contains(&answer_key(c)));
            ask_musicbrainz(self.clone(), ask);
        }
        // Precompute lowercased album_artists set per unique `album_artist` string.
        let mut album_artists_cache: HashMap<&str, HashSet<String>> = HashMap::new();
        for (raw_aa, list) in &credits_cache {
            let mut set = HashSet::new();
            for c in list {
                if let Some(parts) = split_cache.get(c) {
                    for p in parts {
                        set.insert(p.to_lowercase());
                    }
                }
            }
            album_artists_cache.insert(raw_aa.as_str(), set);
        }
        let empty_set: HashSet<String> = HashSet::new();

        // Albums without an album artist whose songs name more than one main artist: shown as
        // "Various artists", so they count as compilations too.
        let mut untagged: HashMap<&str, HashSet<String>> = HashMap::new();
        for row in rows.iter().filter(|r| r.album_artist.trim().is_empty()) {
            let main = if row.exact.is_empty() {
                credits_cache.get(&row.artist).and_then(|v| v.first())
            } else {
                row.exact.first()
            };
            if let Some(main) = main {
                let alb = album_lower_cache
                    .get(&row.album)
                    .map(String::as_str)
                    .unwrap_or("");
                untagged.entry(alb).or_default().insert(main.to_lowercase());
            }
        }
        let mut tallies: HashMap<String, Tally> = HashMap::new();
        for row in &rows {
            let alb_lower = album_lower_cache
                .get(&row.album)
                .map(String::as_str)
                .unwrap_or("");
            let compilation = row.compilation
                || is_various(&row.album_artist)
                || (row.album_artist.trim().is_empty()
                    && untagged
                        .get(alb_lower)
                        .is_some_and(|artists| artists.len() > 1));
            let album_artists = if row.album_artist.is_empty() {
                &empty_set
            } else {
                album_artists_cache
                    .get(row.album_artist.as_str())
                    .unwrap_or(&empty_set)
            };
            let mut apply_credit = |n: usize, name: &str, main: bool| {
                let key = name.to_lowercase();
                let tally = tallies.entry(key.clone()).or_insert_with(|| Tally {
                    name: name.to_string(),
                    ..Default::default()
                });
                // The sort tag belongs to the song's one main artist.
                if main && n == 0 && tally.sort_tag.is_none() {
                    tally.sort_tag = row.artist_sort.clone().filter(|s| !s.trim().is_empty());
                }
                if album_artists.contains(&key) {
                    tally.album_artist = true;
                    if tally.sort_tag.is_none() && row.album_artist.eq_ignore_ascii_case(name) {
                        tally.sort_tag = row
                            .album_artist_sort
                            .clone()
                            .filter(|s| !s.trim().is_empty());
                    }
                }
                tally.own |= !compilation;
                if !tally.albums.contains(alb_lower) {
                    tally.albums.insert(alb_lower.to_string());
                }
                tally.tracks += row.tracks;
                tally.duration += row.duration;
                tally.play_count += row.play_count;
                tally.added_at = tally.added_at.max(row.added_at);
                if tally.artwork.is_none() {
                    tally.artwork = row.artwork.clone();
                }
            };
            if row.exact.is_empty() {
                if let Some(list) = credits_cache.get(&row.artist) {
                    let mut n = 0usize;
                    for (i, credit) in list.iter().enumerate() {
                        if let Some(split) = split_cache.get(credit) {
                            let alone = split.len() == 1;
                            for name in split {
                                apply_credit(n, name, i == 0 && alone);
                                n += 1;
                            }
                        }
                    }
                }
            } else {
                // The exact list: nothing guessed.
                for (i, name) in row.exact.iter().enumerate() {
                    apply_credit(i, name, i == 0);
                }
            }
        }
        let mut artists: Vec<(String, i64, ArtistSummary)> = tallies
            .into_values()
            .filter(|t| !choice.album_artists_only || t.album_artist)
            .filter(|t| !choice.compilations_hidden || t.own)
            .map(|t| {
                let sort = sort_key(&t.name, t.sort_tag.as_deref());
                let letter = index_letter(&sort);
                (
                    sort,
                    t.added_at,
                    ArtistSummary {
                        name: t.name,
                        albums: t.albums.len(),
                        tracks: t.tracks,
                        duration: t.duration,
                        artwork: t.artwork,
                        play_count: t.play_count,
                        letter,
                    },
                )
            })
            .collect();
        artists.sort_by(|(sa, aa, a), (sb, ab, b)| {
            let by_name = order_key(sa)
                .cmp(&order_key(sb))
                .then_with(|| a.name.cmp(&b.name));
            match choice.order {
                ArtistOrder::Name => by_name,
                ArtistOrder::MostPlayed => b.play_count.cmp(&a.play_count).then(by_name),
                ArtistOrder::MostSongs => b.tracks.cmp(&a.tracks).then(by_name),
                ArtistOrder::RecentlyAdded => ab.cmp(aa).then(by_name),
            }
        });
        Ok(artists.into_iter().map(|(_, _, a)| a).collect())
    }

    /// The songs that credit `name`: as the artist, a guest, one half of "A & B", or the album
    /// artist.
    pub(crate) fn credited(&self, name: &str) -> Result<Vec<Credited>> {
        let db = self.connection()?;
        let wanted = name.trim().to_lowercase();
        let pattern = format!(
            "%{}%",
            name.trim()
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        // Three small indexes find the songs first, so only the songs found are read from the table.
        let mut stmt = db.prepare_cached(
            "SELECT id, artist, album_artist, album, json_extract(data,'$.artists') FROM tracks
             WHERE rowid IN (
                SELECT rowid FROM tracks INDEXED BY tracks_artist WHERE artist LIKE ?1 ESCAPE '\\'
                UNION ALL
                SELECT rowid FROM tracks INDEXED BY tracks_album WHERE album_artist LIKE ?1 ESCAPE '\\'
                UNION ALL
                SELECT rowid FROM tracks INDEXED BY tracks_has_artists
                WHERE json_extract(data,'$.artists') IS NOT NULL
                  AND json_extract(data,'$.artists') LIKE ?1 ESCAPE '\\')
             ORDER BY id",
        )?;
        let rows: Vec<(Credited, Option<String>)> = stmt
            .query_map([pattern], |r| {
                Ok((
                    Credited {
                        id: r.get(0)?,
                        artist: r.get(1)?,
                        album_artist: r.get(2)?,
                        album: r.get(3)?,
                    },
                    r.get(4)?,
                ))
            })?
            .collect::<std::result::Result<_, _>>()?;
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let matcher = CreditMatcher::new(&db);
        Ok(rows
            .into_iter()
            .filter(|(c, exact)| {
                matcher.credits(
                    &wanted,
                    &credits(&c.artist),
                    &credits(&c.album_artist),
                    exact.as_deref(),
                )
            })
            .map(|(c, _)| c)
            .collect())
    }

    /// Visit each song's primary artists in the same ID order as `credited`. A guest
    /// or one half of a split name cannot claim the main artist's folder.
    pub(crate) fn visit_artist_paths(&self, mut visit: impl FnMut(&str, &str)) -> Result<()> {
        let db = self.connection()?;
        let matcher = CreditMatcher::new(&db);
        let mut stmt = db.prepare(
            "SELECT artist, album_artist, json_extract(data,'$.artists'), path FROM tracks ORDER BY id"
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let artist = credits(row.get_ref(0)?.as_str()?);
            let album = credits(row.get_ref(1)?.as_str()?);
            let exact = row.get_ref(2)?.as_str_or_null()?;
            let path = row.get_ref(3)?.as_str()?;
            for name in artist.first().into_iter().chain(
                album
                    .first()
                    .filter(|a| artist.first().is_none_or(|b| !a.eq_ignore_ascii_case(b))),
            ) {
                if matcher.credits(&name.to_lowercase(), &artist, &album, exact) {
                    visit(name, path);
                }
            }
        }
        Ok(())
    }
}

struct CreditMatcher {
    rules: CreditRules,
    splits: HashMap<String, Vec<String>>,
}

impl CreditMatcher {
    fn new(db: &rusqlite::Connection) -> Self {
        Self {
            rules: Library::credit_rules_on(db),
            splits: SPLITS.lock().unwrap_or_else(|e| e.into_inner()).clone(),
        }
    }

    fn credits(
        &self,
        wanted: &str,
        artist: &[String],
        album: &[String],
        exact: Option<&str>,
    ) -> bool {
        // A joined credit's names: the listener's choice or MusicBrainz's answer; else as the
        // artist list split it; else the whole name and every part (a page asked for by name).
        let split = |credit: &str| -> Vec<String> {
            let key = credit.trim().to_lowercase();
            if self.rules.choices.contains_key(&key) || self.rules.answers.contains_key(&key) {
                return self.rules.split(credit);
            }
            if let Some(parts) = self.splits.get(&key) {
                return parts.clone();
            }
            let mut names = vec![credit.trim().to_string()];
            names.extend(parts_of(credit));
            names
        };
        let named = |names: &[String]| {
            names
                .iter()
                .any(|c| split(c).iter().any(|p| p.to_lowercase() == wanted))
        };
        let listed = exact
            .and_then(|e| serde_json::from_str::<serde_json::Value>(e).ok())
            .map(|e| crate::model::artist_credits(&e))
            .unwrap_or_default();
        if listed.is_empty() {
            named(artist) || named(album)
        } else {
            listed.iter().any(|a| a.name.to_lowercase() == wanted) || named(album)
        }
    }
}

/// A song that credits an artist, with what places it.
pub(crate) struct Credited {
    pub id: String,
    pub artist: String,
    pub album_artist: String,
    pub album: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credits_split_guests_and_lists() {
        assert_eq!(
            credits("Daft Punk feat. Pharrell Williams"),
            ["Daft Punk", "Pharrell Williams"]
        );
        assert_eq!(credits("İris ft. B"), ["İris", "B"]);
        assert_eq!(credits("A ft. B & C"), ["A", "B", "C"]);
        assert_eq!(credits("Song Maker (feat. Guest)"), ["Song Maker", "Guest"]);
        assert_eq!(credits("Simon & Garfunkel"), ["Simon & Garfunkel"]);
        assert_eq!(credits("A; B"), ["A", "B"]);
        assert_eq!(credits("AC/DC"), ["AC/DC"]);
        assert_eq!(credits("  "), Vec::<String>::new());
    }

    /// The careful guess (step 3) on hard names, both ways. Every part on the left of each name
    /// is an artist the library knows, so only the protection keeps a name whole.
    #[test]
    fn the_guess_splits_lists_and_keeps_band_names() {
        let known: HashSet<String> = [
            "le sserafim",
            "jay",
            "kay",
            "simon",
            "tyler",
            "kool",
            "earth",
            "florence",
            "mumford",
            "bob marley",
            "tina turner",
            "nick cave",
            "duo",
            "bo",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let mut own_albums: HashMap<String, HashSet<String>> = HashMap::new();
        own_albums.insert(
            "duo & bo".into(),
            ["first".to_string(), "second".to_string()].into(),
        );
        let rules = CreditRules {
            known,
            own_albums,
            ..Default::default()
        };
        let split = |name: &str| rules.split(name);
        // Separate artists: at least one part is known, nothing protects the name.
        assert_eq!(
            split("LE SSERAFIM, ILLIT, KATSEYE"),
            ["LE SSERAFIM", "ILLIT", "KATSEYE"]
        );
        assert_eq!(split("Jay & Kay"), ["Jay", "Kay"]);
        assert_eq!(split("Jay and Newcomer"), ["Jay", "Newcomer"]);
        assert_eq!(split("Jay x Newcomer"), ["Jay", "Newcomer"]);
        assert_eq!(split("Newcomer + Jay"), ["Newcomer", "Jay"]);
        assert_eq!(split("Jay, Kay & Newcomer"), ["Jay", "Kay", "Newcomer"]);
        // One artist.
        for one in [
            "Simon & Garfunkel",      // the built-in list
            "Tyler, The Creator",     // the list, and "the creator" is not a name
            "Kool & the Gang",        // the list, and "the gang"
            "Earth, Wind & Fire",     // the list, and "wind", "fire"
            "Florence + the Machine", // the list
            "Mumford & Sons",         // the list, and "sons"
            "Bob Marley & the Wailers",
            "Ike & Tina Turner",         // the list (Tina Turner is known)
            "Nick Cave & The Bad Seeds", // "& The ..." that is not a known artist
            "Duo & Bo",                  // two albums of its own as album artist
            "Jay & K",                   // a part too short
            "Newcomer & Stranger",       // no part known
            "Jay",                       // no join
        ] {
            assert_eq!(split(one), [one], "{one}");
        }
    }

    #[test]
    fn sort_keys_fold_accents_and_use_tags() {
        assert_eq!(sort_key("Ólafur Arnalds", None), "olafur arnalds");
        assert_eq!(sort_key("The Beatles", None), "beatles");
        assert_eq!(
            sort_key("David Bowie", Some("Bowie, David")),
            "bowie, david"
        );
        assert_eq!(sort_key("The The", Some("The The")), "the the");
        assert_eq!(sort_key("'Til Tuesday", None), "til tuesday");
        assert_eq!(index_letter(&sort_key("Ólafur Arnalds", None)), "O");
        assert_eq!(index_letter(&sort_key("10cc", None)), "#");
        assert_eq!(index_letter(&sort_key("宇多田ヒカル", None)), "漢");
    }

    fn song(
        id: &str,
        artist: &str,
        album_artist: &str,
        album: &str,
        plays: i64,
    ) -> crate::model::Track {
        crate::model::Track {
            id: id.into(),
            path: format!("/music/{id}.flac"),
            title: format!("Song {id}"),
            artist: artist.into(),
            album_artist: album_artist.into(),
            album: album.into(),
            duration: 100.,
            play_count: plays,
            added_at: plays,
            ..Default::default()
        }
    }

    #[test]
    fn artist_uses_first_available_cover_in_track_order() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        for (id, album, art) in [
            ("a", "A", None),
            ("b", "B", Some("first")),
            ("c", "A", Some("later")),
        ] {
            let mut track = song(id, "Singer", "Singer", album, 0);
            track.artwork = art.map(str::to_string);
            lib.upsert(&track).unwrap();
        }
        let artists = lib.artists_by("", ArtistChoice::default()).unwrap();
        assert_eq!(artists[0].artwork.as_deref(), Some("first"));
        assert_eq!(artists[0].tracks, 3);
    }

    #[test]
    fn the_list_credits_guests_and_joined_names() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let mut bowie = song("d1", "David Bowie", "David Bowie", "Low", 1);
        bowie.artist_sort = Some("Bowie, David".into());
        for t in [
            bowie,
            song("j1", "Jay", "Jay", "Solo", 5),
            song("k1", "Kay", "Kay", "Alone", 2),
            song("jk", "Jay & Kay", "Jay & Kay", "Together", 3),
            song("sg", "Simon & Garfunkel", "Simon & Garfunkel", "Bridge", 4),
            song(
                "f1",
                "Ólafur Arnalds feat. Guest Singer",
                "Ólafur Arnalds",
                "Re:member",
                9,
            ),
        ] {
            library.upsert(&t).unwrap();
        }
        let names = |choice| {
            library
                .artists_by("", choice)
                .unwrap()
                .into_iter()
                .map(|a| a.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(ArtistChoice::default()),
            [
                "David Bowie",
                "Guest Singer",
                "Jay",
                "Kay",
                "Ólafur Arnalds",
                "Simon & Garfunkel"
            ]
        );
        assert_eq!(
            names(ArtistChoice {
                album_artists_only: true,
                ..Default::default()
            }),
            [
                "David Bowie",
                "Jay",
                "Kay",
                "Ólafur Arnalds",
                "Simon & Garfunkel"
            ]
        );
        assert_eq!(
            names(ArtistChoice {
                order: ArtistOrder::MostPlayed,
                ..Default::default()
            })[..2],
            ["Guest Singer", "Ólafur Arnalds"]
        );
        let jay = library
            .artists("")
            .unwrap()
            .into_iter()
            .find(|a| a.name == "Jay")
            .unwrap();
        assert_eq!((jay.tracks, jay.albums, jay.letter.as_str()), (2, 2, "J"));
        assert_eq!(library.artist_albums("Kay").unwrap().len(), 2);
        assert_eq!(library.top_tracks("Guest Singer", 10).unwrap().len(), 1);
    }

    /// MusicBrainz's artist search (a recorded answer): one artist only for an exact name that
    /// scores 90 or more.
    #[test]
    fn musicbrainz_says_one_artist_by_an_exact_strong_match() {
        let found = serde_json::json!({ "artists": [
            { "name": "Simon & Garfunkel", "score": 100 },
            { "name": "Simon", "score": 95 },
        ]});
        assert!(one_artist_by_search(&found, "simon & garfunkel"));
        assert!(!one_artist_by_search(&found, "Garfunkel"));
        let weak = serde_json::json!({ "artists": [{ "name": "Jay & Kay", "score": 60 }] });
        assert!(!one_artist_by_search(&weak, "Jay & Kay"));
    }

    /// Artist credits: an exact list is used as it is; a joined name is split by the guess; the
    /// listener's choice wins, is kept when the library opens again, and can be taken back;
    /// MusicBrainz's kept answer counts; artist pages and links from songs follow.
    #[test]
    fn credits_follow_lists_choices_and_answers() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let mut listed = song("c3", "Oner, Twoer", "", "Pair", 1);
        listed.artists = ["Oner", "Twoer"]
            .map(|name| crate::model::ArtistCredit {
                id: format!("id-{name}"),
                name: name.into(),
            })
            .to_vec();
        for t in [
            song("c1", "LE SSERAFIM", "LE SSERAFIM", "Solo", 1),
            song("c2", "LE SSERAFIM, ILLIT, KATSEYE", "", "Together", 1),
            listed,
            song("c4", "Simon & Garfunkel", "", "Bridge", 1),
            song("c5", "Newcomer & Stranger", "", "New", 1),
        ] {
            library.upsert(&t).unwrap();
        }
        library
            .set_json(&answer_key("Newcomer & Stranger"), &"separate")
            .unwrap();
        let names = |library: &Library| {
            library
                .artists_by("", ArtistChoice::default())
                .unwrap()
                .into_iter()
                .map(|a| a.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(&library),
            [
                "ILLIT",
                "KATSEYE",
                "LE SSERAFIM",
                "Newcomer",
                "Oner",
                "Simon & Garfunkel",
                "Stranger",
                "Twoer"
            ]
        );
        let ids = |name: &str| {
            let mut ids: Vec<String> = library
                .credited(name)
                .unwrap()
                .into_iter()
                .map(|c| c.id)
                .collect();
            ids.sort();
            ids
        };
        assert_eq!(ids("ILLIT"), ["c2"]);
        assert_eq!(ids("LE SSERAFIM"), ["c1", "c2"]);
        assert_eq!(ids("Twoer"), ["c3"]);
        let joined = library.track("c2").unwrap().unwrap();
        assert_eq!(names_of(&joined), ["LE SSERAFIM", "ILLIT", "KATSEYE"]);
        // The listener's choice wins, both ways, and stays.
        library
            .set_artist_credit_choice("Simon & Garfunkel", Some(CreditChoice::Separate))
            .unwrap();
        library
            .set_artist_credit_choice("le sserafim, illit, katseye", Some(CreditChoice::One))
            .unwrap();
        assert_eq!(names_of(&joined), ["LE SSERAFIM, ILLIT, KATSEYE"]);
        let library = Library::open(dir.path()).unwrap();
        assert_eq!(
            library.artist_credit_choice("Simon & Garfunkel"),
            Some(CreditChoice::Separate)
        );
        let now = names(&library);
        assert!(
            now.contains(&"Garfunkel".to_string())
                && now.contains(&"LE SSERAFIM, ILLIT, KATSEYE".to_string()),
            "{now:?}"
        );
        // Taken back: Needle decides again.
        library
            .set_artist_credit_choice("Simon & Garfunkel", None)
            .unwrap();
        assert_eq!(library.artist_credit_choice("Simon & Garfunkel"), None);
        assert!(names(&library).contains(&"Simon & Garfunkel".to_string()));
    }

    #[test]
    fn compilation_only_artists_can_be_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let mut flagged = song("f1", "Flagged", "", "Hits", 1);
        flagged.compilation = true;
        for t in [
            // Only on a Various Artists album.
            song("v1", "Guest", "Various Artists", "Summer Mix", 1),
            // On one and on an album of their own.
            song("v2", "Owner", "Various Artists", "Summer Mix", 1),
            song("o1", "Owner", "Owner", "Mine", 1),
            // Only on an album without an album artist whose songs name several artists.
            song("u1", "Loose One", "", "Party", 1),
            song("u2", "Loose Two", "", "Party", 1),
            // An album without an album artist, but all theirs.
            song("s1", "Solo", "", "Alone", 1),
            song("s2", "Solo", "", "Alone", 1),
            flagged,
        ] {
            library.upsert(&t).unwrap();
        }
        let names = |choice| {
            library
                .artists_by("", choice)
                .unwrap()
                .into_iter()
                .map(|a| a.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(ArtistChoice::default()).len(), 6);
        assert_eq!(
            names(ArtistChoice {
                compilations_hidden: true,
                ..Default::default()
            }),
            ["Owner", "Solo"]
        );
    }

    #[test]
    fn orders_put_digits_then_latin_then_other_scripts() {
        let mut names = vec!["宇多田", "beatles", "10cc", "abba"];
        names.sort_by_key(|n| order_key(n));
        assert_eq!(names, ["10cc", "abba", "beatles", "宇多田"]);
    }

    #[test]
    fn other_scripts_file_as_phones_file_them() {
        let letter = |name: &str| index_letter(&sort_key(name, None));
        // Korean: the first consonant, doubled ones under their single one.
        assert_eq!(letter("김건모"), "ㄱ");
        assert_eq!(letter("까치산"), "ㄱ");
        assert_eq!(letter("아이유"), "ㅇ");
        assert_eq!(letter("트와이스"), "ㅌ");
        // Japanese kana: the row, katakana with hiragana, voiced with plain.
        assert_eq!(letter("きゃりーぱみゅぱみゅ"), "か");
        assert_eq!(letter("ギルガメッシュ"), "か");
        assert_eq!(letter("ヲタク"), "わ");
        assert_eq!(letter("ヒトリエ"), "は");
        assert_eq!(letter("ぷにぷに電機"), "は");
        // Chinese characters and kanji: one place; a sort tag in kana files them by reading.
        assert_eq!(letter("宇多田ヒカル"), "漢");
        assert_eq!(letter("周杰倫"), "漢");
        assert_eq!(
            index_letter(&sort_key("宇多田ヒカル", Some("うただひかる"))),
            "あ"
        );
        // Katakana sort among hiragana, so one row stays together.
        let mut names = vec!["ナナヲアカリ", "あいみょん", "ねごと", "アイナ"];
        names.sort_by_key(|n| order_key(&sort_key(n, None)));
        assert_eq!(names, ["アイナ", "あいみょん", "ナナヲアカリ", "ねごと"]);
        // Korean, then kana, then Chinese characters.
        let mut names = vec!["周杰倫", "あいみょん", "아이유"];
        names.sort_by_key(|n| order_key(&sort_key(n, None)));
        assert_eq!(names, ["아이유", "あいみょん", "周杰倫"]);
    }
}
