use crate::{database::Library, model::Track};
use anyhow::{Context, Result, bail};
use lofty::{
    config::WriteOptions,
    file::{AudioFile, TaggedFileExt},
    prelude::{Accessor, ItemKey, TagExt},
    probe::Probe,
};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

pub const EXTENSIONS: &[&str] = &[
    "flac", "mp3", "m4a", "mp4", "aac", "wav", "wave", "aif", "aiff", "ogg", "oga", "opus", "wv",
    "ape", "dsf",
];

/// The start of the name of Needle's temporary copy of a song (`copy_name`).
const COPY_START: &str = "needle-tmp-";
/// A leftover copy this old is no write under way: it may go.
const COPY_STALE: std::time::Duration = std::time::Duration::from_secs(600);

/// The shape of the name of the temporary copy a song's new tags are written into, beside it,
/// before it replaces the song (`replace_verified`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CopyShape {
    /// `.needle-<uuid>.tmp`: a hidden file that is no audio to anything (a music server, a sync
    /// tool or another player watching the same folder never lists it as a song).
    Hidden,
    /// `needle-tmp-<uuid>.<the song's own extension>`: Android (12 and newer, without "All
    /// files access") lets an app make only audio files in a music folder, after its own
    /// question. No dot at the start: a dot-file is "hidden" to Android's media store, filed as
    /// no media, which such an app may not make there either (the Play build's test proved a
    /// plain audio name).
    Audio,
}

#[cfg(test)]
thread_local! {
    /// Tests: the shape asked for (each shape is proved on every system), and the name used.
    static TEST_SHAPE: std::cell::Cell<Option<CopyShape>> = const { std::cell::Cell::new(None) };
    static LAST_COPY: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// The shape this system uses: the audio one only on Android (only its storage rule needs it);
/// the hidden one everywhere else.
fn copy_shape() -> CopyShape {
    #[cfg(test)]
    if let Some(shape) = TEST_SHAPE.get() {
        return shape;
    }
    if cfg!(target_os = "android") {
        CopyShape::Audio
    } else {
        CopyShape::Hidden
    }
}

/// The name of a temporary copy of `original`, in `shape`.
fn copy_name(original: &Path, shape: CopyShape) -> String {
    let id = uuid::Uuid::new_v4();
    let name = match shape {
        CopyShape::Hidden => format!(".needle-{id}.tmp"),
        CopyShape::Audio => {
            let extension = original
                .extension()
                .map(|e| e.to_string_lossy().into_owned())
                .unwrap_or_else(|| "tmp".into());
            format!("{COPY_START}{id}.{extension}")
        }
    };
    #[cfg(test)]
    LAST_COPY.with_borrow_mut(|last| last.clone_from(&name));
    name
}

/// Whether a file name is one of Needle's own temporary copies: exactly
/// `needle-tmp-<uuid>.<extension>`, or the older `.needle-<uuid>.tmp`. Never a song: the scan,
/// a watched folder and a file opened in Needle skip it, and a leftover goes (`clean_copies`).
pub fn is_needle_copy(name: &str) -> bool {
    let uuid_then = |rest: &str| {
        rest.split_once('.').is_some_and(|(id, extension)| {
            id.len() == 36
                && uuid::Uuid::parse_str(id).is_ok()
                && !extension.is_empty()
                && extension.len() <= 8
                && extension.chars().all(|c| c.is_ascii_alphanumeric())
        })
    };
    if let Some(rest) = name.strip_prefix(COPY_START) {
        return uuid_then(rest);
    }
    name.strip_prefix(".needle-")
        .and_then(|rest| rest.strip_suffix(".tmp"))
        .is_some_and(|id| id.len() == 36 && uuid::Uuid::parse_str(id).is_ok())
}

/// A leftover copy (a crash or a power cut between its write and the rename): removed when it
/// is older than [`COPY_STALE`] (a write under way elsewhere keeps its own).
fn clean_copy(path: &Path) {
    let stale = fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|at| at.elapsed().ok())
        .is_some_and(|age| age > COPY_STALE);
    if stale
        && path
            .file_name()
            .is_some_and(|n| is_needle_copy(&n.to_string_lossy()))
    {
        match fs::remove_file(path) {
            Ok(()) => crate::logfile::info(format!(
                "A leftover copy of a tag write was removed: {}",
                path.display()
            )),
            // Android without "All files access": the app may not remove it; the scan still
            // never takes it for a song.
            Err(error) => crate::logfile::info(format!(
                "A leftover copy of a tag write stays ({error}): {}",
                path.display()
            )),
        }
    }
}

/// The leftover copies in `folder` (see [`clean_copy`]).
fn clean_copies(folder: &Path) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_name().to_str().is_some_and(is_needle_copy) {
            clean_copy(&entry.path());
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct ScanProgress {
    pub scanned: usize,
    pub imported: usize,
    pub unchanged: usize,
    pub errors: Vec<String>,
    pub current: String,
    pub done: bool,
    /// Songs forgotten because their file is gone or broken (Settings' `forget_missing`).
    pub forgotten: usize,
}

/// Collect a folder before importing anything. A sheet and its recording
/// can arrive in different folders in the same watcher batch.
fn folder_files(
    root: &Path,
    cancel: &AtomicBool,
    state: &mut ScanProgress,
    progress: &mut impl FnMut(ScanProgress),
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut files, mut sheets) = (vec![], vec![]);
    // Finding the files can take long on a big phone or network folder; the folder being
    // looked through is shown meanwhile.
    let mut shown = std::time::Instant::now();
    for entry in walkdir::WalkDir::new(root).follow_links(false) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                if state.errors.len() < 100 {
                    state.errors.push(e.to_string());
                }
                continue;
            }
        };
        if entry.file_type().is_dir() {
            if shown.elapsed() > std::time::Duration::from_millis(250) {
                shown = std::time::Instant::now();
                state.current = entry.path().to_string_lossy().into();
                progress(state.clone());
            }
            continue;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        // Needle's own temporary copy of a song (a leftover): never a song; an old one goes.
        if entry.file_name().to_str().is_some_and(is_needle_copy) {
            clean_copy(path);
            continue;
        }
        if is_sheet(path) {
            sheets.push(path.to_path_buf());
        } else if is_song(path) {
            files.push(path.to_path_buf());
        }
    }
    state.current.clear();
    (files, sheets)
}

// A recording can arrive under a second spelling, for example when Windows
// reports both directory names for a case-only rename.
fn is_covered(path: &Path, covered: &HashSet<PathBuf>) -> bool {
    !covered.is_empty()
        && (covered.contains(path) || path.canonicalize().is_ok_and(|p| covered.contains(&p)))
}

pub fn import(
    library: &Library,
    root: &Path,
    cancel: Arc<AtomicBool>,
    mut progress: impl FnMut(ScanProgress),
) -> Result<ScanProgress> {
    let root = root
        .canonicalize()
        .with_context(|| format!("Cannot access {}", root.display()))?;
    if !root.is_dir() {
        bail!("Choose a music folder")
    }
    fs::read_dir(&root).context("Cannot read this music folder")?;
    let mut state = ScanProgress::default();
    let (mut files, sheets) = folder_files(&root, &cancel, &mut state, &mut progress);
    // Album files split by a CUE sheet are imported as the sheet's tracks, not as one song.
    let covered = crate::cue::covered_by(&sheets);
    files.retain(|f| !is_covered(f, &covered));
    // What was just seen on disk: these need no second look below.
    let seen: std::collections::HashSet<String> = files
        .iter()
        .chain(sheets.iter())
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let mut broken = vec![];
    let known = known_files(library, &root).unwrap_or_default();
    #[cfg(windows)]
    if !sheets.is_empty()
        && known.keys().any(|path| {
            path.rsplit_once('#')
                .is_some_and(|(file, _)| !seen.contains(file) && is_sheet(Path::new(file)))
        })
    {
        let previous = crate::cue::PreviousSheets::load(library)?;
        for sheet in &sheets {
            if let Some(old) = previous.renamed(sheet) {
                crate::cue::renamed_sheet(library, old)?;
            }
        }
    }
    import_files(
        library,
        files,
        &known,
        &cancel,
        &mut state,
        &mut broken,
        &mut progress,
    )?;
    for sheet in sheets {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        state.scanned += 1;
        match crate::cue::import_sheet(library, &sheet) {
            Ok(0) => state.unchanged += 1,
            Ok(_) => state.imported += 1,
            Err(e) => {
                if state.errors.len() < 100 {
                    state.errors.push(format!("{}: {e:#}", sheet.display()));
                }
            }
        }
    }
    library.add_root(&root.to_string_lossy())?;
    if !cancel.load(Ordering::Relaxed) {
        mark_missing(library, &root, &seen)?;
        if library.settings().is_ok_and(|s| s.forget_missing) {
            state.forgotten = library.forget_missing(&broken)?;
        }
    }
    state.done = true;
    crate::logfile::info(format!(
        "Scanned {}: {} files, {} added or changed, {} unchanged, {} errors{}",
        root.display(),
        state.scanned,
        state.imported,
        state.unchanged,
        state.errors.len(),
        state
            .errors
            .first()
            .map(|e| format!(" (first: {e})"))
            .unwrap_or_default()
    ));
    // Each song's album artist under Settings' album rule (new songs, and songs read again).
    if state.imported > 0
        && let Err(e) = library.apply_album_rule()
    {
        crate::logfile::warn(format!("The album rule: {e:#}"));
    }
    progress(state.clone());
    Ok(state)
}

/// Songs under `root` whose file is gone are marked missing. Files the scan just saw are not
/// asked about again, and only each song's path is read, so this stays quick.
fn mark_missing(library: &Library, root: &Path, seen: &HashSet<String>) -> Result<()> {
    let mut db = library.connection()?;
    // A file that went is its own path, and a folder that went is the range inside it.
    let here = root.to_string_lossy();
    let (first, after) = crate::database::paths_inside(&here, std::path::MAIN_SEPARATOR);
    let rows: Vec<(String, String, bool)> = db
        .prepare_cached(
            "SELECT id, path, json_extract(data, '$.cue') IS NOT NULL FROM tracks
             WHERE missing=0 AND (path=?1 OR (path>=?2 AND path<?3))",
        )?
        .query_map([&*here, &first, &after], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let mut gone = vec![];
    for (id, path, cue) in rows {
        // A CUE song's path is its sheet's, with its place after a #.
        let file = if cue {
            path.rsplit_once('#')
                .map_or(path.as_str(), |(file, _)| file)
        } else {
            path.as_str()
        };
        if !seen.contains(file)
            && Path::new(file).starts_with(root)
            && match fs::metadata(file) {
                Ok(metadata) => !metadata.is_file(),
                Err(e) => matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ),
            }
        {
            gone.push(id);
        }
    }
    // One save for all of them, made after the slow looks at the disk.
    let transaction = db.transaction()?;
    for id in gone {
        transaction
            .prepare_cached("UPDATE tracks SET missing=1 WHERE id=?")?
            .execute([id])?;
    }
    transaction.commit()?;
    Ok(())
}

/// What the library knows of a file, enough to tell it has not changed without reading the
/// song's whole record.
struct Known {
    modified: i64,
    size: i64,
    missing: bool,
    version: u32,
    cover: bool,
}

/// The [`Known`] of every song under `root`, by path.
fn known_files(library: &Library, root: &Path) -> Result<std::collections::HashMap<String, Known>> {
    let db = library.connection()?;
    let (first, after) =
        crate::database::paths_inside(&root.to_string_lossy(), std::path::MAIN_SEPARATOR);
    let mut stmt = db.prepare(
        "SELECT path, json_extract(data, '$.modified_at'), json_extract(data, '$.file_size'),
                missing, json_extract(data, '$.metadata_version'),
                json_extract(data, '$.artwork') IS NOT NULL
         FROM tracks WHERE path>=?1 AND path<?2",
    )?;
    let rows = stmt.query_map([first, after], |r| {
        Ok((
            r.get::<_, String>(0)?,
            Known {
                modified: r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                size: r.get::<_, Option<i64>>(2)?.unwrap_or(-1),
                missing: r.get(3)?,
                version: r.get::<_, Option<u32>>(4)?.unwrap_or(0),
                cover: r.get(5)?,
            },
        ))
    })?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

/// A fresh cache per import, including folders without a picture. Only workers reading
/// the same folder wait for each other's directory lookup.
#[derive(Default)]
struct FolderCovers {
    folders: Mutex<HashMap<PathBuf, Arc<OnceLock<Option<String>>>>>,
}

impl FolderCovers {
    fn get(&self, folder: &Path) -> Option<String> {
        let entry = self
            .folders
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(folder.to_path_buf())
            .or_default()
            .clone();
        entry.get_or_init(|| folder_cover(folder)).clone()
    }
}

/// Whether a file is as the library has it, as [`read_track`] would find.
fn unchanged(
    known: &std::collections::HashMap<String, Known>,
    covers: &FolderCovers,
    path: &Path,
) -> bool {
    let Some(file) = known.get(path.to_string_lossy().as_ref()) else {
        return false;
    };
    if file.missing || file.version != METADATA_VERSION {
        return false;
    }
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    let modified = metadata
        .modified()
        .ok()
        .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
        .unwrap_or_default()
        .as_nanos()
        .min(i64::MAX as u128) as i64;
    if file.modified != modified || file.size != metadata.len() as i64 {
        return false;
    }
    file.cover || covers.get(path.parent().unwrap_or(path)).is_none()
}

/// A DSF file's tags: it keeps a plain ID3v2 tag at the offset its header points to.
fn dsf_tags(path: &Path) -> Result<lofty::file::TaggedFile> {
    use lofty::config::ParseOptions;
    use std::io::{Seek, SeekFrom};
    let mut file = File::open(path)?;
    let mut header = [0u8; 28];
    file.read_exact(&mut header)?;
    anyhow::ensure!(&header[..4] == b"DSD ", "Not a DSF file");
    let pointer = u64::from_le_bytes(header[20..28].try_into().unwrap());
    let empty =
        || lofty::file::TaggedFile::new(lofty::file::FileType::Mpeg, Default::default(), vec![]);
    if pointer == 0 {
        return Ok(empty());
    }
    file.seek(SeekFrom::Start(pointer))?;
    let mut id3 = vec![];
    file.take(32 * 1024 * 1024).read_to_end(&mut id3)?;
    let tagged = Probe::new(std::io::Cursor::new(id3))
        .set_file_type(lofty::file::FileType::Mpeg)
        .options(ParseOptions::new().read_properties(false))
        .read();
    Ok(tagged.unwrap_or_else(|_| empty()))
}

/// Files are read on several threads; the database is written from this one, in batches.
fn import_files(
    library: &Library,
    files: Vec<PathBuf>,
    known: &std::collections::HashMap<String, Known>,
    cancel: &AtomicBool,
    state: &mut ScanProgress,
    broken: &mut Vec<String>,
    progress: &mut impl FnMut(ScanProgress),
) -> Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    let workers = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(2, 8)
        .min(files.len());
    let (job_tx, job_rx) = crossbeam_channel::bounded::<PathBuf>(256);
    let (done_tx, done_rx) = crossbeam_channel::unbounded::<(PathBuf, Result<Option<Track>>)>();
    let covers = FolderCovers::default();
    let covers = &covers;
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let (jobs, done) = (job_rx.clone(), done_tx.clone());
            scope.spawn(move || {
                let db = library.connection();
                for path in jobs {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    // Most files have not changed: known at once, without the song's record.
                    if unchanged(known, covers, &path) {
                        if done.send((path, Ok(None))).is_err() {
                            break;
                        }
                        continue;
                    }
                    // A file that trips up a tag reader is skipped, not the whole scan.
                    let result = match &db {
                        Ok(db) => std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            read_track(library, db, &path, covers, false)
                        }))
                        .unwrap_or_else(|_| Err(anyhow::anyhow!("Could not read this file"))),
                        Err(e) => Err(anyhow::anyhow!("{e:#}")),
                    };
                    if done.send((path, result)).is_err() {
                        break;
                    }
                }
            });
        }
        drop((job_rx, done_tx));
        scope.spawn(move || {
            for path in files {
                if job_tx.send(path).is_err() {
                    break;
                }
            }
        });
        let mut batch: Vec<Track> = vec![];
        let mut claimed = std::collections::HashSet::new();
        let mut written = std::time::Instant::now();
        let flush = |batch: &mut Vec<Track>| -> Result<()> {
            if batch.is_empty() {
                return Ok(());
            }
            // On a single edit the reader has finished. Reuse its connection
            // instead of opening a second one while waiting for the result.
            let mut db = library.connection()?;
            let tx = db.transaction()?;
            for track in batch.drain(..) {
                Library::upsert_on(&tx, &track)?;
            }
            tx.commit()?;
            Ok(())
        };
        for (path, result) in done_rx {
            state.scanned += 1;
            state.current = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into();
            match result {
                Ok(Some(mut track)) => {
                    // Two new files can match the same moved song; only the first takes it over.
                    if !claimed.insert(track.id.clone()) {
                        track.id = uuid::Uuid::new_v4().to_string();
                        track.rating = 0;
                        track.play_count = 0;
                        track.last_played = None;
                        track.added_at = chrono::Utc::now().timestamp();
                        claimed.insert(track.id.clone());
                    }
                    batch.push(track);
                    state.imported += 1;
                }
                Ok(None) => state.unchanged += 1,
                Err(e) => {
                    if state.errors.len() < 100 {
                        state.errors.push(format!("{}: {e:#}", path.display()));
                    }
                    broken.push(path.to_string_lossy().into_owned());
                }
            }
            if batch.len() >= 500
                || (!batch.is_empty() && written.elapsed() > std::time::Duration::from_secs(1))
            {
                flush(&mut batch)?;
                written = std::time::Instant::now();
            }
            if state.scanned.is_multiple_of(10) || state.scanned == 1 {
                progress(state.clone());
            }
        }
        flush(&mut batch)
    })
}

/// How a file's identity is recorded. Only its size and first and last megabyte are read,
/// so adding a large library is fast; `full_hash` confirms identical files when it matters.
pub(crate) fn quick_hash(path: &Path, size: u64) -> Result<String> {
    use std::io::{Seek, SeekFrom};
    const SAMPLE: usize = 1 << 20;
    let mut hasher = blake3::Hasher::new();
    hasher.update(&size.to_le_bytes());
    let mut file = File::open(path)?;
    if size <= 2 * SAMPLE as u64 {
        std::io::copy(&mut file, &mut hasher)?;
    } else {
        let mut buffer = vec![0u8; SAMPLE];
        file.read_exact(&mut buffer)?;
        hasher.update(&buffer);
        file.seek(SeekFrom::End(-(SAMPLE as i64)))?;
        file.read_exact(&mut buffer)?;
        hasher.update(&buffer);
    }
    Ok(format!("q1:{}", hasher.finalize().to_hex()))
}

/// A hash of the whole file.
pub fn full_hash(path: &Path) -> Result<String> {
    let mut hasher = blake3::Hasher::new();
    std::io::copy(&mut File::open(path)?, &mut hasher)?;
    Ok(hasher.finalize().to_hex().to_string())
}

/// A song recorded before quick hashes, now missing, that is this same file.
fn moved_before_quick_hashes(
    db: &rusqlite::Connection,
    path: &Path,
    size: u64,
) -> Result<Option<Track>> {
    // Keep this predicate in step with tracks_legacy_size. Server songs have an empty hash.
    let mut statement = db.prepare_cached(
        "SELECT data,rating,play_count,last_played,missing FROM tracks
         WHERE content_hash <> '' AND (content_hash < 'q1:' OR content_hash >= 'q1;')
         AND json_extract(data,'$.cue') IS NULL
         AND json_extract(data,'$.file_size')=?",
    )?;
    let candidates: Vec<Track> = statement
        .query_map([size as i64], Library::row_track)?
        .collect::<rusqlite::Result<_>>()?;
    let candidates: Vec<Track> = candidates
        .into_iter()
        .filter(|t| {
            fs::metadata(t.file_path()).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        })
        .collect();
    if candidates.is_empty() {
        return Ok(None);
    }
    let hash = full_hash(path)?;
    Ok(candidates.into_iter().find(|t| t.content_hash == hash))
}

pub fn import_one(library: &Library, path: &Path) -> Result<bool> {
    // Needle's own temporary copy of a song (a watched folder sees it come and go): never a
    // song.
    if path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(is_needle_copy)
    {
        return Ok(false);
    }
    match read_track(
        library,
        &*library.connection()?,
        path,
        &FolderCovers::default(),
        false,
    )? {
        Some(track) => {
            library.upsert(&track)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// The version of what Needle reads from a file's tags: a song read by an older one is read
/// again (3: sort names and MusicBrainz artist ids; 4: the album artist tag as it is, and the
/// compilation flag, for Settings' album rule).
pub const METADATA_VERSION: u32 = 4;

/// Read a file's details; `None` when the library already has it as it is.
fn read_track(
    library: &Library,
    db: &rusqlite::Connection,
    path: &Path,
    covers: &FolderCovers,
    verified_replacement: bool,
) -> Result<Option<Track>> {
    let path = path.canonicalize()?;
    let path_string = path.to_string_lossy().to_string();
    let metadata = fs::metadata(&path)?;
    let modified = metadata
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        .min(i64::MAX as u128) as i64;
    let previous = Library::track_by_path_on(db, &path_string)?;
    if !verified_replacement
        && previous.as_ref().is_some_and(|t| {
            t.modified_at == modified
            && t.file_size == metadata.len() as i64
            && !t.missing
            && t.metadata_version == METADATA_VERSION
            // A song with no cover is read again once a cover image sits beside it: one added
            // since, or one Needle may only now see (Android asks for pictures separately).
            && (t.artwork.is_some() || covers.get(path.parent().unwrap_or(&path)).is_none())
        })
    {
        return Ok(None);
    }
    let dsf = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("dsf"));
    let tagged = if dsf {
        dsf_tags(&path)?
    } else {
        Probe::open(&path)?
            .read()
            .context("Unable to read audio metadata")?
    };
    let properties = tagged.properties();
    let hash = quick_hash(&path, metadata.len())?;
    let previous = match previous {
        Some(t) => Some(t),
        None => match Library::moved_track_on(db, &hash)? {
            Some(t) => Some(t),
            None => moved_before_quick_hashes(db, &path, metadata.len())?,
        },
    };
    let now = chrono::Utc::now().timestamp();
    let mut track = Track {
        id: previous
            .as_ref()
            .map(|t| t.id.clone())
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
        path: path_string,
        title: path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into(),
        duration: properties.duration().as_secs_f64(),
        sample_rate: properties.sample_rate().unwrap_or(0) as i64,
        bit_depth: properties.bit_depth().unwrap_or(0) as i64,
        channels: properties.channels().unwrap_or(0) as i64,
        bitrate: properties.audio_bitrate().unwrap_or(0) as i64,
        format: path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_uppercase(),
        added_at: previous.as_ref().map(|t| t.added_at).unwrap_or(now),
        modified_at: modified,
        file_size: metadata.len() as i64,
        content_hash: hash,
        rating: previous.as_ref().map(|t| t.rating).unwrap_or(0),
        play_count: previous.as_ref().map(|t| t.play_count).unwrap_or(0),
        last_played: previous.as_ref().and_then(|t| t.last_played),
        metadata_version: METADATA_VERSION,
        ..Default::default()
    };
    if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
        if let Some(title) = tag.title() {
            track.title = title.into();
        }
        track.artist = tag.artist().unwrap_or_default().into();
        // Several artist values (multi-value ARTIST, or ARTISTS): the exact list.
        let mut values: Vec<String> = tag
            .get_strings(ItemKey::TrackArtists)
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .collect();
        if values.len() < 2 {
            values = tag
                .get_strings(ItemKey::TrackArtist)
                .flat_map(|v| {
                    v.split('\u{0}')
                        .map(|p| p.trim().to_string())
                        .collect::<Vec<_>>()
                })
                .filter(|v| !v.is_empty())
                .collect();
        }
        values.dedup();
        if values.len() > 1 {
            track.artists = values
                .into_iter()
                .map(|name| crate::model::ArtistCredit {
                    id: String::new(),
                    name,
                })
                .collect();
        }
        track.album = tag.album().unwrap_or_default().into();
        track.album_artist_tag = tag
            .get_string(ItemKey::AlbumArtist)
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(String::from);
        track.compilation = tag
            .get_string(ItemKey::FlagCompilation)
            .is_some_and(|v| matches!(v.trim(), "1" | "true" | "True" | "TRUE"));
        // The album rule (crate::grouping) gives songs without the tag theirs after the scan.
        track.album_artist = track
            .album_artist_tag
            .clone()
            .unwrap_or_else(|| track.artist.clone());
        track.genre = tag.genre().unwrap_or_default().into();
        track.year = tag
            .get_string(ItemKey::RecordingDate)
            .or_else(|| tag.get_string(ItemKey::Year))
            .and_then(|s| s.get(..4))
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        track.track_number = tag.track().unwrap_or(0) as i64;
        track.disc = tag.disk().unwrap_or(1) as i64;
        track.bpm = tag
            .get_string(ItemKey::Bpm)
            .or_else(|| tag.get_string(ItemKey::IntegerBpm))
            .and_then(|s| s.parse().ok());
        track.replay_gain = tag
            .get_string(ItemKey::ReplayGainTrackGain)
            .and_then(parse_gain);
        track.replay_peak = tag
            .get_string(ItemKey::ReplayGainTrackPeak)
            .and_then(|s| s.parse().ok());
        track.album_replay_gain = tag
            .get_string(ItemKey::ReplayGainAlbumGain)
            .and_then(parse_gain);
        track.album_peak = tag
            .get_string(ItemKey::ReplayGainAlbumPeak)
            .and_then(|s| s.parse().ok());
        track.musicbrainz_id = tag
            .get_string(ItemKey::MusicBrainzRecordingId)
            .map(String::from);
        let text = |key: ItemKey| {
            tag.get_string(key)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
        };
        track.artist_sort = text(ItemKey::TrackArtistSortOrder);
        track.album_artist_sort = text(ItemKey::AlbumArtistSortOrder);
        // Several ids are one per credited artist: the first is the main one.
        let first_id = |key: ItemKey| {
            text(key).and_then(|s| {
                s.split(['/', ';', ','])
                    .map(str::trim)
                    .find(|id| id.len() == 36)
                    .map(String::from)
            })
        };
        track.musicbrainz_artist_id = first_id(ItemKey::MusicBrainzArtistId);
        track.musicbrainz_album_artist_id = first_id(ItemKey::MusicBrainzReleaseArtistId);
        // Prefer the front cover when a file carries several pictures.
        let pictures = tag.pictures();
        if let Some(picture) = pictures
            .iter()
            .find(|p| p.pic_type() == lofty::picture::PictureType::CoverFront)
            .or_else(|| pictures.first())
            .filter(|p| p.data().len() <= 20 * 1024 * 1024)
        {
            let filename = format!("{}.img", blake3::hash(picture.data()).to_hex());
            let destination = library.directory.join("artwork").join(filename);
            if !destination.exists() {
                // Several files are read at once and may share a cover, so write it whole.
                let temporary = destination.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
                fs::write(&temporary, picture.data())?;
                if fs::rename(&temporary, &destination).is_err() {
                    let _ = fs::remove_file(&temporary);
                }
            }
            track.artwork = Some(destination.to_string_lossy().into());
        }
    }
    // The tags did not say (Dolby Digital Plus in M4A, for example): ask FFmpeg.
    if track.sample_rate == 0
        && !dsf
        && let Some((rate, channels)) = crate::ffmpeg::audio_properties(&path)
    {
        track.sample_rate = rate as i64;
        if track.channels == 0 {
            track.channels = channels as i64;
        }
    }
    if dsf {
        let (duration, rate, channels) = crate::formats::dsf_properties(&path)?;
        track.duration = duration;
        track.sample_rate = rate as i64;
        track.bit_depth = 1;
        track.channels = channels as i64;
        track.bitrate = (rate as i64 * channels as i64) / 1000;
    }
    if track.artwork.is_none() {
        track.artwork = covers.get(path.parent().unwrap_or(&path));
    }
    if !verified_replacement
        && let Some(previous) = &previous
        && let Some(identity) = &previous.analysis_audio_hash
        && audio_identity(&path).ok().as_ref() == Some(identity)
    {
        preserve_loudness(previous, &mut track);
    }
    Ok(Some(track))
}

pub(crate) fn preserve_loudness(previous: &Track, track: &mut Track) {
    track.replay_gain = previous.replay_gain;
    track.replay_peak = previous.replay_peak;
    track.album_replay_gain = previous.album_replay_gain;
    track.album_peak = previous.album_peak;
    track.analysis_audio_hash = previous.analysis_audio_hash.clone();
}

fn parse_gain(value: &str) -> Option<f64> {
    value.trim().trim_end_matches("dB").trim().parse().ok()
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct TagEdit {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub musicbrainz_id: Option<String>,
    /// An empty value removes the tag; Needle then shows the track artist.
    #[serde(default)]
    pub album_artist: Option<String>,
    /// Zero removes the track number.
    #[serde(default)]
    pub track_number: Option<u32>,
}

impl TagEdit {
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.artist.is_none()
            && self.album.is_none()
            && self.genre.is_none()
            && self.year.is_none()
            && self.musicbrainz_id.is_none()
            && self.album_artist.is_none()
            && self.track_number.is_none()
    }
    fn validate(&self) -> Result<()> {
        if let Some(v) = &self.musicbrainz_id {
            uuid::Uuid::parse_str(v).context("MusicBrainz recording ID must be a UUID")?;
        }
        Ok(())
    }
}

fn ensure_unchanged(track: &Track) -> Result<()> {
    if track.cue.is_some() {
        bail!(
            "This song comes from a CUE sheet; its details are kept in the .cue file, so edit that file to change them."
        )
    }
    let current = fs::metadata(&track.path)?;
    let modified = current
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        .min(i64::MAX as u128) as i64;
    if modified != track.modified_at || current.len() as i64 != track.file_size {
        bail!("File changed outside Needle. Rescan before editing its tags.")
    }
    Ok(())
}

/// Prepares a same-directory temporary file, requires its decoded audio to match the
/// original, keeps a backup of the original, then replaces it and rescans the track.
fn replace_verified(
    library: &Library,
    track: &Track,
    mismatch: &str,
    prepare: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let original = Path::new(&track.path);
    // A leftover of an earlier write in this folder goes first.
    if let Some(folder) = original.parent() {
        clean_copies(folder);
    }
    let temporary = original.with_file_name(copy_name(original, copy_shape()));
    let operation = (|| -> Result<()> {
        prepare(&temporary)?;
        // Bind a reused measurement to every byte of this copy, including the middle
        // that a quick hash skips. Ordinary edits without measurements need no extra I/O.
        let measured = track.replay_gain.is_some()
            || track.album_replay_gain.is_some()
            || track.replay_peak.is_some()
            || track.album_peak.is_some()
            || track.analysis_audio_hash.is_some();
        let verified_bytes = measured.then(|| full_hash(&temporary)).transpose()?;
        // Both files are decoded at once: neither needs anything from the other.
        let (identity, copied) = std::thread::scope(|scope| {
            let copied = scope.spawn(|| audio_identity(&temporary));
            let identity = audio_identity(original);
            let copied = copied
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            (identity, copied)
        });
        let identity = identity?;
        if identity != copied? {
            bail!("{mismatch}");
        }
        if track
            .analysis_audio_hash
            .as_ref()
            .is_some_and(|known| known != &identity)
        {
            bail!("The audio changed outside Needle. Rescan before editing its tags.")
        }
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&temporary)?
            .sync_all()?;
        let backup = library.directory.join("backups").join(format!(
            "{}-{}.{}",
            track.id,
            uuid::Uuid::new_v4(),
            track.format.to_lowercase()
        ));
        fs::copy(original, &backup)?;
        // The copy keeps a read-only file's permissions; the backup is Needle's own, so it
        // is made writable (by this user only) to stamp it.
        let mut permissions = fs::metadata(&backup)?.permissions();
        if permissions.readonly() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                permissions.set_mode(permissions.mode() | 0o200);
            }
            #[cfg(not(unix))]
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(false);
            fs::set_permissions(&backup, permissions)?;
        }
        // A copy keeps the original's dates on macOS (and its modified date on Windows), so
        // the backup is stamped with now: backups are listed newest first by it.
        fs::File::options()
            .write(true)
            .open(&backup)?
            .set_modified(std::time::SystemTime::now())?;
        ensure_unchanged(track)?;
        fs::rename(&temporary, original)
            .context("Unable to replace audio file; original and backup are intact")?;
        let mut refreshed = read_track(
            library,
            &*library.connection()?,
            original,
            &FolderCovers::default(),
            true,
        )?
        .context("Cannot rescan the edited file")?;
        if refreshed.id != track.id || refreshed.path != track.path {
            bail!("The track changed during the edit. Rescan before editing its tags.")
        }
        if let Some(bytes) = verified_bytes
            && full_hash(original)? != bytes
        {
            bail!("The replacement changed outside Needle. Rescan before editing its tags.")
        }
        ensure_unchanged(&refreshed)?;
        // The verification also protects measurements made before provenance was stored.
        preserve_loudness(track, &mut refreshed);
        if track.replay_gain.is_some() || track.album_replay_gain.is_some() {
            refreshed.analysis_audio_hash = Some(identity);
        }
        library.upsert(&refreshed)
    })();
    if temporary.exists() {
        let _ = fs::remove_file(temporary);
    }
    operation
}

/// Write through a same-directory temporary file; retain a backup before replacing the original.
pub fn write_tags(library: &Library, id: &str, edit: &TagEdit) -> Result<()> {
    write_tags_one(library, id, edit)?;
    album_rule_after_edit(library, &[id.to_string()]);
    Ok(())
}

fn write_tags_one(library: &Library, id: &str, edit: &TagEdit) -> Result<()> {
    edit.validate()?;
    let track = library.track(id)?.context("Track no longer exists")?;
    let original = Path::new(&track.path);
    ensure_unchanged(&track)?;
    let mut tagged = Probe::open(original)?.read()?;
    let primary_type = tagged.primary_tag_type();
    if tagged.primary_tag().is_none() {
        tagged.insert_tag(lofty::tag::Tag::new(primary_type));
    }
    let tag = tagged
        .primary_tag_mut()
        .context("This format does not support tag editing")?;
    if let Some(v) = &edit.title {
        tag.set_title(v.clone());
    }
    if let Some(v) = &edit.artist {
        tag.set_artist(v.clone());
    }
    if let Some(v) = &edit.album {
        tag.set_album(v.clone());
    }
    if let Some(v) = &edit.genre {
        tag.set_genre(v.clone());
    }
    if let Some(v) = edit.year {
        tag.insert_text(ItemKey::RecordingDate, v.to_string());
    }
    if let Some(v) = &edit.album_artist {
        if v.is_empty() {
            tag.remove_key(ItemKey::AlbumArtist);
        } else if !tag.insert_text(ItemKey::AlbumArtist, v.clone()) {
            bail!("This file's tag format cannot store an album artist");
        }
    }
    match edit.track_number {
        Some(0) => tag.remove_track(),
        Some(v) => tag.set_track(v),
        None => {}
    }
    if let Some(v) = &edit.musicbrainz_id {
        // ID3 stores the recording ID in UFID, which is a conversion special
        // case rather than an ItemKey string mapping in Lofty.
        tag.insert_unchecked(lofty::tag::TagItem::new(
            ItemKey::MusicBrainzRecordingId,
            lofty::tag::ItemValue::Text(v.clone()),
        ));
    }
    replace_verified(
        library,
        &track,
        "The tag writer would change decoded audio. The original file has been preserved.",
        |temporary| {
            fs::copy(original, temporary)?;
            tag.save_to_path(temporary, WriteOptions::default())?;
            Ok(())
        },
    )
}

/// New tags can move songs to another album under Settings' album rule.
fn album_rule_after_edit(library: &Library, ids: &[String]) {
    let placed = library.tracks_by_ids(ids).and_then(|tracks| {
        let folders = tracks
            .iter()
            .filter_map(|track| Path::new(&track.path).parent().map(Path::to_path_buf))
            .collect();
        library.apply_album_rule_in(&folders)
    });
    if let Err(e) = placed {
        crate::logfile::warn(format!("The album rule: {e:#}"));
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct BatchProgress {
    /// Files attempted so far.
    pub done: usize,
    pub total: usize,
    pub saved: usize,
    pub failed: usize,
    /// Path of the file being written, empty once finished.
    pub current: String,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct BatchFailure {
    pub id: String,
    pub path: String,
    pub error: String,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct BatchReport {
    pub total: usize,
    /// Track IDs written successfully; these writes stay saved even if others fail.
    pub saved: Vec<String>,
    pub failed: Vec<BatchFailure>,
    /// Cancelled before every file was attempted.
    pub cancelled: bool,
}

/// Applies one edit to many tracks with the same backup and audio-verification guarantees
/// as [`write_tags`]. Per-file failures are collected; an invalid edit fails before any write.
pub fn write_tags_batch(
    library: &Library,
    ids: &[String],
    edit: &TagEdit,
    cancel: Arc<AtomicBool>,
    progress: impl FnMut(BatchProgress),
) -> Result<BatchReport> {
    // Each song is checked on two threads, so half as many songs as cores are written at once.
    let songs_at_once = std::thread::available_parallelism()
        .map_or(1, |cores| cores.get() / 2)
        .clamp(1, 4);
    write_tags_batch_on(songs_at_once, library, ids, edit, &cancel, progress)
}

/// What a thread of a batch tells: a song's path as it begins, then its place, path and outcome.
enum BatchStep {
    Began(String),
    Ended(usize, String, Result<()>),
}

fn write_tags_batch_on(
    songs_at_once: usize,
    library: &Library,
    ids: &[String],
    edit: &TagEdit,
    cancel: &AtomicBool,
    mut progress: impl FnMut(BatchProgress),
) -> Result<BatchReport> {
    if edit.is_empty() {
        bail!("Choose at least one tag to change")
    }
    edit.validate()?;
    let mut seen = std::collections::HashSet::new();
    let ids: Vec<&String> = ids.iter().filter(|id| seen.insert(id.as_str())).collect();
    let mut report = BatchReport {
        total: ids.len(),
        ..Default::default()
    };
    let mut state = BatchProgress {
        total: ids.len(),
        ..Default::default()
    };
    let waiting = std::sync::Mutex::new(ids.iter().enumerate());
    let (sender, steps) = crossbeam_channel::unbounded();
    let mut ended = vec![];
    std::thread::scope(|scope| {
        for _ in 0..songs_at_once.min(ids.len()) {
            let (waiting, sender) = (&waiting, sender.clone());
            scope.spawn(move || {
                loop {
                    // Taken and told under one lock, so songs are told in the order asked for.
                    let mut waiting = waiting.lock().unwrap_or_else(|e| e.into_inner());
                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let Some((place, id)) = waiting.next() else {
                        return;
                    };
                    let path = library
                        .track(id)
                        .ok()
                        .flatten()
                        .map(|track| track.path)
                        .unwrap_or_default();
                    let _ = sender.send(BatchStep::Began(path.clone()));
                    drop(waiting);
                    let outcome = write_tags_one(library, id, edit);
                    let _ = sender.send(BatchStep::Ended(place, path, outcome));
                }
            });
        }
        drop(sender);
        for step in steps {
            match step {
                BatchStep::Began(path) => {
                    state.current = path;
                    progress(state.clone());
                }
                BatchStep::Ended(place, path, outcome) => {
                    match outcome {
                        Ok(()) => state.saved += 1,
                        Err(_) => state.failed += 1,
                    }
                    state.done += 1;
                    ended.push((place, path, outcome));
                }
            }
        }
    });
    report.cancelled = ended.len() < ids.len();
    ended.sort_by_key(|(place, _, _)| *place);
    for (place, path, outcome) in ended {
        let id = ids[place].clone();
        match outcome {
            Ok(()) => report.saved.push(id),
            Err(e) => report.failed.push(BatchFailure {
                id,
                path,
                error: format!("{e:#}"),
            }),
        }
    }
    state.current.clear();
    progress(state);
    album_rule_after_edit(library, &report.saved);
    Ok(report)
}

/// A field's value across a selection.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(tag = "state", content = "value", rename_all = "snake_case")]
pub enum Common<T> {
    Same(T),
    /// The selection holds different values (or is empty).
    Mixed,
}
impl<T> Common<T> {
    pub fn value(&self) -> Option<&T> {
        match self {
            Self::Same(value) => Some(value),
            Self::Mixed => None,
        }
    }
    pub fn is_mixed(&self) -> bool {
        matches!(self, Self::Mixed)
    }
}

/// Shared editable values of a multi-track selection, for prefilling a tag editor.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct CommonTags {
    pub count: usize,
    pub title: Common<String>,
    pub artist: Common<String>,
    pub album: Common<String>,
    pub album_artist: Common<String>,
    pub genre: Common<String>,
    pub year: Common<i64>,
    pub track_number: Common<i64>,
}

pub fn common_tags(tracks: &[Track]) -> CommonTags {
    fn common<T: PartialEq + Clone>(tracks: &[Track], field: impl Fn(&Track) -> &T) -> Common<T> {
        match tracks.split_first() {
            Some((first, rest)) if rest.iter().all(|t| field(t) == field(first)) => {
                Common::Same(field(first).clone())
            }
            _ => Common::Mixed,
        }
    }
    CommonTags {
        count: tracks.len(),
        title: common(tracks, |t| &t.title),
        artist: common(tracks, |t| &t.artist),
        album: common(tracks, |t| &t.album),
        album_artist: common(tracks, |t| &t.album_artist),
        genre: common(tracks, |t| &t.genre),
        year: common(tracks, |t| &t.year),
        track_number: common(tracks, |t| &t.track_number),
    }
}

/// An original-file copy kept before a tag write or restore replaced the track's file.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct TagBackup {
    pub path: std::path::PathBuf,
    /// Unix seconds when the backup was made.
    pub created_at: i64,
    pub size: u64,
}

fn backup_belongs(library: &Library, track_id: &str, path: &Path) -> bool {
    let directory = library.directory.join("backups");
    path.parent()
        .and_then(|p| p.canonicalize().ok())
        .is_some_and(|p| directory.canonicalize().is_ok_and(|d| d == p))
        && path.is_file()
        && path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix(track_id)?.strip_prefix('-'))
            .is_some_and(|rest| uuid::Uuid::parse_str(rest).is_ok())
}

/// Backups of a track's file, newest first.
pub fn tag_backups(library: &Library, track_id: &str) -> Result<Vec<TagBackup>> {
    let mut found = vec![];
    for entry in fs::read_dir(library.directory.join("backups"))? {
        let path = entry?.path();
        if !backup_belongs(library, track_id, &path) {
            continue;
        }
        let metadata = fs::metadata(&path)?;
        // When it was made: the later of its two dates (older backups on Windows have only
        // the creation date right; new ones everywhere are stamped when made).
        let modified = metadata.modified()?;
        let created = metadata.created().map_or(modified, |c| c.max(modified));
        found.push((created, path, metadata.len()));
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    Ok(found
        .into_iter()
        .map(|(created, path, size)| TagBackup {
            path,
            created_at: created
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64),
            size,
        })
        .collect())
}

/// Restores a backup's tags by replacing the track's file with the backup, only when both
/// decode to identical audio. The current file is backed up first, so a restore can be undone.
pub fn restore_tag_backup(library: &Library, track_id: &str, backup: &TagBackup) -> Result<()> {
    if !backup_belongs(library, track_id, &backup.path) {
        bail!("This backup does not belong to the track")
    }
    let track = library.track(track_id)?.context("Track no longer exists")?;
    ensure_unchanged(&track)?;
    replace_verified(
        library,
        &track,
        "The backup's decoded audio differs from the current file. Nothing was restored.",
        |temporary| {
            fs::copy(&backup.path, temporary)?;
            Ok(())
        },
    )
}
/// The same PCM identity for tag verification and ReplayGain, independent of chunk size.
pub(crate) struct AudioDigest {
    hasher: blake3::Hasher,
    block: Vec<u8>,
    count: u64,
}

impl AudioDigest {
    const BLOCK: usize = 65_536;

    pub(crate) fn new() -> Self {
        Self {
            hasher: blake3::Hasher::new(),
            block: Vec::with_capacity(Self::BLOCK),
            count: 0,
        }
    }

    pub(crate) fn push(&mut self, sample: f32) {
        self.block
            .extend_from_slice(&sample.to_bits().to_le_bytes());
        self.count += 1;
        if self.block.len() == Self::BLOCK {
            self.hasher.update(&self.block);
            self.block.clear();
        }
    }

    pub(crate) fn finish(mut self, rate: u32, channels: u16) -> Result<String> {
        if self.count == 0 {
            bail!("Cannot verify an empty audio stream");
        }
        self.hasher.update(&self.block);
        Ok(format!(
            "pcm1:{rate}:{channels}:{}:{}",
            self.count,
            self.hasher.finalize()
        ))
    }
}

pub(crate) fn audio_identity(path: &Path) -> Result<String> {
    use rodio::Source;
    let decoder =
        crate::audio_file::decode(path).context("Cannot verify audio before writing tags")?;
    let rate = decoder.sample_rate();
    let channels = decoder.channels();
    let mut digest = AudioDigest::new();
    for sample in decoder {
        digest.push(sample);
    }
    digest.finish(rate, channels)
}

pub fn watch(
    library: Library,
    on_change: impl Fn() + Send + 'static,
) -> Result<notify::RecommendedWatcher> {
    use crossbeam_channel::RecvTimeoutError;
    use notify::Watcher;
    use std::time::Duration;
    let worker_library = library.clone();
    let (tx, rx) = crossbeam_channel::bounded::<()>(1);
    let changes = Arc::new(std::sync::Mutex::new(Changes::default()));
    let noted = changes.clone();
    let mut watcher = notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
        if let Ok(event) = result
            && noted.lock().unwrap_or_else(|e| e.into_inner()).note(event)
        {
            let _ = tx.try_send(());
        }
    })?;
    let roots = library.roots()?;
    for root in &roots {
        if Path::new(root).is_dir() {
            watcher.watch(Path::new(root), notify::RecursiveMode::Recursive)?;
        }
    }
    std::thread::spawn(move || {
        // Start listening first so changes during discovery are queued too.
        let mut index = crate::cue::SheetIndex::discover(&worker_library, &roots);
        loop {
            // Unlocking a file need not produce a notification. Sleep indefinitely
            // when there is nothing to retry, and debounce only actual events.
            let wait = if index.has_retries() {
                Duration::from_secs(2)
            } else {
                Duration::MAX
            };
            let seen = match rx.recv_timeout(wait) {
                Ok(()) => {
                    std::thread::sleep(Duration::from_millis(800));
                    while rx.try_recv().is_ok() {}
                    std::mem::take(&mut *changes.lock().unwrap_or_else(|e| e.into_inner()))
                }
                Err(RecvTimeoutError::Timeout) => Changes::default(),
                Err(RecvTimeoutError::Disconnected) => break,
            };
            if seen.lost {
                if let Ok(roots) = worker_library.roots() {
                    index = crate::cue::SheetIndex::discover(&worker_library, &roots);
                    for root in roots {
                        let _ = import(
                            &worker_library,
                            Path::new(&root),
                            Arc::new(AtomicBool::new(false)),
                            |_| {},
                        );
                    }
                }
            } else {
                match import_changes(&worker_library, seen.paths, &mut index) {
                    Ok(false) => continue,
                    Ok(true) => {}
                    Err(error) => crate::logfile::warn(format!(
                        "Reading a change in a music folder: {error:#}"
                    )),
                }
            }
            on_change();
        }
    });
    Ok(watcher)
}

/// What the watcher saw in the music folders since the last look.
#[derive(Default)]
struct Changes {
    /// Each path, and whether it came, went or was renamed: else only what is in it changed.
    paths: HashMap<PathBuf, bool>,
    /// The system lost some changes, so only a look at every folder finds them.
    lost: bool,
}

impl Changes {
    /// Whether the event is about anything a scan would see.
    fn note(&mut self, event: notify::Event) -> bool {
        use notify::{EventKind, event::ModifyKind};
        if event.need_rescan() {
            self.lost = true;
            return true;
        }
        let named = match event.kind {
            EventKind::Create(_)
            | EventKind::Remove(_)
            | EventKind::Modify(ModifyKind::Name(_)) => true,
            EventKind::Modify(_) => false,
            _ => return false,
        };
        for path in event.paths {
            *self.paths.entry(path).or_default() |= named;
        }
        true
    }
}

fn is_sheet(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("cue"))
}

fn is_song(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        EXTENSIONS.contains(&extension.to_string_lossy().to_lowercase().as_str())
    })
}

fn is_picture(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        matches!(
            extension.to_string_lossy().to_lowercase().as_str(),
            "jpg" | "jpeg" | "png" | "webp"
        )
    })
}

/// Look up both ends of old relationships before a directory is replaced or
/// retired. A directory event may be the only report for its entire subtree.
fn active_sheets<'a>(
    library: &Library,
    songs: impl IntoIterator<Item = &'a PathBuf>,
    folders: impl IntoIterator<Item = &'a PathBuf>,
) -> Result<BTreeSet<PathBuf>> {
    let db = library.connection()?;
    let mut sheets = BTreeSet::new();
    let mut add = |mut rows: rusqlite::Rows<'_>| -> Result<()> {
        while let Some(row) = rows.next()? {
            if let Some((sheet, _)) = row.get_ref(0)?.as_str()?.rsplit_once('#') {
                sheets.insert(PathBuf::from(sheet));
            }
        }
        Ok(())
    };
    let mut owners = db.prepare_cached(
        "SELECT path FROM tracks WHERE missing=0 AND json_extract(data,'$.cue.audio')=?",
    )?;
    for song in songs {
        add(owners.query([song.to_string_lossy()])?)?;
    }
    let mut under = db.prepare_cached(
        "SELECT path FROM tracks WHERE missing=0 AND json_extract(data,'$.cue') IS NOT NULL
         AND path>=?1 AND path<?2
         UNION ALL
         SELECT path FROM tracks WHERE missing=0 AND json_extract(data,'$.cue.audio')>=?1
         AND json_extract(data,'$.cue.audio')<?2",
    )?;
    for folder in folders {
        let (first, after) =
            crate::database::paths_inside(&folder.to_string_lossy(), std::path::MAIN_SEPARATOR);
        add(under.query([first, after])?)?;
    }
    Ok(sheets)
}

/// A recording can lead to another sheet, even one added while the watcher was
/// stopped. Visit each sheet once before deciding which whole files to import.
fn update_sheets(
    library: &Library,
    roots: &[PathBuf],
    index: &mut crate::cue::SheetIndex,
    mut sheets: BTreeSet<PathBuf>,
    songs: &mut BTreeSet<PathBuf>,
) -> Result<BTreeSet<PathBuf>> {
    let inside = |path: &Path| roots.iter().any(|root| path.starts_with(root));
    for song in songs.iter() {
        sheets.extend(index.candidates(song).cloned());
    }
    let mut changed = BTreeSet::new();
    let mut visited = HashSet::new();
    let mut covered = HashSet::new();
    let mut followed = HashSet::new();
    while let Some(sheet) = sheets.pop_first() {
        if visited.contains(&sheet) {
            continue;
        }
        #[cfg(windows)]
        let sheet = index.current_name(library, &sheet)?;
        if !inside(&sheet) || !visited.insert(sheet.clone()) {
            continue;
        }
        let update = match crate::cue::update_sheet(library, &sheet, Some(index)) {
            Ok(update) => update,
            Err(error) => {
                crate::logfile::warn(format!("Reading {}: {error:#}", sheet.display()));
                // A temporarily locked sheet still owns its active recordings.
                for (_, audio) in crate::cue::active_tracks(library, &sheet)? {
                    covered.insert(PathBuf::from(audio));
                }
                continue;
            }
        };
        if update.changed > 0 {
            changed.insert(sheet);
        }
        // Only a change of ownership can affect another sheet. A new claim can
        // also displace an owner deleted or retargeted while Needle was closed.
        for audio in update.previous.symmetric_difference(&update.covered) {
            if songs.contains(audio) || !followed.insert(audio.clone()) {
                continue;
            }
            sheets.extend(index.candidates(audio).cloned());
            sheets.extend(active_sheets(library, [audio], [])?);
            if update.previous.contains(audio) && inside(audio) && is_song(audio) && audio.is_file()
            {
                songs.insert(audio.clone());
            }
        }
        covered.extend(update.covered);
    }
    songs.retain(|song| !is_covered(song, &covered));
    Ok(changed)
}

/// A later picture event starts a new lookup, including when a previously chosen
/// picture disappeared. Update only folder art so the audio files need no rescan.
fn refresh_folder_cover(library: &Library, folder: &Path) -> Result<()> {
    let Ok(chosen) = read_folder_cover(folder) else {
        // A vanished or unreadable directory is not evidence that the cover is gone.
        return Ok(());
    };
    let mut db = library.connection()?;
    let (first, after) =
        crate::database::paths_inside(&folder.to_string_lossy(), std::path::MAIN_SEPARATOR);
    let mut changed = Vec::new();
    {
        let mut stmt = db.prepare_cached(
            "SELECT path,json_extract(data,'$.artwork') FROM tracks WHERE path>=? AND path<?",
        )?;
        let mut rows = stmt.query([first, after])?;
        while let Some(row) = rows.next()? {
            let path = row.get_ref(0)?.as_str()?;
            if Path::new(path).parent() != Some(folder) {
                continue;
            }
            let old = row.get_ref(1)?.as_str_or_null()?;
            if old == chosen.as_deref()
                || old.is_some_and(|p| {
                    let picture = Path::new(p);
                    picture.parent() != Some(folder) || !is_picture(picture)
                })
            {
                continue;
            }
            changed.push((path.to_owned(), old.map(str::to_owned)));
        }
    }
    if !changed.is_empty() {
        let tx = db.transaction()?;
        {
            let mut save = tx.prepare_cached(
                "UPDATE tracks SET data=json_set(data,'$.artwork',?1)
                 WHERE path=?2 AND json_extract(data,'$.artwork') IS ?3",
            )?;
            for (path, old) in changed {
                save.execute(rusqlite::params![chosen, path, old])?;
            }
        }
        tx.commit()?;
    }
    Ok(())
}

/// Takes in only what changed: the songs named, the folders that came, and the songs that went.
fn import_changes(
    library: &Library,
    mut changed: HashMap<PathBuf, bool>,
    index: &mut crate::cue::SheetIndex,
) -> Result<bool> {
    for path in index.retry_batch() {
        changed.entry(path).or_insert(true);
    }
    if changed.is_empty() {
        return Ok(false);
    }
    // Songs on a drive that was unplugged are not gone, so a folder that cannot be read is left.
    let roots: Vec<PathBuf> = library
        .roots()?
        .into_iter()
        .map(PathBuf::from)
        .filter(|root| fs::read_dir(root).is_ok())
        .collect();
    let mut folders = BTreeSet::new();
    let mut picture_folders = BTreeSet::new();
    let mut songs = BTreeSet::new();
    let mut sheets = BTreeSet::new();
    let mut gone = BTreeSet::new();
    for (path, named) in changed {
        let copy = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(is_needle_copy);
        let Some(root) = roots.iter().find(|root| !copy && path.starts_with(root)) else {
            continue;
        };
        let Some(folder) = path.parent() else {
            continue;
        };
        match fs::symlink_metadata(&path) {
            // Windows also reports a folder as changed for each file that changes in it.
            Ok(found) if found.is_dir() && named => {
                if is_sheet(&path) {
                    sheets.insert(path.clone());
                }
                // Windows can report both still-accessible spellings. Look up
                // owners under the old path, but walk the directory only once.
                #[cfg(windows)]
                if let Some(actual) = crate::cue::changed_case(&path) {
                    gone.insert(path);
                    folders.insert(actual);
                    continue;
                }
                folders.insert(path);
            }
            Ok(found) if found.is_file() && is_song(&path) => {
                songs.insert(path);
            }
            Ok(found) if found.is_file() && is_sheet(&path) => {
                sheets.insert(path);
            }
            Ok(found) if found.is_file() && is_picture(&path) => {
                picture_folders.insert(folder.to_path_buf());
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                // A removed directory can itself have a .cue extension.
                if is_sheet(&path) {
                    sheets.insert(path.clone());
                } else if is_picture(&path) && folder.starts_with(root) {
                    picture_folders.insert(folder.to_path_buf());
                }
                gone.insert(path);
            }
            _ => {}
        }
    }
    // A folder inside another one of these is read with it, and so is a song.
    let mut outermost = BTreeSet::new();
    for folder in folders {
        if !folder.ancestors().skip(1).any(|p| outermost.contains(p)) {
            outermost.insert(folder);
        }
    }
    let scanned = |path: &Path| path.ancestors().any(|p| outermost.contains(p));
    songs.retain(|song| !scanned(song));
    gone.retain(|path| !scanned(path));
    for folder in picture_folders {
        if let Err(error) = refresh_folder_cover(library, &folder) {
            crate::logfile::warn(format!(
                "Refreshing artwork in {}: {error:#}",
                folder.display()
            ));
        }
    }
    if songs.is_empty() && gone.is_empty() && sheets.is_empty() && outermost.is_empty() {
        return Ok(true);
    }
    let trees = outermost.iter().chain(&gone);
    sheets.extend(active_sheets(
        library,
        songs.iter().chain(&gone),
        trees.clone(),
    )?);
    for folder in trees {
        sheets.extend(index.under(folder).cloned());
    }
    let cancel = AtomicBool::new(false);
    let mut state = ScanProgress::default();
    let mut seen = HashSet::new();
    let mut known = HashMap::new();
    if songs.len() > 100 {
        for root in &roots {
            known.extend(known_files(library, root)?);
        }
    }
    for folder in &outermost {
        let (files, found) = folder_files(folder, &cancel, &mut state, &mut |_| {});
        if files.len() > 100 {
            known.extend(known_files(library, folder)?);
        }
        seen.extend(
            files
                .iter()
                .chain(&found)
                .map(|p| p.to_string_lossy().into_owned()),
        );
        songs.extend(files);
        sheets.extend(found);
    }
    let changed = update_sheets(library, &roots, index, sheets, &mut songs)?;
    let touched = songs
        .iter()
        .chain(&changed)
        .filter(|path| !scanned(path))
        .filter_map(|path| path.parent().map(Path::to_path_buf))
        .chain(outermost.iter().cloned())
        .collect();
    let mut broken = vec![];
    // New songs come first, so that a renamed file takes over its old record.
    import_files(
        library,
        songs.into_iter().collect(),
        &known,
        &cancel,
        &mut state,
        &mut broken,
        &mut |_| {},
    )?;
    for path in gone.iter().chain(&outermost) {
        mark_missing(library, path, &seen)?;
    }
    if library
        .settings()
        .is_ok_and(|settings| settings.forget_missing)
    {
        library.forget_missing(&broken)?;
    }
    if state.imported > 0 || !changed.is_empty() {
        library.apply_album_rule_in(&touched)?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watch_change(library: &Library, change: impl FnOnce()) {
        let (tx, rx) = crossbeam_channel::bounded(1);
        let _watcher = watch(library.clone(), move || {
            let _ = tx.try_send(());
        })
        .unwrap();
        change();
        rx.recv_timeout(std::time::Duration::from_secs(8)).unwrap();
    }

    fn write_while_watching(library: &Library, audio: &Path) {
        watch_change(library, || write_song(audio, 31));
    }

    #[test]
    fn watching_imports_new_files_and_notifies_the_view() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("music");
        std::fs::create_dir(&root).unwrap();
        let library = Library::open(dir.path().join("db")).unwrap();
        library
            .add_root(&root.canonicalize().unwrap().to_string_lossy())
            .unwrap();
        write_while_watching(&library, &root.join("new.wav"));
        assert_eq!(library.count().unwrap(), 1);
    }

    fn write_song(path: &Path, sample: i16) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut writer = hound::WavWriter::create(
            path,
            hound::WavSpec {
                channels: 1,
                sample_rate: 44100,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for _ in 0..4410 {
            writer.write_sample(sample).unwrap();
        }
        writer.finalize().unwrap();
    }

    /// A library with one music folder, read once.
    fn music(files: &[&str]) -> (tempfile::TempDir, PathBuf, Library) {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap().join("music");
        std::fs::create_dir(&root).unwrap();
        for (number, file) in files.iter().enumerate() {
            write_song(&root.join(file), number as i16 + 1);
        }
        let library = Library::open(directory.path().join("db")).unwrap();
        import(&library, &root, Default::default(), |_| {}).unwrap();
        (directory, root, library)
    }

    fn sheet_index(library: &Library) -> crate::cue::SheetIndex {
        crate::cue::SheetIndex::discover(library, &library.roots().unwrap())
    }

    fn watcher(library: &Library) -> impl FnMut(&[(PathBuf, bool)]) + '_ {
        let mut index = sheet_index(library);
        move |changed| {
            import_changes(library, changed.iter().cloned().collect(), &mut index).unwrap();
        }
    }

    fn report(library: &Library, changed: &[(PathBuf, bool)]) {
        watcher(library)(changed);
    }

    fn names(library: &Library, rule: &str) -> Vec<String> {
        let mut names: Vec<String> = library
            .search(rule)
            .unwrap()
            .into_iter()
            .filter(|track| !track.missing)
            .map(|track| track.title)
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_change_reads_only_what_it_names() {
        let (_directory, root, library) = music(&["a.wav", "b.wav", "sub/c.wav"]);
        // Two files are new and one is named: the other shows whether everything was read.
        write_song(&root.join("d.wav"), 10);
        write_song(&root.join("unseen.wav"), 11);
        report(&library, &[(root.join("d.wav"), true)]);
        assert_eq!(names(&library, ""), ["a", "b", "c", "d"]);

        // A renamed song keeps its record.
        let before = library.search("a").unwrap().remove(0);
        library.rate(&before.id, 4).unwrap();
        fs::rename(root.join("a.wav"), root.join("sub/moved.wav")).unwrap();
        report(
            &library,
            &[
                (root.join("a.wav"), true),
                (root.join("sub/moved.wav"), true),
            ],
        );
        let after = library.track(&before.id).unwrap().unwrap();
        assert_eq!((after.title.as_str(), after.rating), ("moved", 4));
        assert_eq!(names(&library, ""), ["b", "c", "d", "moved"]);

        fs::remove_file(root.join("b.wav")).unwrap();
        report(&library, &[(root.join("b.wav"), true)]);
        assert_eq!(names(&library, ""), ["c", "d", "moved"]);

        // A folder that came is read whole, and one that only changed is not.
        write_song(&root.join("album/one.wav"), 20);
        write_song(&root.join("album/two.wav"), 21);
        report(&library, &[(root.join("album"), false)]);
        assert_eq!(names(&library, ""), ["c", "d", "moved"]);
        report(&library, &[(root.join("album"), true)]);
        assert_eq!(names(&library, ""), ["c", "d", "moved", "one", "two"]);
        assert_eq!(library.roots().unwrap().len(), 1);

        fs::rename(root.join("album"), root.parent().unwrap().join("away")).unwrap();
        report(&library, &[(root.join("album"), true)]);
        assert_eq!(names(&library, ""), ["c", "d", "moved"]);
    }

    #[test]
    fn an_unplugged_music_folder_keeps_its_songs() {
        let (_directory, root, library) = music(&["a.wav", "sub/b.wav"]);
        fs::rename(&root, root.with_file_name("unplugged")).unwrap();
        report(
            &library,
            &[
                (root.clone(), true),
                (root.join("a.wav"), true),
                (root.join("sub"), true),
            ],
        );
        assert_eq!(names(&library, ""), ["a", "b"]);
    }

    fn write_sheet(sheet: &Path, recording: &str) {
        fs::write(
            sheet,
            format!(
                "FILE \"{recording}\" WAVE\n\
                 TRACK 01 AUDIO\n  TITLE \"First\"\n  INDEX 01 00:00:00\n\
                 TRACK 02 AUDIO\n  TITLE \"Second\"\n  INDEX 01 00:00:04\n"
            ),
        )
        .unwrap();
    }

    #[test]
    fn a_change_beside_a_cue_sheet_keeps_the_album_split() {
        let (_directory, root, library) = music(&["other.wav"]);
        let mut notify = watcher(&library);
        let audio = root.join("live/show.wav");
        let sheet = root.join("live/show.cue");
        write_song(&audio, 30);
        write_sheet(&sheet, "show.wav");
        notify(&[(sheet.clone(), true)]);
        assert_eq!(names(&library, ""), ["First", "Second", "other"]);
        notify(&[(audio, false)]);
        assert_eq!(names(&library, ""), ["First", "Second", "other"]);

        fs::remove_file(&sheet).unwrap();
        notify(&[(sheet, true)]);
        assert_eq!(names(&library, ""), ["other", "show"]);
    }

    fn cue_album(recording: &str) -> (tempfile::TempDir, PathBuf, Library) {
        let (directory, root, library) = music(&[]);
        write_song(&root.join(recording), 30);
        write_sheet(&root.join("show.cue"), recording);
        import(&library, &root, Default::default(), |_| {}).unwrap();
        assert_eq!(names(&library, ""), ["First", "Second"]);
        (directory, root, library)
    }

    fn sibling_cue_album() -> (tempfile::TempDir, PathBuf, Library) {
        sibling_cue_album_at("live/show.wav")
    }

    fn sibling_cue_album_at(recording: &str) -> (tempfile::TempDir, PathBuf, Library) {
        let (directory, root, library) = music(&[]);
        write_song(&root.join(recording), 30);
        fs::create_dir(root.join("sheets")).unwrap();
        write_sheet(&root.join("sheets/show.cue"), &format!("../{recording}"));
        import(&library, &root, Default::default(), |_| {}).unwrap();
        assert_eq!(names(&library, ""), ["First", "Second"]);
        (directory, root, library)
    }

    fn check_watched_album(library: &Library, root: &Path, expected: &[&str]) {
        let watched = names(library, "");
        import(library, root, Default::default(), |_| {}).unwrap();
        assert_eq!(names(library, ""), expected);
        assert_eq!(watched, expected);
    }

    #[test]
    fn sibling_cue_and_audio_arriving_together_import_only_split_tracks() {
        for reported in ["sheets/show.cue", "sheets"] {
            let (_directory, root, library) = music(&[]);
            let audio = root.join("live/show.wav");
            fs::create_dir(root.join("sheets")).unwrap();
            write_sheet(&root.join("sheets/show.cue"), "../live/show.wav");
            write_song(&audio, 30);
            report(&library, &[(root.join(reported), true), (audio, true)]);
            check_watched_album(&library, &root, &["First", "Second"]);
        }
    }

    #[test]
    fn arriving_sibling_folders_agree_in_either_scan_order() {
        for (sheets, recordings) in [("a", "z"), ("z", "a")] {
            let (_directory, root, library) = music(&[]);
            let mut index = crate::cue::SheetIndex::default();
            let sheet = root.join(sheets).join("show.cue");
            let audio = root.join(recordings).join("show.wav");
            write_song(&audio, 30);
            fs::create_dir(root.join(sheets)).unwrap();
            write_sheet(&sheet, &format!("../{recordings}/show.wav"));
            import_changes(
                &library,
                HashMap::from([(root.join(sheets), true), (root.join(recordings), true)]),
                &mut index,
            )
            .unwrap();
            assert_eq!(index.candidates(&audio).collect::<Vec<_>>(), [&sheet]);
            check_watched_album(&library, &root, &["First", "Second"]);
        }
    }

    #[test]
    fn replacing_a_sheet_folder_releases_the_previous_recording() {
        for replace_sheet in [true, false] {
            let (directory, root, library) = sibling_cue_album();
            write_song(&root.join("live/next.wav"), 31);
            import(&library, &root, Default::default(), |_| {}).unwrap();
            let sheets = root.join("sheets");
            fs::rename(&sheets, directory.path().join("away")).unwrap();
            fs::create_dir(&sheets).unwrap();
            if replace_sheet {
                write_sheet(&sheets.join("show.cue"), "../live/next.wav");
            }
            report(&library, &[(sheets, true)]);
            if replace_sheet {
                check_watched_album(&library, &root, &["First", "Second", "show"]);
            } else {
                check_watched_album(&library, &root, &["next", "show"]);
            }
        }
    }

    #[test]
    fn arriving_exact_recording_replaces_the_fallback() {
        let (_directory, root, library) = music(&["show.wav"]);
        fs::create_dir(root.join("live")).unwrap();
        write_sheet(&root.join("show.cue"), "live/show.wav");
        import(&library, &root, Default::default(), |_| {}).unwrap();
        let split_audio = || {
            library
                .search("")
                .unwrap()
                .into_iter()
                .filter(|t| !t.missing)
                .filter_map(|t| t.cue.map(|span| PathBuf::from(span.audio)))
                .collect::<Vec<_>>()
        };
        assert_eq!(split_audio(), vec![root.join("show.wav"); 2]);
        let exact = root.join("live/show.wav");
        write_while_watching(&library, &exact);
        assert_eq!(split_audio(), vec![exact.clone(); 2]);
        check_watched_album(&library, &root, &["First", "Second", "show"]);
        assert_eq!(split_audio(), vec![exact; 2]);
    }

    #[test]
    fn deleting_a_sheet_finds_another_owner_added_while_stopped() {
        let (_directory, root, library) = sibling_cue_album();
        let other = root.join("live/alternate.cue");
        write_sheet(&other, "show.wav");
        rename_first_track(&other);
        watch_change(&library, || {
            fs::remove_file(root.join("sheets/show.cue")).unwrap()
        });
        check_watched_album(&library, &root, &["Changed", "Second"]);
    }

    #[test]
    fn legacy_sheets_are_not_rechecked_for_unrelated_edits() {
        let (_directory, root, library) = sibling_cue_album();
        let db = library.connection().unwrap();
        assert_eq!(
            db.execute(
                "UPDATE tracks SET data=json_remove(data,'$.cue_sheet_hash')",
                []
            )
            .unwrap(),
            2
        );
        let mut index = sheet_index(&library);
        let other = root.join("other/show.wav");
        write_song(&other, 42);
        assert_eq!(index.candidates(&other).count(), 0);
        assert_eq!(index.candidates(&root.join("live/show.wav")).count(), 1);
        import_changes(&library, HashMap::from([(other, false)]), &mut index).unwrap();
        assert!(
            library
                .search("")
                .unwrap()
                .iter()
                .all(|t| t.cue_sheet_hash.is_none())
        );
        check_watched_album(&library, &root, &["First", "Second", "show"]);
    }

    #[test]
    fn watcher_forgets_pending_references_after_retarget_and_folder_removal() {
        let (directory, root, library) = sibling_cue_album();
        let mut index = sheet_index(&library);
        let sheets = root.join("sheets");
        let sheet = sheets.join("show.cue");
        let next = root.join("other/next.wav");
        write_sheet(&sheet, "../other/next.wav");
        import_changes(&library, HashMap::from([(sheet, false)]), &mut index).unwrap();
        assert_eq!(index.candidates(&root.join("live/show.wav")).count(), 0);
        assert_eq!(index.candidates(&next).count(), 1);
        fs::rename(&sheets, directory.path().join("away")).unwrap();
        import_changes(&library, HashMap::from([(sheets, true)]), &mut index).unwrap();
        assert_eq!(index.candidates(&next).count(), 0);
        check_watched_album(&library, &root, &["show"]);
    }

    #[cfg(windows)]
    #[test]
    fn absolute_cue_paths_match_windows_notifications() {
        for case in ["added", "retargeted", "awaiting audio"] {
            let (_directory, root, library) = music(&["music/old.wav"]);
            let sheet = root.join("show.cue");
            let audio = root.join("music/new.wav");
            let absolute = audio.to_str().unwrap().trim_start_matches(r"\\?\");
            if case != "awaiting audio" {
                write_song(&audio, 2);
            }
            if case == "retargeted" {
                write_sheet(&sheet, "music/old.wav");
            } else if case == "awaiting audio" {
                write_sheet(&sheet, absolute);
            }
            import(&library, &root, Default::default(), |_| {}).unwrap();
            write_sheet(&sheet, absolute);
            let mut index = sheet_index(&library);
            write_song(&audio, 3);
            import_changes(&library, HashMap::from([(audio.clone(), true)]), &mut index).unwrap();
            let paths: Vec<_> = library
                .search("")
                .unwrap()
                .into_iter()
                .filter(|t| !t.missing)
                .filter_map(|t| t.cue.map(|span| PathBuf::from(span.audio)))
                .collect();
            assert_eq!(paths, vec![audio; 2], "{case}");
            check_watched_album(&library, &root, &["First", "Second", "old"]);
        }
    }

    #[cfg(windows)]
    #[test]
    fn locked_sheets_retry_in_bounded_batches_without_starving_later_sheets() {
        use std::os::windows::fs::OpenOptionsExt;
        let (_directory, root, library) = music(&["other.wav"]);
        let mut locks = Vec::new();
        for i in 0..24 {
            let sheet = root.join(format!("{i:02}.cue"));
            let song = format!("{i:02}.wav");
            write_song(&root.join(&song), i + 10);
            write_sheet(&sheet, &song);
            locks.push(
                File::options()
                    .read(true)
                    .share_mode(0)
                    .open(sheet)
                    .unwrap(),
            );
        }
        let mut report = watcher(&library);
        locks.truncate(8);
        let edit = [(root.join("other.wav"), false)];
        report(&edit);
        assert!(names(&library, "First").len() <= 8);
        for _ in 0..6 {
            report(&edit);
        }
        assert_eq!(names(&library, "First").len(), 16);
        drop(locks);
        for _ in 0..3 {
            report(&edit);
        }
        assert_eq!(names(&library, "First").len(), 24);
    }

    #[cfg(windows)]
    #[test]
    fn unlocked_sheet_recovers_without_another_file_event() {
        use std::os::windows::fs::OpenOptionsExt;
        let (_directory, root, library) = sibling_cue_album();
        let sheet = root.join("sheets/show.cue");
        rename_first_track(&sheet);
        let lock = File::options()
            .read(true)
            .share_mode(0)
            .open(sheet)
            .unwrap();
        let (tx, rx) = crossbeam_channel::unbounded();
        let _watcher = watch(library.clone(), move || {
            let _ = tx.send(());
        })
        .unwrap();
        write_song(&root.join("other.wav"), 11);
        rx.recv_timeout(std::time::Duration::from_secs(8)).unwrap();
        assert_eq!(names(&library, ""), ["First", "Second", "other"]);
        drop(lock);
        rx.recv_timeout(std::time::Duration::from_secs(8)).unwrap();
        check_watched_album(&library, &root, &["Changed", "Second", "other"]);
    }

    #[cfg(windows)]
    #[test]
    fn locked_during_discovery_retries_when_audio_arrives() {
        use std::os::windows::fs::OpenOptionsExt;
        let (_directory, root, library) = music(&[]);
        let sheet = root.join("show.cue");
        write_sheet(&sheet, "live/show.wav");
        import(&library, &root, Default::default(), |_| {}).unwrap();
        let lock = File::options()
            .read(true)
            .share_mode(0)
            .open(&sheet)
            .unwrap();
        let mut index = sheet_index(&library);
        drop(lock);
        let audio = root.join("live/show.wav");
        write_song(&audio, 31);
        import_changes(&library, HashMap::from([(audio, true)]), &mut index).unwrap();
        check_watched_album(&library, &root, &["First", "Second"]);
    }

    #[test]
    fn removing_audio_before_the_first_sheet_import_finds_the_fallback() {
        for removed in ["live/show.wav", "live"] {
            let (directory, root, library) = music(&["live/show.wav", "sheets/show.wav"]);
            write_sheet(&root.join("sheets/show.cue"), "../live/show.wav");
            let mut notify = watcher(&library);
            let path = root.join(removed);
            fs::rename(&path, directory.path().join("away")).unwrap();
            notify(&[(path, true)]);
            check_watched_album(&library, &root, &["First", "Second"]);
        }
    }

    #[test]
    fn same_filename_beside_sheets_does_not_revisit_exact_recordings() {
        let (_directory, root, library) = sibling_cue_album();
        let other = root.join("sheets/show.wav");
        write_song(&other, 31);
        library
            .connection()
            .unwrap()
            .execute(
                "UPDATE tracks SET data=json_remove(data,'$.cue_sheet_hash')",
                [],
            )
            .unwrap();
        let mut index = sheet_index(&library);
        import_changes(&library, HashMap::from([(other.clone(), true)]), &mut index).unwrap();
        assert_eq!(index.candidates(&other).count(), 0);
        assert!(
            library
                .search("")
                .unwrap()
                .iter()
                .all(|t| t.cue_sheet_hash.is_none())
        );
        // The fallback becomes relevant when the preferred recording disappears.
        let audio = root.join("live/show.wav");
        fs::remove_file(&audio).unwrap();
        import_changes(&library, HashMap::from([(audio.clone(), true)]), &mut index).unwrap();
        assert_eq!(index.candidates(&other).count(), 1);
        assert_eq!(index.candidates(&audio).count(), 1);
        check_watched_album(&library, &root, &["First", "Second"]);
        write_song(&audio, 33);
        import_changes(&library, HashMap::from([(audio, true)]), &mut index).unwrap();
        assert_eq!(index.candidates(&other).count(), 0);
        check_watched_album(&library, &root, &["First", "Second", "show"]);
    }

    #[cfg(windows)]
    #[test]
    fn case_rename_preserves_the_active_playlist_entry_over_retired_history() {
        check_case_collision(false);
    }

    #[cfg(windows)]
    #[test]
    fn case_rename_and_retarget_release_the_previous_recording_despite_history() {
        check_case_collision(true);
    }

    #[cfg(windows)]
    fn check_case_collision(retarget: bool) {
        let (_directory, root, library) = music(&["a.wav", "b.wav"]);
        let old = root.join("show.cue");
        let new = root.join("SHOW.cue");
        write_sheet(&new, "b.wav");
        import(&library, &root, Default::default(), |_| {}).unwrap();
        let retired = library.search("First").unwrap().remove(0);
        library.rate(&retired.id, 1).unwrap();
        fs::remove_file(&new).unwrap();
        import(&library, &root, Default::default(), |_| {}).unwrap();
        write_sheet(&old, "a.wav");
        import(&library, &root, Default::default(), |_| {}).unwrap();
        let first = library
            .track_by_path(&format!("{}#1", old.display()))
            .unwrap()
            .unwrap();
        assert_ne!(first.id, retired.id);
        library.rate(&first.id, 5).unwrap();
        let playlist = crate::model::Playlist {
            id: "test".into(),
            name: "Favourites".into(),
            track_ids: vec![first.id.clone()],
            updated_at: 1,
            ..Default::default()
        };
        library.save_playlist(&playlist).unwrap();
        let mut report = watcher(&library);
        fs::rename(&old, &new).unwrap();
        if retarget {
            write_sheet(&new, "b.wav");
        }
        report(&[(new.clone(), true)]);
        let whole = if retarget { "a" } else { "b" };
        for rescan in [false, true] {
            if rescan {
                import(&library, &root, Default::default(), |_| {}).unwrap();
            }
            assert_eq!(names(&library, ""), ["First", "Second", whole]);
            let saved = library.playlist_tracks(&playlist).unwrap().remove(0);
            assert!(!saved.missing);
            assert_eq!(saved.id, first.id);
            assert_eq!(saved.rating, 5);
            assert_eq!(saved.path, format!("{}#1", new.display()));
            let history = library.track(&retired.id).unwrap().unwrap();
            assert!(history.missing);
            assert_eq!(history.rating, 1);
        }
    }

    #[cfg(windows)]
    #[test]
    fn case_rename_keeps_temporarily_unavailable_cue_tracks() {
        for event in ["missing track", "missing audio", "after restart", "offline"] {
            let (_directory, root, library) = sibling_cue_album();
            let old = root.join("sheets/show.cue");
            let new = old.with_file_name("SHOW.cue");
            let audio = root.join("live/show.wav");
            let first = library.search("First").unwrap().remove(0);
            library.rate(&first.id, 5).unwrap();
            if event != "missing track" {
                fs::remove_file(&audio).unwrap();
            } else {
                fs::write(
                    &old,
                    "FILE \"../live/show.wav\" WAVE\nTRACK 02 AUDIO\n INDEX 01 00:00:04\n",
                )
                .unwrap();
            }
            import(&library, &root, Default::default(), |_| {}).unwrap();
            assert!(library.track(&first.id).unwrap().unwrap().missing);
            let mut report = watcher(&library);
            fs::rename(&old, &new).unwrap();
            write_song(&audio, 30);
            write_sheet(&new, "../live/show.wav");
            match event {
                "offline" => {
                    import(&library, &root, Default::default(), |_| {}).unwrap();
                }
                "after restart" => watcher(&library)(&[(audio, true)]),
                _ => report(&[(new.clone(), true), (audio, true)]),
            }
            let saved = library.track(&first.id).unwrap().unwrap();
            assert!(!saved.missing);
            assert_eq!(saved.rating, 5);
            assert_eq!(saved.path, format!("{}#1", new.display()));
            check_watched_album(&library, &root, &["First", "Second"]);
        }
    }

    #[cfg(windows)]
    #[test]
    fn mixed_folder_case_rename_keeps_one_rated_whole_song() {
        for event in ["both", "new only", "offline"] {
            let (_directory, root, library) = sibling_cue_album();
            let old = root.join("sheets");
            let new = root.join("SHEETS");
            write_song(&old.join("other.wav"), 90);
            import(&library, &root, Default::default(), |_| {}).unwrap();
            let other = library.search("other").unwrap().remove(0);
            library.rate(&other.id, 4).unwrap();
            let mut report = watcher(&library);
            fs::rename(&old, &new).unwrap();
            if event == "new only" {
                // A write in the same batch invalidates any content-hash match.
                write_song(&new.join("other.wav"), 91);
            }
            let check = || {
                let saved = library.track(&other.id).unwrap().unwrap();
                assert_eq!(Path::new(&saved.path), new.join("other.wav"));
                assert!(!saved.missing);
                assert_eq!(saved.rating, 4);
                assert_eq!(names(&library, ""), ["First", "Second", "other"]);
            };
            if event != "offline" {
                let mut paths = vec![(new.clone(), true)];
                if event == "both" {
                    paths.push((old, true));
                }
                report(&paths);
                check();
            }
            import(&library, &root, Default::default(), |_| {}).unwrap();
            check();
        }
    }

    #[test]
    fn replacing_sheet_with_directory_restores_whole_recording() {
        for event in ["watching", "after restart", "offline"] {
            let (_directory, root, library) = sibling_cue_album();
            let sheet = root.join("sheets/show.cue");
            let mut index = sheet_index(&library);
            fs::remove_file(&sheet).unwrap();
            fs::create_dir(&sheet).unwrap();
            if event == "offline" {
                import(&library, &root, Default::default(), |_| {}).unwrap();
            } else {
                if event == "after restart" {
                    index = sheet_index(&library);
                }
                import_changes(&library, HashMap::from([(sheet, true)]), &mut index).unwrap();
            }
            check_released_recording(&library, &root, "live/show.wav");
        }
    }

    #[cfg(windows)]
    #[test]
    fn case_only_sheet_renames_keep_identity_on_watch_and_rescan() {
        for (old, new) in [("sheets/show.cue", "sheets/SHOW.cue"), ("sheets", "SHEETS")] {
            for event in ["both", "new only", "after restart", "offline"] {
                let (_directory, root, library) = sibling_cue_album();
                let mut index = sheet_index(&library);
                let first = library.search("First").unwrap().remove(0);
                library.rate(&first.id, 4).unwrap();
                let from = root.join(old);
                let to = root.join(new);
                fs::rename(&from, &to).unwrap();
                let sheet = if to.is_dir() {
                    to.join("show.cue")
                } else {
                    to.clone()
                };
                let check = || {
                    assert_eq!(names(&library, ""), ["First", "Second"]);
                    let saved = library.track(&first.id).unwrap().unwrap();
                    assert!(!saved.missing);
                    assert_eq!(saved.rating, 4);
                    assert_eq!(saved.path, format!("{}#1", sheet.display()));
                };
                if event == "after restart" {
                    index = sheet_index(&library);
                    import_changes(
                        &library,
                        HashMap::from([(sheet.clone(), false)]),
                        &mut index,
                    )
                    .unwrap();
                    check();
                } else if event != "offline" {
                    let mut changes = HashMap::from([(to, true)]);
                    if event == "both" {
                        changes.insert(from, true);
                    }
                    import_changes(&library, changes, &mut index).unwrap();
                    check();
                    let audio = root.join("live/show.wav");
                    assert_eq!(index.candidates(&audio).collect::<Vec<_>>(), [&sheet]);
                    import_changes(&library, HashMap::from([(audio, false)]), &mut index).unwrap();
                    check();
                }
                import(&library, &root, Default::default(), |_| {}).unwrap();
                check();
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn case_only_audio_folder_rename_does_not_import_a_covered_wav() {
        for together in [false, true] {
            let (_directory, root, library) = music(&["live/show.wav"]);
            if together {
                write_sheet(&root.join("live/show.cue"), "show.wav");
            } else {
                write_sheet(&root.join("show.cue"), "live/show.wav");
            }
            import(&library, &root, Default::default(), |_| {}).unwrap();
            let mut notify = watcher(&library);
            let old = root.join("live");
            let new = root.join("LIVE");
            fs::rename(&old, &new).unwrap();
            notify(&[(old, true), (new.clone(), true)]);
            let audio = new.join("show.wav");
            for track in library
                .search("")
                .unwrap()
                .into_iter()
                .filter(|t| !t.missing)
            {
                assert_eq!(Path::new(&track.cue.unwrap().audio), audio);
            }
            check_watched_album(&library, &root, &["First", "Second"]);
        }
    }

    #[test]
    fn removing_directory_ending_in_cue_restores_recording() {
        let (directory, root, library) = music(&["live/show.wav"]);
        let folder = root.join("sheets.cue");
        fs::create_dir(&folder).unwrap();
        write_sheet(&folder.join("show.cue"), "../live/show.wav");
        import(&library, &root, Default::default(), |_| {}).unwrap();
        let mut index = sheet_index(&library);
        fs::rename(&folder, directory.path().join("away")).unwrap();
        import_changes(&library, HashMap::from([(folder, true)]), &mut index).unwrap();
        check_released_recording(&library, &root, "live/show.wav");
    }

    #[test]
    fn new_sheet_reconciles_owners_deleted_or_retargeted_while_stopped() {
        for deleted in [true, false] {
            let (_directory, root, library) = sibling_cue_album();
            let old = root.join("sheets/show.cue");
            let new = root.join("sheets/new.cue");
            write_song(&root.join("live/other.wav"), 31);
            import(&library, &root, Default::default(), |_| {}).unwrap();
            if deleted {
                fs::remove_file(old).unwrap();
            } else {
                write_sheet(&old, "../live/other.wav");
            }
            let mut report = watcher(&library);
            write_sheet(&new, "../live/show.wav");
            rename_first_track(&new);
            report(&[(new, true)]);
            let expected: &[&str] = if deleted {
                &["Changed", "Second", "other"]
            } else {
                &["Changed", "First", "Second", "Second"]
            };
            check_watched_album(&library, &root, expected);
        }
    }

    #[test]
    fn editing_one_shared_sheet_does_not_reimport_the_others() {
        let (_directory, root, library) = sibling_cue_album();
        let other = root.join("other.cue");
        write_sheet(&other, "live/show.wav");
        import(&library, &root, Default::default(), |_| {}).unwrap();
        library
            .connection()
            .unwrap()
            .execute(
                "UPDATE tracks SET data=json_remove(data,'$.cue_sheet_hash')",
                [],
            )
            .unwrap();
        let mut report = watcher(&library);
        rename_first_track(&other);
        report(&[(other, false)]);
        let tracks = library.search("").unwrap();
        assert_eq!(
            tracks.iter().filter(|t| t.cue_sheet_hash.is_some()).count(),
            2
        );
        check_watched_album(&library, &root, &["Changed", "First", "Second", "Second"]);
    }

    #[test]
    fn new_sheet_finds_other_owner_added_while_stopped() {
        let (_directory, root, library) = music(&["live/show.wav"]);
        write_sheet(&root.join("first.cue"), "live/show.wav");
        let mut index = sheet_index(&library);
        let next = root.join("live/second.cue");
        write_sheet(&next, "show.wav");
        rename_first_track(&next);
        import_changes(&library, HashMap::from([(next, true)]), &mut index).unwrap();
        check_watched_album(&library, &root, &["Changed", "First", "Second", "Second"]);
    }

    #[test]
    fn deleting_a_sibling_cue_restores_the_whole_recording() {
        let (_directory, root, library) = sibling_cue_album();
        let sheet = root.join("sheets/show.cue");
        fs::remove_file(&sheet).unwrap();
        report(&library, &[(sheet, true)]);
        check_watched_album(&library, &root, &["show"]);
    }

    fn set_modified(path: &Path, time: std::time::SystemTime) {
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }

    #[test]
    fn retargeting_a_sibling_cue_restores_the_previous_recording() {
        let (_directory, root, library) = sibling_cue_album();
        let sheet = root.join("sheets/show.cue");
        let next = root.join("live/second.wav");
        write_song(&next, 31);
        // A copy can preserve timestamps. The target path still changed.
        let modified = fs::metadata(&sheet).unwrap().modified().unwrap();
        set_modified(&next, modified);
        import(&library, &root, Default::default(), |_| {}).unwrap();
        assert_eq!(names(&library, ""), ["First", "Second", "second"]);

        write_sheet(&sheet, "../live/second.wav");
        set_modified(&sheet, modified);
        report(&library, &[(sheet, false)]);
        let split: Vec<_> = library
            .search("")
            .unwrap()
            .into_iter()
            .filter(|t| !t.missing)
            .filter_map(|t| t.cue)
            .collect();
        assert_eq!(split.len(), 2);
        assert!(split.iter().all(|span| Path::new(&span.audio) == next));
        check_watched_album(&library, &root, &["First", "Second", "show"]);
    }

    #[test]
    fn a_retired_cue_does_not_expand_a_recording_edit_to_the_root() {
        let (_directory, root, library) = sibling_cue_album();
        fs::remove_file(root.join("sheets/show.cue")).unwrap();
        import(&library, &root, Default::default(), |_| {}).unwrap();
        assert_eq!(names(&library, ""), ["show"]);
        // The missing split rows keep their history. Only the WAV was reported.
        write_song(&root.join("unseen.wav"), 37);
        let audio = root.join("live/show.wav");
        let recording = || {
            library
                .track_by_path(&audio.to_string_lossy())
                .unwrap()
                .unwrap()
        };
        let before = recording();
        write_song(&audio, 31);
        set_modified(
            &audio,
            std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000),
        );
        report(&library, &[(audio.clone(), false)]);
        assert_eq!(names(&library, ""), ["show"]);
        assert_ne!(recording().content_hash, before.content_hash);
    }

    #[test]
    fn arriving_audio_finds_an_older_unindexed_cue() {
        let (_directory, root, library) = music(&[]);
        // Older libraries did not record sheets that had no playable tracks.
        write_sheet(&root.join("show.cue"), "live/show.wav");
        write_while_watching(&library, &root.join("live/show.wav"));
        check_watched_album(&library, &root, &["First", "Second"]);
    }

    #[test]
    fn editing_existing_audio_finds_a_cue_added_while_stopped() {
        for (sheet, recording) in [
            ("live/show.cue", "show.wav"),
            ("show.cue", "live/show.wav"),
            ("sheets/show.cue", "../live/show.wav"),
        ] {
            let (_directory, root, library) = music(&["live/show.wav"]);
            fs::create_dir(root.join("sheets")).unwrap();
            write_sheet(&root.join(sheet), recording);
            write_while_watching(&library, &root.join("live/show.wav"));
            check_watched_album(&library, &root, &["First", "Second"]);
        }
    }

    #[test]
    fn editing_existing_audio_finds_a_cue_retargeted_while_stopped() {
        let (_directory, root, library) = music(&["live/next.wav", "old/show.wav"]);
        let sheet = root.join("live/show.cue");
        write_sheet(&sheet, "../old/show.wav");
        import(&library, &root, Default::default(), |_| {}).unwrap();
        write_sheet(&sheet, "next.wav");
        write_while_watching(&library, &root.join("live/next.wav"));
        check_watched_album(&library, &root, &["First", "Second", "show"]);
    }

    fn rename_first_track(sheet: &Path) {
        let text = fs::read_to_string(sheet).unwrap();
        fs::write(sheet, text.replace("First", "Changed")).unwrap();
    }

    #[test]
    fn editing_deleting_and_recreating_a_cue_stays_in_its_album() {
        let (_directory, root, library) = music(&["live/show.wav"]);
        let sheet = root.join("live/show.cue");
        write_sheet(&sheet, "show.wav");
        import(&library, &root, Default::default(), |_| {}).unwrap();
        let mut notify = watcher(&library);
        // A root scan would pick up this unrelated, unreported file.
        write_song(&root.join("unseen.wav"), 37);
        rename_first_track(&sheet);
        notify(&[(sheet.clone(), false)]);
        assert_eq!(names(&library, ""), ["Changed", "Second"]);
        fs::remove_file(&sheet).unwrap();
        notify(&[(sheet.clone(), true)]);
        assert_eq!(names(&library, ""), ["show"]);
        write_sheet(&sheet, "show.wav");
        notify(&[(sheet, true)]);
        assert_eq!(names(&library, ""), ["First", "Second"]);
    }

    fn check_released_recording(library: &Library, root: &Path, recording: &str) {
        let visible = || {
            library
                .search("")
                .unwrap()
                .into_iter()
                .filter(|track| !track.missing)
                .map(|track| (PathBuf::from(track.path), track.title, track.cue))
                .collect::<Vec<_>>()
        };
        let audio = root.join(recording).canonicalize().unwrap();
        let whole = [(audio, "show".to_owned(), None)];
        assert_eq!(visible(), whole, "after the watcher update");
        import(library, root, Default::default(), |_| {}).unwrap();
        assert_eq!(visible(), whole, "after a full scan");
    }

    #[test]
    fn moving_a_cue_sheet_folder_out_releases_its_recording() {
        for recording in ["live/audio/show.wav", "live/show.wav"] {
            let (directory, root, library) = sibling_cue_album_at(recording);
            let sheets = root.join("sheets");
            fs::rename(&sheets, directory.path().join("away")).unwrap();
            // Windows can report only the directory, with no event for show.cue.
            report(&library, &[(sheets, true)]);
            check_released_recording(&library, &root, recording);
        }
    }

    #[test]
    fn watching_a_cue_sheet_folder_move_restores_nested_audio_on_first_callback() {
        let recording = "live/audio/show.wav";
        let (directory, root, library) = sibling_cue_album_at(recording);
        watch_change(&library, || {
            fs::rename(root.join("sheets"), directory.path().join("away")).unwrap();
        });
        check_released_recording(&library, &root, recording);
    }

    #[test]
    fn removing_one_sheet_keeps_a_shared_recording_split() {
        let (_directory, root, library) = sibling_cue_album();
        let other = root.join("live/show.cue");
        write_sheet(&other, "show.wav");
        import(&library, &root, Default::default(), |_| {}).unwrap();
        fs::remove_file(&other).unwrap();
        report(&library, &[(other, true)]);
        check_watched_album(&library, &root, &["First", "Second"]);
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_sheet_keeps_its_recording_split() {
        use std::os::windows::fs::OpenOptionsExt;
        let (_directory, root, library) = sibling_cue_album();
        let lock = File::options()
            .read(true)
            .share_mode(0)
            .open(root.join("sheets/show.cue"))
            .unwrap();
        let audio = root.join("live/show.wav");
        write_song(&audio, 32);
        report(&library, &[(audio, false)]);
        drop(lock);
        check_watched_album(&library, &root, &["First", "Second"]);
    }

    #[test]
    fn retargeting_a_sheet_and_editing_both_recordings_stays_local() {
        let (_directory, root, library) = sibling_cue_album();
        let sheet = root.join("sheets/show.cue");
        let old = root.join("live/show.wav");
        let new = root.join("other/next.wav");
        write_song(&root.join("unseen.wav"), 37);
        write_song(&old, 32);
        write_song(&new, 33);
        write_sheet(&sheet, "../other/next.wav");
        report(&library, &[(sheet, false), (old, false), (new, true)]);
        assert_eq!(names(&library, ""), ["First", "Second", "show"]);
    }

    #[test]
    fn a_watched_sheet_waits_for_a_missing_sibling_recording() {
        let (_directory, root, library) = sibling_cue_album();
        let mut notify = watcher(&library);
        let sheet = root.join("sheets/show.cue");
        write_sheet(&sheet, "../other/next.wav");
        notify(&[(sheet, false)]);
        assert_eq!(names(&library, ""), ["show"]);
        let next = root.join("other/next.wav");
        write_song(&next, 32);
        notify(&[(next, true)]);
        check_watched_album(&library, &root, &["First", "Second", "show"]);
    }

    #[test]
    fn a_newer_recording_does_not_hide_cue_title_edits() {
        let (_directory, root, library) = music(&["live/show.wav"]);
        let sheet = root.join("live/show.cue");
        let now = std::time::SystemTime::now();
        set_modified(
            &root.join("live/show.wav"),
            now + std::time::Duration::from_secs(3600),
        );
        write_sheet(&sheet, "show.wav");
        set_modified(&sheet, now - std::time::Duration::from_secs(60));
        import(&library, &root, Default::default(), |_| {}).unwrap();
        rename_first_track(&sheet);
        set_modified(&sheet, now);
        report(&library, &[(sheet, false)]);
        check_watched_album(&library, &root, &["Changed", "Second"]);
    }

    #[test]
    fn deleting_cue_audio_retires_the_split_tracks() {
        let (_directory, root, library) = cue_album("show.wav");
        let audio = root.join("show.wav");
        fs::remove_file(&audio).unwrap();
        report(&library, &[(audio, true)]);
        check_watched_album(&library, &root, &[]);
    }

    #[test]
    fn rewriting_nested_cue_audio_keeps_only_the_split_tracks() {
        let (_directory, root, library) = cue_album("live/audio/show.wav");
        let audio = root.join("live/audio/show.wav");
        write_song(&audio, 31);
        report(&library, &[(audio, false)]);
        check_watched_album(&library, &root, &["First", "Second"]);
    }

    #[test]
    fn rewriting_cue_audio_in_a_sibling_folder_keeps_only_the_split_tracks() {
        let (_directory, root, library) = sibling_cue_album();
        let audio = root.join("live/show.wav");
        write_song(&audio, 31);
        report(&library, &[(audio, false)]);
        check_watched_album(&library, &root, &["First", "Second"]);
    }

    #[test]
    fn deleting_cue_audio_in_a_sibling_folder_retires_the_split_tracks() {
        let (_directory, root, library) = sibling_cue_album();
        let audio = root.join("live/show.wav");
        fs::remove_file(&audio).unwrap();
        report(&library, &[(audio, true)]);
        check_watched_album(&library, &root, &[]);
    }

    #[test]
    fn moving_a_cue_audio_folder_out_retires_the_split_tracks() {
        let (directory, root, library) = cue_album("live/show.wav");
        let live = root.join("live");
        fs::rename(&live, directory.path().join("away")).unwrap();
        report(&library, &[(live, true)]);
        check_watched_album(&library, &root, &[]);
    }

    #[test]
    fn moving_a_cue_audio_folder_in_resolves_an_unmatched_sheet() {
        for (sheet, recording) in [
            ("show.cue", "live/show.wav"),
            ("sheets/show.cue", "../live/show.wav"),
        ] {
            let (directory, root, library) = music(&[]);
            let sheet = root.join(sheet);
            fs::create_dir_all(sheet.parent().unwrap()).unwrap();
            write_sheet(&sheet, recording);
            import(&library, &root, Default::default(), |_| {}).unwrap();
            assert!(names(&library, "").is_empty());
            let away = directory.path().join("away");
            write_song(&away.join("show.wav"), 30);
            let live = root.join("live");
            fs::rename(away, &live).unwrap();
            report(&library, &[(live, true)]);
            check_watched_album(&library, &root, &["First", "Second"]);
        }
    }

    #[test]
    fn an_unrelated_cue_sheet_does_not_trigger_a_root_scan() {
        let (_directory, root, library) = cue_album("live/show.wav");
        write_song(&root.join("unseen.wav"), 37);
        let song = root.join("other/radio.wav");
        write_song(&song, 40);
        report(&library, &[(song, true)]);
        assert_eq!(names(&library, ""), ["First", "Second", "radio"]);
    }

    #[test]
    fn a_new_cover_reaches_songs_without_one() {
        let (_directory, root, library) = music(&["album/a.wav", "b.wav"]);
        let cover = root.join("album/cover.jpg");
        fs::write(&cover, b"made up").unwrap();
        report(&library, &[(cover.clone(), true)]);
        let artwork = |name: &str| library.search(name).unwrap().remove(0).artwork;
        assert_eq!(artwork("a"), Some(cover.to_string_lossy().into_owned()));
        assert_eq!(artwork("b"), None);
    }

    #[test]
    fn image_events_reselect_folder_art_and_preserve_embedded_art() {
        let (_directory, root, library) = music(&["a.wav", "b.wav", "album/c.wav"]);
        let song = |file: &str| {
            library
                .track_by_path(&root.join(file).to_string_lossy())
                .unwrap()
                .unwrap()
        };
        let embedded = library.directory.join("artwork").join("embedded.img");
        let mut b = song("b.wav");
        b.artwork = Some(embedded.to_string_lossy().into_owned());
        library.upsert(&b).unwrap();
        let front = root.join("front.png");
        let cover = root.join("cover.jpg");
        fs::write(&front, b"front").unwrap();
        report(&library, &[(front.clone(), false)]);
        assert_eq!(song("a.wav").artwork.as_deref(), front.to_str());
        fs::write(&cover, b"cover").unwrap();
        report(&library, &[(cover.clone(), true)]);
        assert_eq!(song("a.wav").artwork.as_deref(), cover.to_str());
        fs::remove_file(&cover).unwrap();
        report(&library, &[(cover, true)]);
        assert_eq!(song("a.wav").artwork.as_deref(), front.to_str());
        fs::remove_file(&front).unwrap();
        report(&library, &[(front, true)]);
        assert_eq!(song("a.wav").artwork, None);
        assert_eq!(song("b.wav").artwork.as_deref(), embedded.to_str());
        assert_eq!(song("album/c.wav").artwork, None);
    }

    #[test]
    fn the_watcher_notes_what_came_and_what_only_changed() {
        use notify::{
            Event, EventKind,
            event::{AccessKind, CreateKind, Flag, ModifyKind, RenameMode},
        };
        let mut changes = Changes::default();
        let event = |kind, path: &str| Event::new(kind).add_path(path.into());
        assert!(!changes.note(event(EventKind::Access(AccessKind::Any), "/m/read")));
        assert!(changes.note(event(EventKind::Modify(ModifyKind::Any), "/m/a")));
        assert!(changes.note(event(EventKind::Create(CreateKind::Any), "/m/b")));
        // Written to after it came: it still came.
        assert!(changes.note(event(EventKind::Modify(ModifyKind::Any), "/m/b")));
        let renamed = EventKind::Modify(ModifyKind::Name(RenameMode::Both));
        assert!(changes.note(event(renamed, "/m/c").add_path("/m/d".into())));
        assert!(!changes.lost);
        let mut named: Vec<(PathBuf, bool)> = changes.paths.clone().into_iter().collect();
        named.sort();
        let expected = [
            ("/m/a", false),
            ("/m/b", true),
            ("/m/c", true),
            ("/m/d", true),
        ];
        assert_eq!(named, expected.map(|(path, came)| (path.into(), came)));
        assert!(changes.note(Event::new(EventKind::Other).set_flag(Flag::Rescan)));
        assert!(changes.lost);
    }

    #[test]
    fn a_verified_tag_refresh_saves_measurements_in_one_update() {
        let (_dir, library, tracks) = demo_library();
        let mut track = tracks[0].clone();
        track.analysis_audio_hash = Some(audio_identity(Path::new(&track.path)).unwrap());
        track.replay_gain = Some(-2.5);
        track.replay_peak = Some(0.75);
        library.upsert(&track).unwrap();
        library
            .connection()
            .unwrap()
            .execute_batch(
                "CREATE TABLE tag_saves(id TEXT);
             CREATE TRIGGER count_saves AFTER UPDATE OF data ON tracks
             BEGIN INSERT INTO tag_saves VALUES(NEW.id); END;",
            )
            .unwrap();
        write_tags_one(
            &library,
            &track.id,
            &TagEdit {
                title: Some("Fresh".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let saved = library.track(&track.id).unwrap().unwrap();
        assert_eq!(saved.title, "Fresh");
        assert_eq!(saved.analysis_audio_hash, track.analysis_audio_hash);
        assert_eq!(saved.replay_gain, track.replay_gain);
        assert_eq!(saved.replay_peak, track.replay_peak);
        let updates: i64 = library
            .connection()
            .unwrap()
            .query_row(
                "SELECT count(*) FROM tag_saves WHERE id=?1",
                [&track.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(updates, 1);
        let result = replace_verified(&library, &saved, "Mismatch", |temp| {
            fs::copy(&saved.path, temp)?;
            fs::File::options()
                .write(true)
                .open(&saved.path)?
                .set_modified(
                    std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000),
                )?;
            Ok(())
        });
        assert!(result.unwrap_err().to_string().contains("outside Needle"));
    }

    #[test]
    fn editing_tags_preserves_samples_and_original_backup() {
        use rodio::Decoder;
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("music");
        crate::demo::create(&music).unwrap();
        let library = Library::open(dir.path().join("db")).unwrap();
        let path = music.join("01 - A room with a view.wav");
        import_one(&library, &path).unwrap();
        let track = library.search("").unwrap().remove(0);
        assert_eq!(track.bpm, Some(92.));
        let before: Vec<f32> = Decoder::try_from(File::open(&path).unwrap())
            .unwrap()
            .collect();
        write_tags(
            &library,
            &track.id,
            &TagEdit {
                title: Some("An edited title".into()),
                artist: Some("Björk テスト".into()),
                musicbrainz_id: Some("00000000-0000-4000-8000-000000000001".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let after: Vec<f32> = Decoder::try_from(File::open(&path).unwrap())
            .unwrap()
            .collect();
        assert_eq!(before, after);
        assert_eq!(library.search("edited").unwrap().len(), 1);
        assert_eq!(library.search("BJÖRK").unwrap().len(), 1);
        assert_eq!(
            library.track(&track.id).unwrap().unwrap().title,
            "An edited title"
        );
        assert_eq!(
            fs::read_dir(library.directory.join("backups"))
                .unwrap()
                .count(),
            1
        );
        assert_eq!(library.count().unwrap(), 1);
        assert_eq!(
            library
                .track(&track.id)
                .unwrap()
                .unwrap()
                .musicbrainz_id
                .as_deref(),
            Some("00000000-0000-4000-8000-000000000001")
        );
    }
    #[test]
    fn legacy_move_skips_shared_sizes_cue_songs_and_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("moved.wav");
        fs::write(&path, b"original").unwrap();
        let hash = full_hash(&path).unwrap();
        let library = Library::open(dir.path().join("db")).unwrap();
        let old = Track {
            id: "moved".into(),
            path: dir.path().join("gone.wav").to_string_lossy().into(),
            file_size: 8,
            content_hash: hash,
            ..Default::default()
        };
        for track in [
            Track {
                id: "stream".into(),
                path: "source://test/a".into(),
                content_hash: String::new(),
                ..old.clone()
            },
            Track {
                id: "cue".into(),
                path: "cue#1".into(),
                cue: Some(Default::default()),
                ..old.clone()
            },
            Track {
                id: "same_size".into(),
                path: "gone2.wav".into(),
                content_hash: "different".into(),
                ..old.clone()
            },
            Track {
                id: "exists".into(),
                path: path.to_string_lossy().into(),
                ..old.clone()
            },
        ] {
            library.upsert(&track).unwrap();
        }
        let lookup =
            || moved_before_quick_hashes(&library.connection().unwrap(), &path, 8).unwrap();
        assert!(lookup().is_none());
        library.upsert(&old).unwrap();
        assert_eq!(lookup().unwrap().id, old.id);
    }

    #[test]
    fn imports_incrementally_and_preserves_identity_on_move() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("music");
        fs::create_dir(&music).unwrap();
        let path = music.join("test.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 44100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for _ in 0..4410 {
            writer.write_sample(0i16).unwrap();
        }
        writer.finalize().unwrap();
        let library = Library::open(dir.path().join("db")).unwrap();
        assert!(import_one(&library, &path).unwrap());
        let first = library.search("").unwrap().remove(0);
        library.rate(&first.id, 4).unwrap();
        assert!(!import_one(&library, &path).unwrap());
        let moved = music.join("renamed.wav");
        fs::rename(path, &moved).unwrap();
        import_one(&library, &moved).unwrap();
        let second = library.search("").unwrap().remove(0);
        assert_eq!(first.id, second.id);
        assert_eq!(second.rating, 4);
        assert_eq!(library.count().unwrap(), 1);
        assert!(second.content_hash.starts_with("q1:"));

        // A song recorded with a whole-file hash by an older Needle is still found after a move.
        let mut old = second.clone();
        old.content_hash = full_hash(&moved).unwrap();
        old.metadata_version = 1;
        library.upsert(&old).unwrap();
        let again = music.join("again.wav");
        fs::rename(&moved, &again).unwrap();
        import_one(&library, &again).unwrap();
        let third = library.search("").unwrap().remove(0);
        assert_eq!(third.id, first.id);
        assert_eq!(third.rating, 4);
        assert_eq!(library.count().unwrap(), 1);
    }

    #[test]
    fn a_cover_put_beside_a_song_later_is_found_on_the_next_scan() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("music");
        fs::create_dir(&music).unwrap();
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 8000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(music.join("song.wav"), spec).unwrap();
        for i in 0..800 {
            writer.write_sample(i as i16).unwrap();
        }
        writer.finalize().unwrap();
        let library = Library::open(dir.path().join("db")).unwrap();
        let stop = || Arc::new(AtomicBool::new(false));
        import(&library, &music, stop(), |_| {}).unwrap();
        let path = music.join("song.wav").canonicalize().unwrap();
        let song = |library: &Library| {
            library
                .track_by_path(&path.to_string_lossy())
                .unwrap()
                .unwrap()
        };
        assert_eq!(song(&library).artwork, None);

        // The cover arrives (or Android lets Needle see it): the song is read again for it.
        fs::write(music.join("cover.jpg"), b"x").unwrap();
        let again = import(&library, &music, stop(), |_| {}).unwrap();
        assert_eq!(again.imported, 1);
        assert!(song(&library).artwork.unwrap().ends_with("cover.jpg"));

        // Once it has it, the song is left alone.
        let third = import(&library, &music, stop(), |_| {}).unwrap();
        assert_eq!((third.imported, third.unchanged), (0, 1));
    }

    #[test]
    fn imports_many_files_at_once_and_gives_a_moved_song_to_one_copy() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("music");
        fs::create_dir(&music).unwrap();
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 8000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        for n in 0..60 {
            let mut writer =
                hound::WavWriter::create(music.join(format!("{n:02}.wav")), spec).unwrap();
            for i in 0..800 {
                writer.write_sample((i * (n + 1)) as i16).unwrap();
            }
            writer.finalize().unwrap();
        }
        let library = Library::open(dir.path().join("db")).unwrap();
        let mut reports = 0;
        let state = import(&library, &music, Arc::new(AtomicBool::new(false)), |_| {
            reports += 1
        })
        .unwrap();
        assert_eq!(
            (state.scanned, state.imported, state.errors.len()),
            (60, 60, 0)
        );
        assert!(reports > 1);
        assert_eq!(library.count().unwrap(), 60);
        let again = import(&library, &music, Arc::new(AtomicBool::new(false)), |_| {}).unwrap();
        assert_eq!((again.imported, again.unchanged), (0, 60));

        // The song "00.wav" goes missing and two copies of it appear; one keeps its rating.
        let song = library
            .track_by_path(
                &music
                    .join("00.wav")
                    .canonicalize()
                    .unwrap()
                    .to_string_lossy(),
            )
            .unwrap()
            .unwrap();
        library.rate(&song.id, 5).unwrap();
        fs::copy(music.join("00.wav"), music.join("copy a.wav")).unwrap();
        fs::rename(music.join("00.wav"), music.join("copy b.wav")).unwrap();
        import(&library, &music, Arc::new(AtomicBool::new(false)), |_| {}).unwrap();
        let tracks = library.search("").unwrap();
        let copies: Vec<&Track> = tracks.iter().filter(|t| t.path.contains("copy ")).collect();
        assert_eq!(copies.len(), 2);
        assert_eq!(
            copies
                .iter()
                .filter(|t| t.id == song.id && t.rating == 5)
                .count(),
            1
        );
        assert_eq!(tracks.iter().filter(|t| !t.missing).count(), 61);
    }
    fn demo_library() -> (tempfile::TempDir, Library, Vec<Track>) {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("music");
        crate::demo::create(&music).unwrap();
        let library = Library::open(dir.path().join("db")).unwrap();
        import(&library, &music, Arc::new(AtomicBool::new(false)), |_| {}).unwrap();
        let mut tracks = library.search("").unwrap();
        tracks.sort_by_key(|t| t.track_number);
        assert_eq!(tracks.len(), 3);
        (dir, library, tracks)
    }
    fn samples(path: &str) -> Vec<f32> {
        crate::audio_file::decode(Path::new(path))
            .unwrap()
            .collect()
    }

    /// The temporary copy of a tag write: `.needle-<uuid>.tmp` on Windows, Mac, Linux and the
    /// iPhone and iPad (a hidden file that is no audio to a server or a sync tool watching the
    /// folder); `needle-tmp-<uuid>.<the song's own extension>` on Android (the only kind of new
    /// file it lets a Play build make in a music folder). Only those exact shapes are Needle's
    /// own, on every system. A tag write works through each shape.
    #[test]
    fn each_copy_shape_works_and_only_its_shape_is_ours() {
        let shape = if cfg!(target_os = "android") {
            CopyShape::Audio
        } else {
            CopyShape::Hidden
        };
        assert_eq!(copy_shape(), shape, "this system's shape");
        let song = Path::new("/music/Album/01 Song.FLAC");
        let name = copy_name(song, CopyShape::Audio);
        assert!(
            name.starts_with("needle-tmp-") && name.ends_with(".FLAC"),
            "{name}"
        );
        assert!(is_needle_copy(&name));
        let hidden = copy_name(song, CopyShape::Hidden);
        assert!(
            hidden.starts_with(".needle-") && hidden.ends_with(".tmp"),
            "{hidden}"
        );
        assert!(is_needle_copy(&hidden));
        // A tag write through each shape: the song is written, no copy is left.
        let (_dir, library, tracks) = demo_library();
        for (shape, start) in [
            (CopyShape::Hidden, ".needle-"),
            (CopyShape::Audio, "needle-tmp-"),
        ] {
            TEST_SHAPE.set(Some(shape));
            let title = format!("Through {shape:?}");
            write_tags(
                &library,
                &tracks[0].id,
                &TagEdit {
                    title: Some(title.clone()),
                    ..Default::default()
                },
            )
            .unwrap();
            TEST_SHAPE.set(None);
            assert!(LAST_COPY.with_borrow(|n| n.starts_with(start)), "{shape:?}");
            assert_eq!(library.track(&tracks[0].id).unwrap().unwrap().title, title);
            let folder = Path::new(&tracks[0].path).parent().unwrap();
            assert!(
                fs::read_dir(folder)
                    .unwrap()
                    .flatten()
                    .all(|e| !is_needle_copy(&e.file_name().to_string_lossy())),
                "{shape:?}: no copy left"
            );
        }
        let id = uuid::Uuid::new_v4();
        assert!(is_needle_copy(&format!(".needle-{id}.tmp")));
        for not_ours in [
            format!("needle-tmp-{id}"),
            "needle-tmp-take-2.flac".to_string(),
            format!("needle-tmp-{id}.flac.bak"),
            format!("my needle-tmp-{id}.flac"),
            format!(".needle-{id}.flac"),
            "01 Song.flac".to_string(),
        ] {
            assert!(!is_needle_copy(&not_ours), "{not_ours}");
        }
    }

    /// A leftover copy (a crash or a power cut between the write and the rename) is never a
    /// song: the scan and a watched folder skip it, so the duplicates finder and the rest never
    /// see it. An old one goes when the scan passes it and at the next write in its folder; a
    /// fresh one (a write under way) and a file that only looks like one stay.
    #[test]
    fn a_leftover_copy_is_never_a_song_and_goes() {
        let (dir, library, tracks) = demo_library();
        let song = Path::new(&tracks[0].path);
        let folder = song.parent().unwrap();
        let extension = song.extension().unwrap().to_string_lossy().into_owned();
        let copy = |shape: String| folder.join(shape);
        let old = copy(format!("needle-tmp-{}.{extension}", uuid::Uuid::new_v4()));
        let fresh = copy(format!("needle-tmp-{}.{extension}", uuid::Uuid::new_v4()));
        let older_shape = copy(format!(".needle-{}.tmp", uuid::Uuid::new_v4()));
        let fresh_hidden = copy(format!(".needle-{}.tmp", uuid::Uuid::new_v4()));
        let lookalike = copy(format!("needle-tmp-take-2.{extension}"));
        for path in [&old, &fresh, &older_shape, &fresh_hidden, &lookalike] {
            fs::copy(song, path).unwrap();
        }
        let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        for path in [&old, &older_shape] {
            fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(long_ago)
                .unwrap();
        }
        import(
            &library,
            &dir.path().join("music"),
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )
        .unwrap();
        let all = library.search("").unwrap();
        let name = |t: &Track| {
            Path::new(&t.path)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        };
        assert_eq!(
            all.len(),
            4,
            "the three songs and the look-alike (not ours)"
        );
        assert!(all.iter().all(|t| !is_needle_copy(&name(t))));
        assert!(!old.exists() && !older_shape.exists(), "old leftovers go");
        assert!(fresh.exists() && fresh_hidden.exists() && lookalike.exists());
        assert!(
            !import_one(&library, &fresh).unwrap(),
            "a watched folder skips it"
        );
        assert!(
            crate::doctor::find_duplicates(&all)
                .iter()
                .flat_map(|g| &g.tracks)
                .all(|t| !is_needle_copy(&name(t))),
            "the duplicates finder never sees a copy"
        );
        // The next write in that folder: the copy grown old goes; the look-alike stays; the
        // write leaves no copy of its own.
        for path in [&fresh, &fresh_hidden] {
            fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(long_ago)
                .unwrap();
        }
        write_tags(
            &library,
            &tracks[0].id,
            &TagEdit {
                title: Some("Written".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!fresh.exists() && !fresh_hidden.exists() && lookalike.exists());
        let left: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| is_needle_copy(n))
            .collect();
        assert!(left.is_empty(), "{left:?}");
        assert_eq!(
            library.track(&tracks[0].id).unwrap().unwrap().title,
            "Written"
        );
    }

    #[test]
    fn a_batch_on_several_threads_reports_like_one() {
        let (_directory, library, tracks) = demo_library();
        let mut ids: Vec<String> = tracks.iter().map(|track| track.id.clone()).collect();
        ids.insert(1, "no-such-track".into());
        let edit = TagEdit {
            album: Some("Side by side".into()),
            ..Default::default()
        };
        let mut updates = vec![];
        let report = write_tags_batch_on(
            3,
            &library,
            &ids,
            &edit,
            &AtomicBool::new(false),
            |update| updates.push(update),
        )
        .unwrap();
        // Reported in the order asked for, whichever thread ended first.
        assert_eq!(report.saved, [&ids[..1], &ids[2..]].concat());
        assert_eq!(report.failed.len(), 1);
        assert!(!report.cancelled);
        let told: Vec<&str> = updates.iter().map(|update| &*update.current).collect();
        let paths: Vec<&str> = tracks.iter().map(|track| &*track.path).collect();
        assert_eq!(told, [&paths[..1], &[""], &paths[1..], &[""]].concat());
        assert_eq!(updates.last().unwrap().done, ids.len());
        for track in library.search("").unwrap() {
            assert_eq!(track.album, "Side by side");
        }
    }

    #[test]
    fn batch_edits_report_per_file_results_and_keep_successes() {
        let (_dir, library, tracks) = demo_library();
        let mut ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
        ids.insert(1, "no-such-track".into());
        ids.push(ids[0].clone());
        let before = samples(&tracks[0].path);
        let mut updates = vec![];
        let report = write_tags_batch(
            &library,
            &ids,
            &TagEdit {
                album: Some("Collected".into()),
                album_artist: Some("Various Needles".into()),
                ..Default::default()
            },
            Arc::new(AtomicBool::new(false)),
            |p| updates.push(p),
        )
        .unwrap();
        assert_eq!(report.total, 4);
        assert_eq!(report.saved.len(), 3);
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.failed[0].id, "no-such-track");
        assert!(!report.cancelled);
        assert_eq!(updates.len(), 5);
        assert_eq!(updates[0].current, tracks[0].path);
        let last = updates.last().unwrap();
        assert_eq!((last.done, last.saved, last.failed), (4, 3, 1));
        assert!(last.current.is_empty());
        for track in library.search("").unwrap() {
            assert_eq!(track.album, "Collected");
            assert_eq!(track.album_artist, "Various Needles");
            assert_eq!(track.artist, "Needle Studio");
        }
        assert_eq!(samples(&tracks[0].path), before);
        assert_eq!(library.albums("").unwrap().len(), 1);

        let cancel = Arc::new(AtomicBool::new(true));
        let report = write_tags_batch(
            &library,
            &ids,
            &TagEdit {
                genre: Some("x".into()),
                ..Default::default()
            },
            cancel,
            |_| {},
        )
        .unwrap();
        assert!(report.cancelled);
        assert!(report.saved.is_empty() && report.failed.is_empty());

        let backups = fs::read_dir(library.directory.join("backups"))
            .unwrap()
            .count();
        let invalid = TagEdit {
            title: Some("never written".into()),
            musicbrainz_id: Some("not a uuid".into()),
            ..Default::default()
        };
        assert!(
            write_tags_batch(
                &library,
                &ids,
                &invalid,
                Arc::new(AtomicBool::new(false)),
                |_| {}
            )
            .is_err()
        );
        assert!(
            write_tags_batch(
                &library,
                &ids,
                &TagEdit::default(),
                Arc::new(AtomicBool::new(false)),
                |_| {}
            )
            .is_err()
        );
        assert_eq!(
            fs::read_dir(library.directory.join("backups"))
                .unwrap()
                .count(),
            backups
        );
        assert!(library.search("never").unwrap().is_empty());
    }

    #[test]
    fn album_artist_and_track_number_round_trip_and_clear() {
        let (_dir, library, tracks) = demo_library();
        let id = &tracks[2].id;
        let edit = TagEdit {
            album_artist: Some("Someone Else".into()),
            track_number: Some(9),
            ..Default::default()
        };
        write_tags(&library, id, &edit).unwrap();
        let track = library.track(id).unwrap().unwrap();
        assert_eq!(
            (track.album_artist.as_str(), track.track_number),
            ("Someone Else", 9)
        );
        let edit = TagEdit {
            album_artist: Some(String::new()),
            track_number: Some(0),
            ..Default::default()
        };
        write_tags(&library, id, &edit).unwrap();
        let track = library.track(id).unwrap().unwrap();
        assert_eq!(
            (track.album_artist.as_str(), track.track_number),
            ("Needle Studio", 0)
        );
        let edit: TagEdit = serde_json::from_str(r#"{"album":"Only album"}"#).unwrap();
        assert!(edit.album_artist.is_none() && edit.track_number.is_none());
    }

    #[test]
    fn common_tags_mark_mixed_fields() {
        let (_dir, _library, tracks) = demo_library();
        let common = common_tags(&tracks);
        assert_eq!(common.count, 3);
        assert!(common.title.is_mixed());
        assert_eq!(common.artist, Common::Same("Needle Studio".into()));
        assert_eq!(
            common.album.value().map(String::as_str),
            Some("First listening · Demo recordings")
        );
        assert_eq!(common.album_artist, Common::Same("Needle Studio".into()));
        assert_eq!(common.genre, Common::Same("Ambient".into()));
        assert_eq!(common.year, Common::Same(2026));
        assert!(common.track_number.is_mixed());
        assert_eq!(
            common_tags(&tracks[..1]).title,
            Common::Same("A room with a view".into())
        );
        let empty = common_tags(&[]);
        assert_eq!(empty.count, 0);
        assert!(empty.artist.is_mixed());
        let json = serde_json::to_value(&common).unwrap();
        assert_eq!(json["title"], serde_json::json!({"state": "mixed"}));
        assert_eq!(
            json["year"],
            serde_json::json!({"state": "same", "value": 2026})
        );
    }

    #[test]
    fn backups_restore_tags_verify_audio_and_are_undoable() {
        let (_dir, library, tracks) = demo_library();
        let track = &tracks[0];
        assert!(tag_backups(&library, &track.id).unwrap().is_empty());
        let before = samples(&track.path);
        for title in ["Second title", "Third title"] {
            write_tags(
                &library,
                &track.id,
                &TagEdit {
                    title: Some(title.into()),
                    ..Default::default()
                },
            )
            .unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        write_tags(
            &library,
            &tracks[1].id,
            &TagEdit {
                title: Some("Other".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let backups = tag_backups(&library, &track.id).unwrap();
        assert_eq!(backups.len(), 2);
        assert!(backups[0].created_at >= backups[1].created_at);
        assert!(backups[0].size > 0);

        restore_tag_backup(&library, &track.id, &backups[1]).unwrap();
        let restored = library.track(&track.id).unwrap().unwrap();
        assert_eq!(restored.title, "A room with a view");
        assert_eq!(samples(&track.path), before);
        assert_eq!(library.count().unwrap(), 3);
        let after = tag_backups(&library, &track.id).unwrap();
        assert_eq!(after.len(), 3);
        restore_tag_backup(&library, &track.id, &after[0]).unwrap();
        assert_eq!(
            library.track(&track.id).unwrap().unwrap().title,
            "Third title"
        );

        let other = tag_backups(&library, &tracks[1].id).unwrap();
        assert_eq!(other.len(), 1);
        assert!(restore_tag_backup(&library, &track.id, &other[0]).is_err());
        let outside = TagBackup {
            path: Path::new(&tracks[1].path).to_path_buf(),
            created_at: 0,
            size: 0,
        };
        assert!(restore_tag_backup(&library, &track.id, &outside).is_err());

        let forged = library.directory.join("backups").join(format!(
            "{}-{}.wav",
            track.id,
            uuid::Uuid::new_v4()
        ));
        fs::copy(&tracks[2].path, &forged).unwrap();
        let forged = tag_backups(&library, &track.id)
            .unwrap()
            .into_iter()
            .find(|b| b.path == forged)
            .unwrap();
        let count = tag_backups(&library, &track.id).unwrap().len();
        let error = restore_tag_backup(&library, &track.id, &forged).unwrap_err();
        assert!(format!("{error:#}").contains("differs"), "{error:#}");
        assert_eq!(
            library.track(&track.id).unwrap().unwrap().title,
            "Third title"
        );
        assert_eq!(tag_backups(&library, &track.id).unwrap().len(), count);
        assert_eq!(samples(&track.path), before);
    }
}

/// A cover image kept beside the audio files: cover, folder, front, or album art, in any case,
/// as JPEG, PNG or WebP. A folder with exactly one image uses that image.
pub fn folder_cover(folder: &Path) -> Option<String> {
    read_folder_cover(folder).ok().flatten()
}

fn read_folder_cover(folder: &Path) -> std::io::Result<Option<String>> {
    let images: Vec<PathBuf> = fs::read_dir(folder)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                matches!(
                    e.to_ascii_lowercase().as_str(),
                    "jpg" | "jpeg" | "png" | "webp"
                )
            })
        })
        .collect();
    let rank = |p: &PathBuf| {
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        ["cover", "folder", "front", "albumart", "album"]
            .iter()
            .position(|name| {
                stem == *name
                    || stem.starts_with(&format!("{name}_"))
                    || stem.starts_with(&format!("{name} "))
                    || (*name == "albumart" && stem.starts_with("albumart"))
            })
    };
    Ok(images
        .iter()
        .filter_map(|p| rank(p).map(|r| (r, p)))
        .min_by_key(|(r, _)| *r)
        .map(|(_, p)| p.clone())
        .or_else(|| (images.len() == 1).then(|| images[0].clone()))
        .map(|p| p.to_string_lossy().into()))
}

#[cfg(test)]
mod cover_tests {
    use super::folder_cover;

    #[test]
    #[ignore = "timing probe, run on the host with --ignored --nocapture"]
    fn review_folder_cover_cache() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..1_000 {
            std::fs::write(dir.path().join(format!("{i}.flac")), []).unwrap();
        }
        for cached in [false, true] {
            let mut times = Vec::new();
            for round in 0..4 {
                let covers = super::FolderCovers::default();
                let start = std::time::Instant::now();
                for _ in 0..1_000 {
                    let art = if cached {
                        covers.get(dir.path())
                    } else {
                        folder_cover(dir.path())
                    };
                    assert!(art.is_none());
                }
                if round > 0 {
                    times.push(start.elapsed());
                }
            }
            times.sort_unstable();
            println!(
                "1,000 folder cover lookups, cached={cached}, median {:?}",
                times[1]
            );
        }
    }

    #[test]
    fn a_cached_absence_expires_with_the_import() {
        let dir = tempfile::tempdir().unwrap();
        let covers = super::FolderCovers::default();
        assert_eq!(covers.get(dir.path()), None);
        std::fs::write(dir.path().join("cover.jpg"), b"x").unwrap();
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| assert_eq!(covers.get(dir.path()), None));
            }
        });
        assert!(super::FolderCovers::default().get(dir.path()).is_some());
    }

    #[test]
    fn finds_named_and_lone_covers() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("back.jpg"), b"x").unwrap();
        std::fs::write(dir.path().join("Front.PNG"), b"x").unwrap();
        std::fs::write(dir.path().join("Cover.jpg"), b"x").unwrap();
        assert!(folder_cover(dir.path()).unwrap().ends_with("Cover.jpg"));
        let lone = tempfile::tempdir().unwrap();
        std::fs::write(lone.path().join("scan0001.webp"), b"x").unwrap();
        assert!(
            folder_cover(lone.path())
                .unwrap()
                .ends_with("scan0001.webp")
        );
        let two = tempfile::tempdir().unwrap();
        std::fs::write(two.path().join("a.jpg"), b"x").unwrap();
        std::fs::write(two.path().join("b.jpg"), b"x").unwrap();
        assert_eq!(folder_cover(two.path()), None);
    }
}
