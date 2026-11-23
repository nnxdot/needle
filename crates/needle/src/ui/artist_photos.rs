//! Artists' photos for the Artists page, read from the disk only, on a thread of its own.
//!
//! The artists on screen are looked up first, then the rest of the page, then (slowly, last)
//! the artists whose folders were not looked in lately. Answers come in small groups, so the
//! first photos show at once and not after the last of hundreds of artists.

use std::{
    collections::{HashSet, VecDeque},
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

/// What the thread is asked to do.
#[derive(Default)]
struct Queue {
    /// On screen now.
    urgent: VecDeque<String>,
    /// The rest of the page.
    later: VecDeque<String>,
    /// Their folders still to be looked in.
    folders: VecDeque<String>,
    /// Every name in one of the queues or being looked up.
    queued: HashSet<String>,
    stop: bool,
}

/// One photo per artist: `None` when none is kept.
pub type Answers = Vec<(String, Option<String>)>;

/// The most answers sent together, and the longest an answer waits for others.
const GROUP: usize = 24;
const WAIT: Duration = Duration::from_millis(40);

pub struct PhotoLoader {
    shared: Arc<(Mutex<Queue>, Condvar)>,
}

impl PhotoLoader {
    /// `fast` reads what is kept (the photo, and whether the folders are still to be looked
    /// in); `slow` looks in the folders too; `send` takes each group of answers.
    pub fn start(
        fast: impl Fn(&str) -> (Option<String>, bool) + Send + 'static,
        slow: impl Fn(&str) -> Option<String> + Send + 'static,
        send: impl Fn(Answers) + Send + 'static,
    ) -> Self {
        let shared: Arc<(Mutex<Queue>, Condvar)> = Arc::default();
        let worker = shared.clone();
        let _ = std::thread::Builder::new()
            .name("artist-photos".into())
            .spawn(move || run(&worker, fast, slow, send));
        Self { shared }
    }

    /// Artists on screen: looked up before any other.
    pub fn now(&self, names: impl IntoIterator<Item = String>) {
        let (queue, wake) = &*self.shared;
        let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
        for name in names {
            if queue.queued.insert(name.clone()) {
                queue.urgent.push_back(name);
            } else if let Some(at) = queue.later.iter().position(|n| *n == name) {
                queue.later.remove(at);
                queue.urgent.push_back(name);
            }
        }
        wake.notify_one();
    }

    /// Every artist of the page, after those on screen.
    pub fn later(&self, names: impl IntoIterator<Item = String>) {
        let (queue, wake) = &*self.shared;
        let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
        for name in names {
            if queue.queued.insert(name.clone()) {
                queue.later.push_back(name);
            }
        }
        wake.notify_one();
    }
}

impl Drop for PhotoLoader {
    fn drop(&mut self) {
        let (queue, wake) = &*self.shared;
        queue.lock().unwrap_or_else(|e| e.into_inner()).stop = true;
        wake.notify_one();
    }
}

fn run(
    shared: &(Mutex<Queue>, Condvar),
    fast: impl Fn(&str) -> (Option<String>, bool),
    slow: impl Fn(&str) -> Option<String>,
    send: impl Fn(Answers),
) {
    let (queue, wake) = shared;
    let mut answers: Answers = vec![];
    let mut first = Instant::now();
    loop {
        let (name, urgent, folders) = {
            let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if queue.stop {
                    return;
                }
                if !queue.urgent.is_empty() || !queue.later.is_empty() || !queue.folders.is_empty()
                {
                    break;
                }
                queue = wake.wait(queue).unwrap_or_else(|e| e.into_inner());
            }
            if let Some(name) = queue.urgent.pop_front() {
                (name, true, false)
            } else if let Some(name) = queue.later.pop_front() {
                (name, false, false)
            } else {
                (queue.folders.pop_front().unwrap_or_default(), false, true)
            }
        };
        if answers.is_empty() {
            first = Instant::now();
        }
        let path = if folders {
            slow(&name)
        } else {
            let (path, folder_unknown) = fast(&name);
            if folder_unknown {
                let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
                queue.folders.push_back(name.clone());
                queue.queued.insert(name.clone());
            }
            path
        };
        let (done, urgent_left) = {
            let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
            if !queue.folders.contains(&name) {
                queue.queued.remove(&name);
            }
            (
                queue.urgent.is_empty() && queue.later.is_empty() && queue.folders.is_empty(),
                !queue.urgent.is_empty(),
            )
        };
        answers.push((name, path));
        // The last of those on screen goes at once; the others in groups.
        if done
            || (urgent && !urgent_left)
            || folders
            || answers.len() >= GROUP
            || first.elapsed() >= WAIT
        {
            send(std::mem::take(&mut answers));
        }
    }
}

/// Puts the answers into the known photos: a photo found replaces any other, and "none kept"
/// never removes one that is known (the artist's page may have just fetched it).
pub fn take_answers(
    known: &mut std::collections::HashMap<String, Option<String>>,
    asked: &mut std::collections::HashMap<String, bool>,
    answers: Answers,
) {
    for (name, path) in answers {
        asked.remove(&name);
        match path {
            Some(path) => {
                known.insert(name, Some(path));
            }
            None => {
                known.entry(name).or_insert(None);
            }
        }
    }
}

/// A photo this many pixels on its short side is sharp in every round artist picture (the
/// Artists grid's tile at a display scale up to 2).
const SHARP: u32 = 480;
/// The most a square cut of a wide picture keeps (the tiles' copies are made from it).
const CUT: u32 = 1024;

/// The picture for an artist's round tiles, from what is kept (nothing is downloaded): the
/// listener's own photo; else the listener's own wide picture, cut square; else the kept
/// photo when it is sharp; else the kept wide picture (the one their page shows) cut square
/// when it is larger than the photo; else the photo as it is. A wide picture is cut square
/// round the middle of its upper part, where faces are, and scaled down, never up.
/// Also whether the artist's folders were not looked in lately.
pub fn tile_photo(library: &needle_core::database::Library, name: &str) -> (Option<String>, bool) {
    use needle_core::media::pictures::{self, ArtistPicture};
    let text = |p: std::path::PathBuf| Some(p.to_string_lossy().into_owned());
    if let Some(own) = pictures::own_picture(library, name, ArtistPicture::Photo) {
        return (text(own), false);
    }
    let saved = pictures::saved_photo(library, name);
    if let Some(own) = pictures::own_picture(library, name, ArtistPicture::Banner)
        && let Some(cut) = square_cut(library, &own)
    {
        return (text(cut), saved.folder_unknown);
    }
    let short = |path: &std::path::Path| {
        image::ImageReader::open(path)
            .ok()
            .and_then(|r| r.with_guessed_format().ok())
            .and_then(|r| r.into_dimensions().ok())
            .map(|(w, h)| w.min(h))
    };
    let Some(photo) = saved.path else {
        return (None, saved.folder_unknown);
    };
    let photo_side = short(&photo).unwrap_or(0);
    if photo_side >= SHARP {
        return (text(photo), saved.folder_unknown);
    }
    // A small photo: the wide picture their page shows, when one is kept and larger.
    let wide = needle_core::media::artist_banner(library, name, false)
        .ok()
        .flatten()
        .filter(|w| short(w).is_some_and(|side| side > photo_side + photo_side / 4));
    match wide.and_then(|w| square_cut(library, &w)) {
        Some(cut) => (text(cut), saved.folder_unknown),
        None => (text(photo), saved.folder_unknown),
    }
}

/// A square cut of `path` (made once and kept, named by the picture and its time): the
/// middle of a wide picture's upper part, or the upper middle of a tall one, at most `CUT`
/// pixels across.
fn square_cut(
    library: &needle_core::database::Library,
    path: &std::path::Path,
) -> Option<std::path::PathBuf> {
    use std::hash::{Hash, Hasher};
    let stamp = std::fs::metadata(path).and_then(|m| m.modified()).ok()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hasher);
    stamp.hash(&mut hasher);
    let dir = library.directory.join("artwork").join("artist-tiles");
    let out = dir.join(format!("{:016x}.jpg", hasher.finish()));
    if out.is_file() {
        return Some(out);
    }
    let picture = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let (w, h) = (picture.width(), picture.height());
    let side = w.min(h);
    let (x, y) = if w >= h {
        ((w - side) / 2, 0)
    } else {
        (0, ((h - side) as f32 * 0.15) as u32)
    };
    let cut = picture.crop_imm(x, y, side, side);
    let cut = if side > CUT {
        cut.resize_exact(CUT, CUT, image::imageops::FilterType::Lanczos3)
    } else {
        cut
    };
    std::fs::create_dir_all(&dir).ok()?;
    let file = std::fs::File::create(&out).ok()?;
    let mut writer = std::io::BufWriter::new(file);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, 90)
        .encode_image(&cut.to_rgb8())
        .ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::{Answers, PhotoLoader, take_answers};
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex, mpsc::channel},
        time::Duration,
    };

    fn collect(rx: &std::sync::mpsc::Receiver<Answers>, count: usize) -> Answers {
        let mut all = vec![];
        while all.len() < count {
            all.extend(rx.recv_timeout(Duration::from_secs(5)).expect("answers"));
        }
        all
    }

    #[test]
    fn on_screen_first_then_the_rest_then_the_folders() {
        let gate = Arc::new(Mutex::new(()));
        let held = gate.lock().unwrap();
        let (tx, rx) = channel();
        let order = Arc::new(Mutex::new(vec![]));
        let loader = {
            let (gate, order, slow_order) = (gate.clone(), order.clone(), order.clone());
            PhotoLoader::start(
                move |name| {
                    drop(gate.lock().unwrap());
                    order.lock().unwrap().push(name.to_string());
                    // Every third artist's folders were not looked in lately.
                    let n: usize = name[1..].parse().unwrap();
                    (Some(format!("{name}.img")), n.is_multiple_of(3))
                },
                move |name| {
                    slow_order.lock().unwrap().push(format!("folders {name}"));
                    Some(format!("{name}/artist.jpg"))
                },
                move |answers| {
                    let _ = tx.send(answers);
                },
            )
        };
        loader.later((0..100).map(|n| format!("a{n}")));
        loader.now(["a90".to_string(), "a91".to_string(), "a500".to_string()]);
        drop(held);
        let answers = collect(&rx, 100 + 1 + 34);
        let order = order.lock().unwrap().clone();
        // The thread may have taken the first of the rest before it was asked for those on
        // screen; the three come before all the others.
        let at = |name: &str| order.iter().position(|n| n == name).unwrap();
        assert!(
            at("a90") <= 1 && at("a91") <= 2 && at("a500") <= 3,
            "{order:?}"
        );
        // Each artist once, the folders after every quick look.
        let quick = order.iter().filter(|n| !n.starts_with("folders")).count();
        assert_eq!(quick, 101);
        assert!(order[..quick].iter().all(|n| !n.starts_with("folders")));
        assert_eq!(order.len(), 101 + 34);
        // A folder picture replaces the kept one.
        let mut known = HashMap::new();
        take_answers(&mut known, &mut HashMap::new(), answers);
        assert_eq!(known["a3"].as_deref(), Some("a3/artist.jpg"));
        assert_eq!(known["a4"].as_deref(), Some("a4.img"));
        assert_eq!(known.len(), 101);
    }

    #[test]
    fn none_kept_never_removes_a_known_photo() {
        let mut known = HashMap::from([("A".to_string(), Some("a.jpg".to_string()))]);
        let mut asked = HashMap::from([("A".to_string(), true), ("B".to_string(), false)]);
        take_answers(
            &mut known,
            &mut asked,
            vec![("A".into(), None), ("B".into(), None)],
        );
        assert_eq!(known["A"].as_deref(), Some("a.jpg"));
        assert_eq!(known["B"], None);
        assert!(asked.is_empty());
    }
}
