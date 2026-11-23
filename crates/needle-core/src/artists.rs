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
/// The names a credit holds, the main one first, without splitting at `SPLITS_AT` ("Jay & Kay
/// feat. Bo" → ["Jay & Kay", "Bo"]).
pub fn credits(credit: &str) -> Vec<String> {
    let mut main = credit.trim();
    let mut guests = "";
    let lower = main.to_lowercase();
    if let Some(at) = GUESTS.iter().filter_map(|g| lower.find(g)).min() {
        guests = &main[at..];
        main = main[..at].trim();
        // Leave the word itself out ("feat. ", or "(feat. " with its closing bracket).
        let word = GUESTS
            .iter()
            .find(|g| guests.to_lowercase().starts_with(*g))
            .map_or(0, |g| g.len());
        guests = guests[word..].trim().trim_end_matches(')').trim();
    }
    let mut names = vec![];
    for part in [main, guests] {
        let mut pieces = vec![part.to_string()];
        for list in LISTS {
            pieces = pieces
                .iter()
                .flat_map(|p| p.split(list).map(str::to_string).collect::<Vec<_>>())
                .collect();
        }
        // A guest part is a list of guests: "B & C" after "feat." is two people.
        if part == guests {
            for join in [" & ", ", ", " and "] {
                pieces = pieces
                    .iter()
                    .flat_map(|p| p.split(join).map(str::to_string).collect::<Vec<_>>())
                    .collect();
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
    let mut parts = vec![name.trim().to_string()];
    for join in SPLITS_AT {
        parts = parts
            .iter()
            .flat_map(|p| {
                p.split(join)
                    .map(|s| s.trim().to_string())
                    .collect::<Vec<_>>()
            })
            .filter(|p| !p.is_empty())
            .collect();
    }
    if parts.len() > 1 { parts } else { vec![] }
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
        let key = name.trim().to_lowercase();
        let parts = parts_of(name);
        if parts.is_empty() {
            return vec![name.trim().to_string()];
        }
        let decided = self
            .choices
            .get(&key)
            .or_else(|| self.answers.get(&key))
            .copied()
            .unwrap_or_else(|| guess(name, &parts, &self.known, &self.own_albums));
        match decided {
            CreditChoice::One => vec![name.trim().to_string()],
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
    let splits = SPLITS.lock().unwrap_or_else(|e| e.into_inner());
    let mut names: Vec<String> = vec![];
    for credit in credits(&track.artist) {
        // Kept whole: the song's own spelling.
        let parts = splits
            .get(&credit.to_lowercase())
            .filter(|parts| parts.len() > 1)
            .cloned()
            .unwrap_or_else(|| vec![credit.clone()]);
        for part in parts {
            if !names.iter().any(|n| n.eq_ignore_ascii_case(&part)) {
                names.push(part);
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

    /// What decides how joined credits split now (one read of the kept choices and answers).
    pub(crate) fn credit_rules(&self) -> CreditRules {
        let mut rules = CreditRules::default();
        let Ok(db) = self.connection() else {
            return rules;
        };
        if let Ok(mut stmt) =
            db.prepare("SELECT key, value FROM settings WHERE key LIKE 'artist-credit%'")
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

impl Library {
    /// The artist list: one row per person or band a song credits (guests after "feat." too,
    /// and both halves of "A & B" when both have songs of their own), filtered by an
    /// expression, in the order chosen.
    pub fn artists_by(&self, expression: &str, choice: ArtistChoice) -> Result<Vec<ArtistSummary>> {
        let (source, parameters) = crate::browse::filtered_source(expression)?;
        let db = self.connection()?;
        let mut stmt = db.prepare(&format!(
            "SELECT t.artist, t.album_artist, t.album, t.duration, t.play_count, t.added_at,
                json_extract(t.data,'$.artwork'), json_extract(t.data,'$.artist_sort'),
                json_extract(t.data,'$.album_artist_sort'), json_extract(t.data,'$.compilation'),
                json_extract(t.data,'$.artists')
             FROM {source}"
        ))?;
        struct Row {
            artist: String,
            album_artist: String,
            album: String,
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
        let rows: Vec<Row> = stmt
            .query_map(rusqlite::params_from_iter(parameters), |r| {
                Ok(Row {
                    artist: r.get(0)?,
                    album_artist: r.get(1)?,
                    album: r.get(2)?,
                    duration: r.get(3)?,
                    play_count: r.get(4)?,
                    added_at: r.get(5)?,
                    artwork: r.get(6)?,
                    artist_sort: r.get(7)?,
                    album_artist_sort: r.get(8)?,
                    compilation: r.get::<_, Option<i64>>(9)?.unwrap_or(0) != 0,
                    exact: r
                        .get::<_, Option<String>>(10)?
                        .and_then(|j| serde_json::from_str::<serde_json::Value>(&j).ok())
                        .map(|v| {
                            crate::model::artist_credits(&v)
                                .into_iter()
                                .map(|a| a.name)
                                .collect()
                        })
                        .unwrap_or_default(),
                })
            })?
            .collect::<std::result::Result<_, _>>()?;
        // What decides how joined credits split: the listener's choices, MusicBrainz's answers,
        // the names with songs of their own (as the main credit, or in an exact list), the
        // album artists' own albums.
        let mut rules = self.credit_rules();
        rules.known = rows
            .iter()
            .flat_map(|r| {
                if r.exact.is_empty() {
                    credits(&r.artist)
                } else {
                    r.exact.clone()
                }
            })
            .map(|n| n.to_lowercase())
            .collect();
        for row in &rows {
            if !row.album_artist.trim().is_empty() {
                rules
                    .own_albums
                    .entry(row.album_artist.trim().to_lowercase())
                    .or_default()
                    .insert(row.album.to_lowercase());
            }
        }
        // Joined credits with no exact list and nothing decided yet: asked of MusicBrainz in the
        // background (lookups on), and the splits kept for links from songs.
        let mut ask = vec![];
        {
            // Each read puts its own splits over the kept ones (a search lists some songs only).
            let mut splits = SPLITS.lock().unwrap_or_else(|e| e.into_inner());
            let mut seen = HashSet::new();
            for row in rows.iter().filter(|r| r.exact.is_empty()) {
                for credit in credits(&row.artist)
                    .into_iter()
                    .chain(credits(&row.album_artist))
                {
                    let key = credit.to_lowercase();
                    if parts_of(&credit).is_empty() || !seen.insert(key.clone()) {
                        continue;
                    }
                    if !rules.choices.contains_key(&key) && !rules.answers.contains_key(&key) {
                        ask.push(credit.clone());
                    }
                    splits.insert(key, rules.split(&credit));
                }
            }
        }
        if self.settings().is_ok_and(|s| s.online_media) {
            let asked: HashSet<String> = {
                let db = self.connection()?;
                let mut stmt =
                    db.prepare("SELECT key FROM settings WHERE key LIKE 'artist-credit-mb:%'")?;
                stmt.query_map([], |r| r.get::<_, String>(0))?
                    .flatten()
                    .collect()
            };
            ask.retain(|c| !asked.contains(&answer_key(c)));
            ask_musicbrainz(self.clone(), ask);
        }
        // Albums without an album artist whose songs name more than one main artist: shown as
        // "Various artists", so they count as compilations too.
        let mut untagged: HashMap<String, HashSet<String>> = HashMap::new();
        for row in rows.iter().filter(|r| r.album_artist.trim().is_empty()) {
            if let Some(main) = credits(&row.artist).into_iter().next() {
                untagged
                    .entry(row.album.to_lowercase())
                    .or_default()
                    .insert(main.to_lowercase());
            }
        }
        let mut tallies: HashMap<String, Tally> = HashMap::new();
        for row in &rows {
            let compilation = row.compilation
                || is_various(&row.album_artist)
                || (row.album_artist.trim().is_empty()
                    && untagged
                        .get(&row.album.to_lowercase())
                        .is_some_and(|artists| artists.len() > 1));
            let mut names = vec![];
            if row.exact.is_empty() {
                for (i, credit) in credits(&row.artist).into_iter().enumerate() {
                    let split = rules.split(&credit);
                    let alone = split.len() == 1;
                    for name in split {
                        names.push((name, i == 0 && alone));
                    }
                }
            } else {
                // The exact list: nothing guessed.
                for (i, name) in row.exact.iter().enumerate() {
                    names.push((name.clone(), i == 0));
                }
            }
            let album_artists: HashSet<String> = credits(&row.album_artist)
                .into_iter()
                .flat_map(|c| rules.split(&c))
                .map(|n| n.to_lowercase())
                .collect();
            for (n, (name, main)) in names.into_iter().enumerate() {
                let key = name.to_lowercase();
                let tally = tallies.entry(key.clone()).or_insert_with(|| Tally {
                    name: name.clone(),
                    ..Default::default()
                });
                // The sort tag belongs to the song's one main artist.
                if main && n == 0 && tally.sort_tag.is_none() {
                    tally.sort_tag = row.artist_sort.clone().filter(|s| !s.trim().is_empty());
                }
                if album_artists.contains(&key) {
                    tally.album_artist = true;
                    if tally.sort_tag.is_none() && row.album_artist.eq_ignore_ascii_case(&name) {
                        tally.sort_tag = row
                            .album_artist_sort
                            .clone()
                            .filter(|s| !s.trim().is_empty());
                    }
                }
                tally.own |= !compilation;
                tally.albums.insert(row.album.to_lowercase());
                tally.tracks += 1;
                tally.duration += row.duration;
                tally.play_count += row.play_count;
                tally.added_at = tally.added_at.max(row.added_at);
                if tally.artwork.is_none() {
                    tally.artwork = row.artwork.clone();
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
        let mut stmt = db.prepare(
            "SELECT id, artist, album_artist, album, json_extract(data,'$.artists') FROM tracks
             WHERE artist LIKE ?1 ESCAPE '\\' OR album_artist LIKE ?1 ESCAPE '\\'
                OR json_extract(data,'$.artists') LIKE ?1 ESCAPE '\\'",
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
        let rules = self.credit_rules();
        let splits = SPLITS.lock().unwrap_or_else(|e| e.into_inner()).clone();
        // A joined credit's names: the listener's choice or MusicBrainz's answer; else as the
        // artist list split it; else the whole name and every part (a page asked for by name).
        let split = |credit: &str| -> Vec<String> {
            let key = credit.trim().to_lowercase();
            if rules.choices.contains_key(&key) || rules.answers.contains_key(&key) {
                return rules.split(credit);
            }
            if let Some(parts) = splits.get(&key) {
                return parts.clone();
            }
            let mut names = vec![credit.trim().to_string()];
            names.extend(parts_of(credit));
            names
        };
        let named = |credit: &str| {
            credits(credit)
                .iter()
                .any(|c| split(c).iter().any(|p| p.to_lowercase() == wanted))
        };
        Ok(rows
            .into_iter()
            .filter(|(c, exact)| {
                let listed = exact
                    .as_deref()
                    .and_then(|e| serde_json::from_str::<serde_json::Value>(e).ok())
                    .map(|e| crate::model::artist_credits(&e))
                    .unwrap_or_default();
                if listed.is_empty() {
                    named(&c.artist) || named(&c.album_artist)
                } else {
                    listed.iter().any(|a| a.name.to_lowercase() == wanted) || named(&c.album_artist)
                }
            })
            .map(|(c, _)| c)
            .collect())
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
