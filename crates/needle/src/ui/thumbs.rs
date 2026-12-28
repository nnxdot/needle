//! Small copies of covers for rows and tiles. GPUI decodes and uploads an image at its full
//! size however small it is drawn, and covers can be 4000 pixels wide (a 68 MB texture), so a
//! tile draws a copy made once, in the background, and kept in `artwork/thumbs`.
//!
//! The copies are also what keeps small covers smooth: GPUI draws a picture with plain
//! bilinear filtering and no smaller versions of it, which looks smooth only when the picture
//! is at most about 1.5 times the size it is drawn, in the screen's own pixels.

use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU32, AtomicU64, Ordering},
        mpsc::{Sender, channel},
    },
};

/// The edges of the copies, in pixels, each 1.5 times the last: a cover is drawn from the
/// smallest that covers its size in the screen's pixels, so it is never shrunk more than 1.5
/// times. Larger than all of them, the original is drawn.
const EDGES: [u32; 9] = [48, 72, 108, 162, 243, 365, 548, 822, 1233];
/// A cover is drawn as it is when it is at most this much larger than the copy would be.
const CLOSE_ENOUGH: f32 = 1.5;

enum Thumb {
    /// Draw this file.
    Ready(PathBuf),
    /// Being made; draw the stand-in until then.
    Making,
    Failed(std::time::Instant),
}

type Stamp = (u64, Option<std::time::SystemTime>);
type Key = (String, u32, Stamp);
fn stamp(path: &str) -> Option<Stamp> {
    let metadata = std::fs::metadata(path).ok()?;
    Some((metadata.len(), metadata.modified().ok()))
}

type DimsCache = HashMap<(String, Stamp), Option<(u32, u32)>>;

struct Thumbs {
    folder: PathBuf,
    /// Keyed by `(path, edge)` -> `(stamp, Thumb)` so lookups and invalidations are O(1)
    /// instead of scanning the entire map with `retain` on every cover lookup.
    known: Mutex<HashMap<(String, u32), (Stamp, Thumb)>>,
    /// Cached image dimensions by `(path, stamp)` so headers are read at most once per file
    /// version instead of re-opening on every `square` or cache-miss check.
    dims: Mutex<DimsCache>,
    jobs: Mutex<Sender<(Key, PathBuf)>>,
}

static THUMBS: OnceLock<Thumbs> = OnceLock::new();
/// Counts copies made, so the window knows to draw again.
static MADE: AtomicU64 = AtomicU64::new(0);

/// Where copies are kept; call once at start.
pub fn start(folder: PathBuf) {
    let (tx, rx) = channel::<(Key, PathBuf)>();
    // Decoding a large cover is heavy, so a screenful of them takes a quarter of the cores.
    let threads = std::thread::available_parallelism()
        .map_or(1, |cores| cores.get() / 4)
        .clamp(1, 3);
    let jobs = Arc::new(Mutex::new(rx));
    for _ in 0..threads {
        let jobs = jobs.clone();
        std::thread::spawn(move || {
            loop {
                let job = jobs.lock().unwrap_or_else(|p| p.into_inner()).recv();
                let Ok((key, out)) = job else {
                    return;
                };
                make_copy(&key, out);
            }
        });
    }
    let _ = THUMBS.set(Thumbs {
        folder,
        known: Mutex::default(),
        dims: Mutex::default(),
        jobs: Mutex::new(tx),
    });
}

/// Makes one copy and tells the window that it can be drawn.
fn make_copy(key: &Key, out: PathBuf) {
    let (path, edge, version) = key;
    let made = make(path, *edge, &out);
    if let Some(thumbs) = THUMBS.get() {
        let mut known = thumbs.known.lock().unwrap_or_else(|p| p.into_inner());
        let map_key = (path.clone(), *edge);
        // A cover that cannot be read is drawn as it is (and fails there as before).
        if stamp(path).as_ref() != Some(version) {
            known.remove(&map_key);
            let _ = std::fs::remove_file(&out);
        } else if known.get(&map_key).is_some_and(|(v, _)| v == version) {
            known.insert(
                map_key,
                (
                    *version,
                    if made {
                        Thumb::Ready(out)
                    } else {
                        Thumb::Failed(std::time::Instant::now())
                    },
                ),
            );
        }
    }
    MADE.fetch_add(1, Ordering::Relaxed);
}

/// How many copies have been made so far.
pub fn made() -> u64 {
    MADE.load(Ordering::Relaxed)
}

/// The window's scale (screen pixels per point), as `f32` bits; 1 until it is set.
static SCALE: AtomicU32 = AtomicU32::new(0x3f80_0000);

/// The window's scale (screen pixels per point); set as it draws.
pub fn set_scale(scale: f32) {
    if scale.is_finite() && scale > 0. {
        SCALE.store(scale.to_bits(), Ordering::Relaxed);
    }
}

/// The file to draw for the cover at `path`, shown `size` points wide: a small copy when the
/// cover is large, or the original. `None` while the copy is being made.
pub fn for_size(path: &str, size: f32) -> Option<PathBuf> {
    copy_for(path, size, false)
}

/// A copy of the picture at `path` for a square place `size` points wide: a wide picture (a
/// music video's) is cut to its centred square, then scaled DOWN to the place (never up: a
/// picture's square smaller than the place is drawn as it is). A square cover is as
/// `for_size`. Without this a 16:9 picture became a 16:9 copy, which the square place then
/// stretched up by 1.8 times (blurry in the player bar).
pub fn for_square(path: &str, size: f32) -> Option<PathBuf> {
    copy_for(path, size, true)
}

/// The edge's mark for a square copy.
const SQUARE: u32 = 1 << 31;

/// What a cover's copy was found to be, keyed by path -> small list of `(wanted, square, at,
/// file, made)` so cache hits look up by `&str` with zero `String` allocation per frame.
type FoundEntry = (u32, bool, std::time::Instant, Option<PathBuf>, u64);
type Found = HashMap<String, Vec<FoundEntry>>;
static FOUND: Mutex<Option<Found>> = Mutex::new(None);
/// A cover replaced externally on disk shows its new copy after this (the app forgets at once
/// what it changes itself via `forget_found`).
const FOUND_FOR: std::time::Duration = std::time::Duration::from_secs(5);

fn copy_for(path: &str, size: f32, square: bool) -> Option<PathBuf> {
    // Test builds: NEEDLE_E2E_OLD_COVERS measures the way before (every lookup reads the disk).
    #[cfg(debug_assertions)]
    if std::env::var_os("NEEDLE_E2E_OLD_COVERS").is_some() {
        return find_copy(path, size, square);
    }
    let wanted = (size * f32::from_bits(SCALE.load(Ordering::Relaxed))).ceil() as u32;
    let made = MADE.load(Ordering::Relaxed);
    {
        let found = FOUND.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(entries) = found.as_ref().and_then(|f| f.get(path))
            && let Some((_, _, at, file, then)) =
                entries.iter().find(|e| e.0 == wanted && e.1 == square)
        {
            match file {
                Some(file) if at.elapsed() < FOUND_FOR => return Some(file.clone()),
                None if *then == made => return None,
                _ => {}
            }
        }
    }
    let out = find_copy(path, size, square);
    let mut found = FOUND.lock().unwrap_or_else(|p| p.into_inner());
    let found = found.get_or_insert_with(Default::default);
    if found.len() > 8000 {
        found.clear();
    }
    let entries = found.entry(path.to_string()).or_default();
    let now = std::time::Instant::now();
    if let Some(slot) = entries.iter_mut().find(|e| e.0 == wanted && e.1 == square) {
        *slot = (wanted, square, now, out.clone(), made);
    } else {
        entries.push((wanted, square, now, out.clone(), made));
    }
    out
}

/// Forget what was found for `path` (its cover changed, or a copy of it was just made).
pub fn forget_found(path: &str) {
    if let Some(found) = FOUND.lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
        found.remove(path);
    }
}

fn cached_dimensions(thumbs: &Thumbs, path: &str, version: Stamp) -> Option<(u32, u32)> {
    {
        let dims = thumbs.dims.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(found) = dims.get(&(path.to_string(), version)) {
            return *found;
        }
    }
    let measured = image::ImageReader::open(path)
        .ok()
        .and_then(|r| r.with_guessed_format().ok())
        .and_then(|r| r.into_dimensions().ok());
    let mut dims = thumbs.dims.lock().unwrap_or_else(|p| p.into_inner());
    if dims.len() > 8000 {
        dims.clear();
    }
    dims.insert((path.to_string(), version), measured);
    measured
}

fn find_copy(path: &str, size: f32, square: bool) -> Option<PathBuf> {
    let Some(thumbs) = THUMBS.get() else {
        return Some(PathBuf::from(path));
    };
    let wanted = (size * f32::from_bits(SCALE.load(Ordering::Relaxed))).ceil() as u32;
    let Some(&edge) = EDGES.iter().find(|&&e| e >= wanted) else {
        return Some(PathBuf::from(path));
    };
    let Some(version) = stamp(path) else {
        return Some(PathBuf::from(path));
    };
    // Only a picture that is not square needs its own square copy.
    let edge = if square
        && cached_dimensions(thumbs, path, version)
            .is_some_and(|(w, h)| w.abs_diff(h) as f32 > w.max(h) as f32 * 0.02)
    {
        edge | SQUARE
    } else {
        edge
    };
    let map_key = (path.to_string(), edge);
    let known = thumbs.known.lock().unwrap_or_else(|p| p.into_inner());
    match known.get(&map_key) {
        Some((v, Thumb::Ready(file))) if *v == version && file.is_file() => {
            return Some(file.clone());
        }
        Some((v, Thumb::Making)) if *v == version => return None,
        Some((v, Thumb::Failed(at))) if *v == version && at.elapsed().as_secs() < 1 => {
            return Some(PathBuf::from(path));
        }
        _ => {}
    }
    drop(known);
    // Close to the size it is drawn: the original as it is. (Reading its size reads only the
    // start of the file, once a session for each file version.) A square copy of a wide
    // picture is always made.
    let close = edge & SQUARE == 0
        && cached_dimensions(thumbs, path, version)
            .is_some_and(|(w, h)| w.max(h) as f32 <= edge as f32 * CLOSE_ENOUGH);
    let mut known = thumbs.known.lock().unwrap_or_else(|p| p.into_inner());
    if close {
        known.insert(map_key, (version, Thumb::Ready(PathBuf::from(path))));
        return Some(PathBuf::from(path));
    }
    // Named by the cover's path, size, and time, so a changed cover gets a new copy.
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hasher);
    version.hash(&mut hasher);
    let cover = format!("{:016x}", hasher.finish());
    let out = thumbs.folder.join(copy_name(&cover, edge));
    if out.is_file() {
        known.insert(map_key, (version, Thumb::Ready(out.clone())));
        return Some(out);
    }
    known.insert(map_key.clone(), (version, Thumb::Making));
    if thumbs
        .jobs
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .send(((path.to_string(), edge, version), out))
        .is_err()
    {
        known.insert(map_key, (version, Thumb::Failed(std::time::Instant::now())));
        return Some(PathBuf::from(path));
    }
    None
}

/// The name of a copy: `cover` stands for the cover's path, size, and time.
fn copy_name(cover: &str, edge: u32) -> String {
    let square = if edge & SQUARE != 0 { "s" } else { "" };
    format!("{cover}-{}{square}.jpg", edge & !SQUARE)
}

/// The smallest copy of the same cover at least twice as large, when one was made before.
fn larger_copy(edge: u32, out: &Path) -> Option<PathBuf> {
    let (cover, _) = out.file_name()?.to_str()?.rsplit_once('-')?;
    EDGES
        .iter()
        .filter(|larger| **larger >= (edge & !SQUARE) * 2)
        .map(|larger| out.with_file_name(copy_name(cover, larger | (edge & SQUARE))))
        .find(|copy| copy.is_file())
}

fn read(path: &Path) -> Option<image::RgbImage> {
    let picture = image::ImageReader::open(path).ok()?;
    let picture = picture.with_guessed_format().ok()?.decode().ok()?;
    Some(picture.into_rgb8())
}

/// Scales a picture down: a pixel of the copy is the average of the pixels it covers.
fn shrink(picture: &image::RgbImage, width: u32, height: u32) -> image::RgbImage {
    // Where a pixel of the copy starts and ends in the picture, in 1/256 pixel.
    let covers = |at: u32, count: u32, size: u32| {
        let border = |at: u32| u64::from(at) * u64::from(size) * 256 / u64::from(count);
        (border(at), border(at + 1))
    };
    let overlap = |at: u64, from: u64, to: u64| to.min((at + 1) * 256) - from.max(at * 256);
    let line = picture.width() as usize * 3;
    let mut sums = vec![0u32; line];
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 3);
    for y in 0..height {
        let (top, bottom) = covers(y, height, picture.height());
        sums.fill(0);
        for row in top / 256..bottom.div_ceil(256) {
            let share = overlap(row, top, bottom) as u32;
            let values = &picture.as_raw()[row as usize * line..][..line];
            for (sum, value) in sums.iter_mut().zip(values) {
                *sum += u32::from(*value) * share;
            }
        }
        for x in 0..width {
            let (left, right) = covers(x, width, picture.width());
            let mut pixel = [0u64; 3];
            for column in left / 256..right.div_ceil(256) {
                let share = overlap(column, left, right);
                let sums = &sums[column as usize * 3..][..3];
                for (total, sum) in pixel.iter_mut().zip(sums) {
                    *total += u64::from(*sum) * share;
                }
            }
            let area = (bottom - top) * (right - left);
            pixels.extend(pixel.map(|total| ((total + area / 2) / area) as u8));
        }
    }
    image::RgbImage::from_raw(width, height, pixels).unwrap_or_default()
}

/// Writes a copy of the cover at `path` no larger than `edge` pixels to `out`.
fn make(path: &str, edge: u32, out: &Path) -> bool {
    // A larger copy is read in a few milliseconds, and the cover itself can take fifty.
    let picture = larger_copy(edge, out)
        .and_then(|copy| read(&copy))
        .or_else(|| read(Path::new(path)));
    let Some(picture) = picture else {
        return false;
    };
    let (width, height) = picture.dimensions();
    let small = if edge & SQUARE != 0 {
        // Its centred square, scaled down to the edge (never up).
        let edge = edge & !SQUARE;
        let side = width.min(height);
        let (left, top) = ((width - side) / 2, (height - side) / 2);
        let mut square = image::imageops::crop_imm(&picture, left, top, side, side).to_image();
        if side > edge * 2 {
            square = shrink(&square, edge * 2, edge * 2);
        }
        if side > edge {
            image::imageops::resize(&square, edge, edge, image::imageops::FilterType::Lanczos3)
        } else {
            square
        }
    } else if width.max(height) > edge {
        let scaled = |side: u32| {
            let side = f64::from(side) * f64::from(edge) / f64::from(width.max(height));
            side.round().max(1.) as u32
        };
        shrink(&picture, scaled(width), scaled(height))
    } else {
        picture
    };
    let Some(folder) = out.parent() else {
        return false;
    };
    if std::fs::create_dir_all(folder).is_err() {
        return false;
    }
    // Written beside and then renamed, so a copy is never seen half written.
    let part = out.with_extension("part");
    let written = std::fs::File::create(&part).ok().is_some_and(|file| {
        image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(file), 90)
            .encode_image(&small)
            .is_ok()
    });
    let completed = written && std::fs::rename(&part, out).is_ok();
    if !completed {
        let _ = std::fs::remove_file(part);
    }
    completed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_is_the_average_of_the_pixels_it_covers() {
        // Two and a half pixels to one: the third column counts half on each side.
        let picture = image::RgbImage::from_fn(5, 5, |x, _| image::Rgb([x as u8 * 40, 7, 255]));
        let small = shrink(&picture, 2, 1);
        assert_eq!(small.dimensions(), (2, 1));
        assert_eq!(small.get_pixel(0, 0).0, [32, 7, 255]);
        assert_eq!(small.get_pixel(1, 0).0, [128, 7, 255]);
        assert_eq!(shrink(&picture, 5, 5), picture);
    }

    #[test]
    fn a_small_copy_is_made_from_a_larger_one() {
        let folder = tempfile::tempdir().unwrap();
        let file = |edge: u32| folder.path().join(copy_name("00ff", edge));
        assert_eq!(larger_copy(72, &file(72)), None);
        for edge in [108, 243, SQUARE | 162] {
            let side = edge & !SQUARE;
            image::RgbImage::new(side, side).save(file(edge)).unwrap();
        }
        // The next edge up is too close to be scaled down well.
        assert_eq!(larger_copy(72, &file(72)), Some(file(243)));
        assert_eq!(
            larger_copy(SQUARE | 72, &file(SQUARE | 72)),
            Some(file(SQUARE | 162))
        );
        assert_eq!(larger_copy(162, &file(162)), None);
        let other = folder.path().join(copy_name("00fe", 72));
        assert_eq!(larger_copy(72, &other), None);
        // The cover itself is not read then.
        for edge in [72, SQUARE | 72] {
            assert!(make("/not/here.jpg", edge, &file(edge)));
            assert_eq!(image::image_dimensions(file(edge)).unwrap(), (72, 72));
        }
        assert!(!make("/not/here.jpg", 162, &file(162)));
    }

    #[test]
    fn a_large_cover_is_drawn_from_a_small_copy_and_a_small_one_as_it_is() {
        let dir = std::env::temp_dir().join(format!("needle-thumbs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A noisy 1600 px picture: well over the size worth copying.
        let mut seed = 1u32;
        let big = image::RgbImage::from_fn(1600, 1600, |_, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            image::Rgb([(seed >> 24) as u8, (seed >> 16) as u8, (seed >> 8) as u8])
        });
        let big_path = dir.join("big.img");
        big.save_with_format(&big_path, image::ImageFormat::Png)
            .unwrap();
        let small_path = dir.join("small.img");
        image::RgbImage::new(64, 64)
            .save_with_format(&small_path, image::ImageFormat::Png)
            .unwrap();
        start(dir.join("thumbs"));
        let (big_path, small_path) = (big_path.to_string_lossy(), small_path.to_string_lossy());

        assert_eq!(
            for_size(&small_path, 100.),
            Some(PathBuf::from(small_path.as_ref()))
        );
        // Shown larger than every copy, the original is drawn.
        assert_eq!(
            for_size(&big_path, 1300.),
            Some(PathBuf::from(big_path.as_ref()))
        );
        // A tile waits for its copy, then draws it.
        assert_eq!(for_size(&big_path, 100.), None);
        let started = std::time::Instant::now();
        let copy = loop {
            if let Some(copy) = for_size(&big_path, 100.) {
                break copy;
            }
            assert!(started.elapsed().as_secs() < 20, "no copy was made");
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert!(made() >= 1);
        assert_ne!(copy, PathBuf::from(big_path.as_ref()));
        let decoded = image::open(&copy).unwrap();
        // 100 points on a screen at scale 1: the 108 pixel copy.
        assert!(decoded.width() <= 108 && decoded.height() <= 108);
        // Replacing the source at the same path must refresh during this session.
        let replacement = image::RgbImage::from_fn(1600, 1600, |_, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            image::Rgb([(seed >> 24) as u8, (seed >> 16) as u8, (seed >> 8) as u8])
        });
        replacement
            .save_with_format(big_path.as_ref(), image::ImageFormat::Png)
            .unwrap();
        std::fs::File::options()
            .write(true)
            .open(big_path.as_ref())
            .unwrap()
            .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(2))
            .unwrap();
        // What was found is kept for `FOUND_FOR`, then looked for again.
        std::thread::sleep(FOUND_FOR + std::time::Duration::from_millis(100));
        assert_ne!(for_size(&big_path, 100.), Some(copy.clone()));
        let started = std::time::Instant::now();
        let refreshed = loop {
            if let Some(file) = for_size(&big_path, 100.) {
                break file;
            }
            assert!(started.elapsed().as_secs() < 20);
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert_ne!(refreshed, copy);
        assert_ne!(
            std::fs::read(&refreshed).unwrap(),
            std::fs::read(&copy).unwrap()
        );
        let refreshed_image = image::open(&refreshed).unwrap();
        assert!(refreshed_image.width() <= 108 && refreshed_image.height() <= 108);
        // Removing the generated copy also recovers without restarting the app.
        std::fs::remove_file(&refreshed).unwrap();
        std::thread::sleep(FOUND_FOR + std::time::Duration::from_millis(100));
        assert_eq!(for_size(&big_path, 100.), None);
        let started = std::time::Instant::now();
        while for_size(&big_path, 100.).is_none() {
            assert!(started.elapsed().as_secs() < 20);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
