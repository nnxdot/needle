//! CUE sheets: one audio file holding a whole album, with a `.cue` file that marks where each
//! track starts. Each track becomes a song of its own, pointing at a stretch of the audio file.
use crate::{database::Library, model::Track};
use anyhow::{Context, Result};
use lofty::{
    file::{AudioFile, TaggedFileExt},
    prelude::{Accessor, ItemKey},
    probe::Probe,
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub title: String,
    pub performer: String,
    pub genre: String,
    pub date: String,
    pub tracks: Vec<CueTrack>,
}

impl Sheet {
    fn recordings(&self) -> HashSet<&str> {
        self.tracks.iter().map(|t| t.file.as_str()).collect()
    }

    /// Resolve each FILE just once, including any search for another extension.
    fn resolve(&self, folder: &Path) -> HashMap<&str, PathBuf> {
        self.recordings()
            .into_iter()
            .filter_map(|file| Some((file, locate(folder, file)?.canonicalize().ok()?)))
            .collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CueTrack {
    pub number: i64,
    pub file: String,
    pub title: String,
    pub performer: String,
    /// Seconds into `file` where the track starts (INDEX 01).
    pub start: f64,
}

/// Read a cue sheet's text, whatever its encoding: UTF-8 (with or without BOM), else Latin-1.
fn text(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    }
}

/// The value after a keyword: a quoted string, or the rest of the line.
fn value(rest: &str) -> String {
    let rest = rest.trim();
    if let Some(stripped) = rest.strip_prefix('"') {
        stripped.split('"').next().unwrap_or_default().to_string()
    } else {
        rest.to_string()
    }
}

/// `mm:ss:ff` with 75 frames a second.
fn time(value: &str) -> Option<f64> {
    let mut parts = value.trim().split(':').map(|p| p.parse::<f64>().ok());
    let (m, s, f) = (parts.next()??, parts.next()??, parts.next()??);
    Some(m * 60. + s + f / 75.)
}

pub fn parse(bytes: &[u8]) -> Sheet {
    let mut sheet = Sheet::default();
    let mut file = String::new();
    let mut current: Option<CueTrack> = None;
    for line in text(bytes).lines() {
        let line = line.trim();
        let (keyword, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        match keyword.to_ascii_uppercase().as_str() {
            "FILE" => {
                // The file name is quoted, or runs up to the type word at the end.
                let rest = rest.trim();
                file = if rest.starts_with('"') {
                    value(rest)
                } else {
                    rest.rsplit_once(' ')
                        .map(|(name, _)| name)
                        .unwrap_or(rest)
                        .to_string()
                };
            }
            "TRACK" => {
                if let Some(track) = current.take().filter(|t| t.start >= 0.) {
                    sheet.tracks.push(track);
                }
                let number = rest
                    .split_whitespace()
                    .next()
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(0);
                current = Some(CueTrack {
                    number,
                    file: file.clone(),
                    start: -1.,
                    ..Default::default()
                });
            }
            "TITLE" => match current.as_mut() {
                Some(track) => track.title = value(rest),
                None => sheet.title = value(rest),
            },
            "PERFORMER" => match current.as_mut() {
                Some(track) => track.performer = value(rest),
                None => sheet.performer = value(rest),
            },
            "INDEX" => {
                let mut parts = rest.split_whitespace();
                if parts.next() == Some("01")
                    && let (Some(track), Some(start)) =
                        (current.as_mut(), parts.next().and_then(time))
                {
                    track.start = start;
                }
            }
            "REM" => {
                let (key, rest) = rest
                    .trim()
                    .split_once(char::is_whitespace)
                    .unwrap_or((rest, ""));
                match key.to_ascii_uppercase().as_str() {
                    "GENRE" => sheet.genre = value(rest),
                    "DATE" => sheet.date = value(rest),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if let Some(track) = current.filter(|t| t.start >= 0.) {
        sheet.tracks.push(track);
    }
    sheet
}

/// The audio file a cue sheet names, looked up beside the sheet. Also tries other extensions,
/// because sheets often still name the `.wav` a CD was ripped to before it was compressed.
fn locate(folder: &Path, name: &str) -> Option<PathBuf> {
    let direct = folder.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    let stem = Path::new(name)
        .file_stem()?
        .to_string_lossy()
        .to_lowercase();
    fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.file_stem()
                .is_some_and(|s| s.to_string_lossy().to_lowercase() == stem)
                && p.extension().is_some_and(|e| {
                    crate::scan::EXTENSIONS.contains(&e.to_string_lossy().to_lowercase().as_str())
                })
        })
}

fn sheets_in(root: &Path) -> impl Iterator<Item = PathBuf> {
    walkdir::WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cue")))
}

/// Audio files the cue sheets under this root split into tracks.
pub fn covered_files(root: &Path) -> HashSet<PathBuf> {
    covered_by(&sheets_in(root).collect::<Vec<_>>())
}

/// What the sheets on disk name, including arrivals we have never imported.
/// The database separately tells us which recording each track used last time.
#[derive(Default)]
pub(crate) struct SheetIndex {
    by_audio: BTreeMap<RecordingKey, HashSet<PathBuf>>,
    by_sheet: BTreeMap<PathBuf, IndexedSheet>,
    locked: BTreeSet<PathBuf>,
    last_retry: PathBuf,
}

struct IndexedSheet {
    path: PathBuf,
    keys: HashSet<RecordingKey>,
}

#[derive(Clone, Eq, Hash, Ord, PartialEq, PartialOrd)]
enum RecordingKey {
    Exact(PathBuf),
    Fallback(PathBuf),
}

// FILE may name a recording that doesn't exist yet. Match ordinary and verbatim
// Windows paths and resolve ".." without needing to open the recording.
fn path_key(path: &Path) -> PathBuf {
    use std::path::Component;
    #[cfg(windows)]
    let path = {
        let name = path.to_string_lossy().replace('/', r"\").to_lowercase();
        match name.strip_prefix(r"\\?\unc\") {
            Some(unc) => PathBuf::from(format!(r"\\{unc}")),
            None => PathBuf::from(name.strip_prefix(r"\\?\").unwrap_or(&name)),
        }
    };
    #[cfg(not(windows))]
    let path = path.to_owned();
    if path.components().any(|part| part == Component::ParentDir) {
        let mut key = PathBuf::new();
        for part in path.components() {
            if part == Component::ParentDir {
                key.pop();
            } else {
                key.push(part);
            }
        }
        return key;
    }
    path
}

fn fallback_key(folder: &Path, file: &Path) -> Option<RecordingKey> {
    let stem = file.file_stem()?.to_string_lossy().to_lowercase();
    Some(RecordingKey::Fallback(path_key(&folder.join(stem))))
}

impl SheetIndex {
    pub fn discover(_library: &Library, roots: &[String]) -> Self {
        let mut index = Self::default();
        // A case-only rename while stopped leaves the old spelling in the library.
        // Keep it until the sheet or one of its recordings is actually touched.
        #[cfg(windows)]
        let previous = PreviousSheets::load(_library).unwrap_or_default();
        for path in roots.iter().flat_map(|root| sheets_in(Path::new(root))) {
            let path = path.as_path();
            #[cfg(windows)]
            let path = previous.renamed(path).unwrap_or(path);
            let _ = read_sheet(path, Some(&mut index));
        }
        index
    }

    pub fn has_retries(&self) -> bool {
        !self.locked.is_empty()
    }

    // Rotate past persistent locks. An unrelated edit pays for at most a few
    // opens, and a failed open needs neither a database lookup nor a warning.
    pub fn retry_batch(&mut self) -> Vec<PathBuf> {
        use std::ops::Bound::{Excluded, Unbounded};
        let mut batch: Vec<_> = self
            .locked
            .range::<PathBuf, _>((Excluded(&self.last_retry), Unbounded))
            .chain(&self.locked)
            .take(self.locked.len().min(8))
            .cloned()
            .collect();
        if let Some(last) = batch.last() {
            self.last_retry.clone_from(last);
        }
        batch.retain(|path| match fs::File::open(path) {
            Err(e) if !sheet_gone(path, &e) => false,
            _ => self.locked.remove(path),
        });
        batch
    }

    fn replace(&mut self, path: &Path, sheet: &Sheet) {
        self.locked.remove(path);
        let name = path_key(path);
        if let Some(previous) = self.by_sheet.remove(&name) {
            for key in previous.keys {
                let owners = self.by_audio.get_mut(&key).unwrap();
                owners.remove(&previous.path);
                if owners.is_empty() {
                    self.by_audio.remove(&key);
                }
            }
        }
        let Some(folder) = path.parent() else { return };
        let mut keys = HashSet::new();
        for file in sheet.recordings() {
            let direct = folder.join(file);
            keys.insert(RecordingKey::Exact(path_key(&direct)));
            // Only locate()'s fallback looks beside the sheet for another extension.
            if !direct.is_file() {
                keys.extend(fallback_key(folder, Path::new(file)));
            }
        }
        if !keys.is_empty() {
            for key in &keys {
                self.by_audio
                    .entry(key.clone())
                    .or_default()
                    .insert(path.to_owned());
            }
            self.by_sheet.insert(
                name,
                IndexedSheet {
                    path: path.to_owned(),
                    keys,
                },
            );
        }
    }

    pub fn candidates(&self, audio: &Path) -> impl Iterator<Item = &PathBuf> {
        let exact = RecordingKey::Exact(path_key(audio));
        let fallback = audio
            .parent()
            .and_then(|folder| fallback_key(folder, audio));
        self.by_audio
            .get(&exact)
            .into_iter()
            .chain(fallback.and_then(|key| self.by_audio.get(&key)))
            .flatten()
    }

    // Either end can disappear before a sheet has ever been imported. A fallback
    // is always beside the sheet, so the sheet range already covers its folder.
    pub fn under(&self, path: &Path) -> impl Iterator<Item = &PathBuf> {
        let key = path_key(path);
        let prefix = key.clone();
        let sheets = self
            .by_sheet
            .range(key.clone()..)
            .take_while(move |(name, _)| name.starts_with(&prefix))
            .map(|(_, sheet)| &sheet.path);
        let owners = self
            .by_audio
            .range(RecordingKey::Exact(key.clone())..)
            .take_while(move |(name, _)| {
                matches!(name, RecordingKey::Exact(file) if file.starts_with(&key))
            })
            .flat_map(|(_, sheets)| sheets);
        sheets.chain(owners)
    }

    #[cfg(windows)]
    pub fn current_name(&self, library: &Library, path: &Path) -> Result<PathBuf> {
        // A notification can include just the new spelling of an indexed sheet.
        let old = self
            .by_sheet
            .get(&path_key(path))
            .map_or(path, |sheet| &sheet.path);
        Ok(renamed_sheet(library, old)?.unwrap_or_else(|| old.to_owned()))
    }
}

#[cfg(windows)]
#[derive(Default)]
pub(crate) struct PreviousSheets(HashMap<PathBuf, (PathBuf, Option<String>)>);

#[cfg(windows)]
impl PreviousSheets {
    pub fn load(library: &Library) -> Result<Self> {
        let db = library.connection()?;
        // The partial index on cue.audio limits this to split tracks.
        let mut statement = db.prepare(
            "SELECT path,missing,CASE WHEN missing THEN json_extract(data,'$.cue_sheet_hash') END
             FROM tracks WHERE json_extract(data,'$.cue.audio') IS NOT NULL",
        )?;
        let mut rows = statement.query([])?;
        let mut names = HashMap::new();
        while let Some(row) = rows.next()? {
            let Some((sheet, _)) = row.get_ref(0)?.as_str()?.rsplit_once('#') else {
                continue;
            };
            let key = path_key(Path::new(sheet));
            // A live spelling always wins over a retired one. A retired
            // spelling needs a matching sheet hash before we reuse its ID.
            if !row.get::<_, bool>(1)? {
                names.insert(key, (PathBuf::from(sheet), None));
            } else if let Some(hash) = row.get_ref(2)?.as_str_or_null()? {
                names
                    .entry(key)
                    .or_insert_with(|| (PathBuf::from(sheet), Some(hash.to_owned())));
            }
        }
        Ok(Self(names))
    }

    pub fn renamed(&self, current: &Path) -> Option<&Path> {
        let (old, hash) = self.0.get(&path_key(current))?;
        if old == current {
            return None;
        }
        if let Some(hash) = hash
            && blake3::hash(&fs::read(current).ok()?).to_hex().as_str() != hash
        {
            return None;
        }
        Some(old)
    }
}

fn sheet_gone(path: &Path, error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
    ) || path.is_dir()
}

fn read_sheet(path: &Path, index: Option<&mut SheetIndex>) -> std::io::Result<(Vec<u8>, Sheet)> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if sheet_gone(path, &e) => Vec::new(),
        Err(e) => {
            // A locked sheet may never get another notification of its own.
            if let Some(index) = index {
                index.locked.insert(path.to_owned());
            }
            return Err(e);
        }
    };
    let sheet = parse(&bytes);
    if let Some(index) = index {
        index.replace(path, &sheet);
    }
    Ok((bytes, sheet))
}

/// Audio files these cue sheets split into tracks.
pub fn covered_by(sheets: &[PathBuf]) -> HashSet<PathBuf> {
    let mut covered = HashSet::new();
    for path in sheets {
        let Ok(bytes) = fs::read(path) else { continue };
        let folder = path.parent().unwrap_or(Path::new("."));
        covered.extend(parse(&bytes).resolve(folder).into_values());
    }
    covered
}

/// Active split tracks and their recordings. Limit the lookup to this sheet's
/// "path#number" range, even when a file or directory name itself contains '#'.
pub(crate) fn active_tracks(library: &Library, cue: &Path) -> Result<Vec<(String, String)>> {
    let db = library.connection()?;
    let (first, after) = crate::database::paths_inside(&cue.to_string_lossy(), '#');
    let mut statement = db.prepare_cached(
        "SELECT path, json_extract(data,'$.cue.audio') FROM tracks
         WHERE path>=?1 AND path<?2 AND missing=0 AND json_extract(data,'$.cue') IS NOT NULL",
    )?;
    let mut tracks = Vec::new();
    let mut rows = statement.query([&first, &after])?;
    while let Some(row) = rows.next()? {
        let path: String = row.get(0)?;
        if path
            .strip_prefix(&first)
            .is_some_and(|n| n.parse::<i64>().is_ok())
        {
            tracks.push((path, row.get(1)?));
        }
    }
    Ok(tracks)
}

#[cfg(windows)]
pub(crate) fn changed_case(old: &Path) -> Option<PathBuf> {
    let actual = old.canonicalize().ok()?;
    (actual != old && path_key(&actual) == path_key(old)).then_some(actual)
}

/// Windows lets us open both spellings. Move the renamed sheet or directory
/// before import, including missing track numbers and whole songs in the folder.
#[cfg(windows)]
pub(crate) fn renamed_sheet(library: &Library, old: &Path) -> Result<Option<PathBuf>> {
    let Some(actual) = changed_case(old) else {
        return Ok(None);
    };
    let scope = old
        .ancestors()
        .zip(actual.ancestors())
        .find(|(from, to)| from.parent() == to.parent())
        .map_or(old, |(from, _)| from);
    let separator = if scope == old {
        '#'
    } else {
        std::path::MAIN_SEPARATOR
    };
    let (first, after) = crate::database::paths_inside(&scope.to_string_lossy(), separator);
    let mut db = library.connection()?;
    let tx = db.transaction()?;
    let paths: Vec<(String, bool)> = tx
        .prepare_cached(
            "SELECT path,json_extract(data,'$.cue') IS NOT NULL
             FROM tracks WHERE path>=?1 AND path<?2",
        )?
        .query_map([first, after], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let rename = |from: &str, to: &str| {
        tx.prepare_cached(
            "UPDATE tracks SET path=?2,data=json_set(data,'$.path',?2) WHERE path=?1",
        )?
        .execute([from, to])
    };
    for (path, split) in paths {
        let file = if split {
            let Some((sheet, _)) = path
                .rsplit_once('#')
                .filter(|(_, n)| n.parse::<i64>().is_ok())
            else {
                continue;
            };
            sheet
        } else {
            &path
        };
        let current = if Path::new(file) == old {
            actual.clone()
        } else if scope != old
            && let Some(current) = changed_case(Path::new(file))
        {
            current
        } else {
            // A sheet removed in the same batch still needs its old recording lookup.
            continue;
        };
        let new = format!("{}{}", current.display(), &path[file.len()..]);
        if let Some(destination) = Library::track_by_path_on(&tx, &new)? {
            if !destination.missing {
                tx.execute("UPDATE tracks SET missing=1 WHERE path=?", [&path])?;
                continue;
            }
            // Swap the retired row into the vacated spelling. Keep both IDs
            // and let update_sheet see the recording the active row used.
            let temporary = uuid::Uuid::new_v4().to_string();
            rename(&new, &temporary)?;
            rename(&path, &new)?;
            rename(&temporary, &path)?;
        } else {
            rename(&path, &new)?;
        }
    }
    tx.commit()?;
    Ok(Some(actual))
}

/// Add or update the songs of one cue sheet. Returns how many were new or changed.
pub fn import_sheet(library: &Library, cue: &Path) -> Result<usize> {
    Ok(update_sheet(library, &cue.canonicalize()?, None)?.changed)
}

/// A sheet can release recordings even when its track numbers stay the same.
#[derive(Default)]
pub(crate) struct SheetUpdate {
    pub changed: usize,
    pub previous: HashSet<PathBuf>,
    pub covered: HashSet<PathBuf>,
}

/// A removed sheet has no entries left. Its tracks still carry the paths needed to
/// restore whole recordings, including when the sheet's entire directory disappeared.
pub(crate) fn update_sheet(
    library: &Library,
    cue: &Path,
    index: Option<&mut SheetIndex>,
) -> Result<SheetUpdate> {
    let folder = cue.parent().context("A cue sheet needs a folder")?;
    let watching = index.is_some();
    let (bytes, sheet) = read_sheet(cue, index)?;
    // The later of two timestamps can mask edits to the other file.
    let sheet_hash = blake3::hash(&bytes).to_hex().to_string();
    let old = active_tracks(library, cue)?;
    let mut update = SheetUpdate::default();
    let mut seen = HashSet::new();
    let files = sheet.resolve(folder);
    let mut recordings = HashMap::new();
    let now = chrono::Utc::now().timestamp();
    for (i, entry) in sheet.tracks.iter().enumerate() {
        let Some(audio) = files.get(entry.file.as_str()) else {
            continue;
        };
        let audio_meta = fs::metadata(audio)?;
        let modified = audio_meta
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as i64;
        let path = format!("{}#{}", cue.to_string_lossy(), entry.number);
        seen.insert(path.clone());
        let previous = library.track_by_path(&path)?;
        if previous.as_ref().is_some_and(|t| {
            t.modified_at == modified
                && t.file_size == audio_meta.len() as i64
                && t.cue_sheet_hash.as_ref() == Some(&sheet_hash)
                && !t.missing
                && t.cue
                    .as_ref()
                    .is_some_and(|span| Path::new(&span.audio) == audio)
                && t.content_hash.starts_with("cue2:")
        }) {
            continue;
        }
        // Whole-file facts come from the audio file itself.
        let (properties, tags) = match Probe::open(audio).and_then(|p| p.read()) {
            Ok(tagged) => {
                let properties = tagged.properties().clone();
                (
                    Some(properties),
                    tagged.primary_tag().or_else(|| tagged.first_tag()).cloned(),
                )
            }
            Err(_) => (None, None),
        };
        let file_duration = properties
            .as_ref()
            .map(|p| p.duration().as_secs_f64())
            .unwrap_or(0.);
        // A track ends where the next one in the same file starts, or at the end of the file.
        let end = sheet
            .tracks
            .get(i + 1)
            .filter(|next| next.file == entry.file)
            .map(|next| next.start);
        let duration = end.unwrap_or(file_duration) - entry.start;
        let artwork = tags
            .as_ref()
            .and_then(|tag| {
                let pictures = tag.pictures();
                pictures
                    .iter()
                    .find(|p| p.pic_type() == lofty::picture::PictureType::CoverFront)
                    .or_else(|| pictures.first())
                    .cloned()
            })
            .filter(|p| p.data().len() <= 20 * 1024 * 1024)
            .and_then(|picture| {
                let destination = library
                    .directory
                    .join("artwork")
                    .join(format!("{}.img", blake3::hash(picture.data()).to_hex()));
                (destination.exists() || fs::write(&destination, picture.data()).is_ok())
                    .then(|| destination.to_string_lossy().to_string())
            })
            .or_else(|| crate::scan::folder_cover(folder));
        let album = if sheet.title.is_empty() {
            tags.as_ref()
                .and_then(|t| t.album().map(|a| a.to_string()))
                .unwrap_or_default()
        } else {
            sheet.title.clone()
        };
        let album_artist = if sheet.performer.is_empty() {
            tags.as_ref()
                .and_then(|t| t.get_string(ItemKey::AlbumArtist).map(str::to_string))
                .unwrap_or_default()
        } else {
            sheet.performer.clone()
        };
        let artist = if entry.performer.is_empty() {
            album_artist.clone()
        } else {
            entry.performer.clone()
        };
        let recording = match recordings.entry(audio) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(crate::scan::full_hash(audio)?)
            }
        };
        let identity = format!(
            "cue2:{}",
            blake3::hash(
                format!(
                    "{recording}:{}:{:?}",
                    entry.start.to_bits(),
                    end.map(f64::to_bits)
                )
                .as_bytes()
            )
            .to_hex()
        );
        let mut track = Track {
            id: previous
                .as_ref()
                .map(|t| t.id.clone())
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
            path,
            title: if entry.title.is_empty() {
                format!("Track {}", entry.number)
            } else {
                entry.title.clone()
            },
            artist,
            album,
            album_artist,
            genre: sheet.genre.clone(),
            year: sheet
                .date
                .get(..4)
                .and_then(|y| y.parse().ok())
                .unwrap_or(0),
            track_number: entry.number,
            disc: 1,
            duration: duration.max(0.),
            sample_rate: properties
                .as_ref()
                .and_then(|p| p.sample_rate())
                .unwrap_or(0) as i64,
            bit_depth: properties.as_ref().and_then(|p| p.bit_depth()).unwrap_or(0) as i64,
            channels: properties.as_ref().and_then(|p| p.channels()).unwrap_or(0) as i64,
            bitrate: properties
                .as_ref()
                .and_then(|p| p.audio_bitrate())
                .unwrap_or(0) as i64,
            format: audio
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_uppercase(),
            added_at: previous.as_ref().map(|t| t.added_at).unwrap_or(now),
            modified_at: modified,
            file_size: audio_meta.len() as i64,
            // Hash each recording once per sheet, and bind the identity to the played span.
            content_hash: identity,
            rating: previous.as_ref().map(|t| t.rating).unwrap_or(0),
            play_count: previous.as_ref().map(|t| t.play_count).unwrap_or(0),
            last_played: previous.as_ref().and_then(|t| t.last_played),
            artwork,
            cue: Some(crate::model::CueSpan {
                audio: audio.to_string_lossy().to_string(),
                start: entry.start,
                end,
            }),
            cue_sheet_hash: Some(sheet_hash.clone()),
            metadata_version: crate::scan::METADATA_VERSION,
            ..Default::default()
        };
        if let Some(previous) = &previous
            && previous.cue == track.cue
            && previous
                .analysis_audio_hash
                .as_ref()
                .is_some_and(|identity| {
                    crate::scan::audio_identity(audio).ok().as_ref() == Some(identity)
                })
        {
            crate::scan::preserve_loudness(previous, &mut track);
        }
        library.upsert(&track)?;
        update.changed += 1;
    }
    update.covered = files.into_values().collect();
    // Keep retired entries (and their history) but make them unavailable.
    let db = library.connection()?;
    for (path, audio) in old {
        if !seen.contains(&path) {
            update.changed += db.execute(
                "UPDATE tracks SET missing=1 WHERE path=? AND missing=0",
                [path],
            )?;
        }
        if watching {
            update.previous.insert(PathBuf::from(audio));
        }
    }
    // A song imported earlier as the whole album file is now its tracks.
    for audio in &update.covered {
        db.prepare_cached("DELETE FROM tracks WHERE path=?")?
            .execute([audio.to_string_lossy()])?;
    }
    Ok(update)
}

/// Upgrade legacy size-based identities before a caller trusts them for association.
pub(crate) fn refresh_identities(library: &Library) -> Result<()> {
    let db = library.connection()?;
    let mut statement = db.prepare("SELECT path FROM tracks WHERE json_extract(data,'$.cue') IS NOT NULL AND content_hash NOT LIKE 'cue2:%'")?;
    let paths = statement
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let sheets: std::collections::HashSet<_> = paths
        .iter()
        .filter_map(|p| p.rsplit_once('#').map(|(p, _)| p.to_owned()))
        .collect();
    for sheet in sheets {
        // Unavailable sheets remain in history, with identities excluded by callers.
        if Path::new(&sheet).is_file() {
            import_sheet(library, Path::new(&sheet))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: &str = "\u{FEFF}REM GENRE \"Jazz\"
REM DATE 1959
PERFORMER \"Miles Quintet\"
TITLE \"Kind of Test\"
FILE \"album.wav\" WAVE
  TRACK 01 AUDIO
    TITLE \"So What\"
    INDEX 01 00:00:00
  TRACK 02 AUDIO
    TITLE \"Freddie\"
    PERFORMER \"Guest Player\"
    INDEX 00 00:09:50
    INDEX 01 00:10:00
  TRACK 03 AUDIO
    TITLE \"Blue\"
    INDEX 01 00:20:37
";

    #[test]
    fn parses_tracks_times_and_album_details() {
        let sheet = parse(SHEET.as_bytes());
        assert_eq!(
            (sheet.title.as_str(), sheet.performer.as_str()),
            ("Kind of Test", "Miles Quintet")
        );
        assert_eq!(
            (sheet.genre.as_str(), sheet.date.as_str()),
            ("Jazz", "1959")
        );
        assert_eq!(sheet.tracks.len(), 3);
        assert_eq!(sheet.tracks[1].title, "Freddie");
        assert_eq!(sheet.tracks[1].performer, "Guest Player");
        assert_eq!(sheet.tracks[1].start, 10.);
        assert!((sheet.tracks[2].start - (20. + 37. / 75.)).abs() < 1e-9);
        assert!(sheet.tracks.iter().all(|t| t.file == "album.wav"));
    }

    #[test]
    fn imports_each_track_and_plays_only_its_part() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("library")).unwrap();
        let music = dir.path().join("music");
        fs::create_dir(&music).unwrap();
        // 30 s of silence at 8 kHz; each track's start is marked by one loud sample.
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 8000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(music.join("album.wav"), spec).unwrap();
        for i in 0..8000 * 30 {
            writer
                .write_sample(if i == 80_000 { 20000i16 } else { 0 })
                .unwrap();
        }
        writer.finalize().unwrap();
        // The sheet still names the ripped ".flac": it should find the .wav anyway.
        fs::write(
            music.join("album.cue"),
            SHEET.replace("album.wav", "album.flac"),
        )
        .unwrap();
        assert!(covered_files(&music).contains(&music.join("album.wav").canonicalize().unwrap()));
        assert_eq!(import_sheet(&library, &music.join("album.cue")).unwrap(), 3);
        let tracks = library.search("order by track_number").unwrap();
        assert_eq!(
            tracks.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
            ["So What", "Freddie", "Blue"]
        );
        assert_eq!(tracks[1].artist, "Guest Player");
        assert_eq!(tracks[0].album_artist, "Miles Quintet");
        assert_eq!(tracks[0].year, 1959);
        assert!((tracks[0].duration - 10.).abs() < 0.01);
        assert!((tracks[2].duration - (30. - 20. - 37. / 75.)).abs() < 0.05);
        // Track 2 starts exactly on the marker sample and lasts about ten seconds.
        let samples: Vec<f32> = crate::audio_file::decode_track(&tracks[1])
            .unwrap()
            .collect();
        assert!(samples[0] > 0.5, "starts on the marker");
        assert!((samples.len() as f64 / 8000. - (20. + 37. / 75. - 10.)).abs() < 0.02);
        // Scanning again changes nothing.
        assert_eq!(import_sheet(&library, &music.join("album.cue")).unwrap(), 0);
    }
}
