//! The covers of a plugin source's account songs (a playlist sync brings hundreds at once):
//! fetched a few at a time, beside everything else, never all at once. The ones an app shows
//! go first ([`want`]), and so do the songs of a playlist the listener opened or played; the
//! rest come one at a time with a short gap.
use crate::database::Library;
use std::{
    collections::{HashSet, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// A cover to fetch: the library id of its song, its link, its key (see `sources::fetch_covers`).
pub type Job = (String, String, String);

/// The gap between two covers that are not asked for.
#[cfg(not(test))]
const GAP: Duration = Duration::from_millis(1000);
#[cfg(test)]
const GAP: Duration = Duration::from_millis(5);
/// The most covers asked for that are fetched at once.
const AT_ONCE: usize = 12;

#[derive(Default)]
struct Line {
    front: VecDeque<Job>,
    back: VecDeque<Job>,
    running: bool,
    library: Option<Library>,
    told: Option<Arc<dyn Fn() + Send + Sync>>,
}

static LINE: Mutex<Option<Line>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Line) -> T) -> T {
    let mut line = LINE.lock().unwrap_or_else(|e| e.into_inner());
    f(line.get_or_insert_with(Line::default))
}

/// Fetch these covers in the line (`front`: before the others, a few at once). `told` is called
/// now and then while covers come, so lists show them.
pub fn add(library: &Library, covers: Vec<Job>, front: bool, told: Arc<dyn Fn() + Send + Sync>) {
    if covers.is_empty() {
        return;
    }
    let start = with(|line| {
        line.library = Some(library.clone());
        line.told = Some(told);
        let mut waiting: HashSet<String> = line
            .front
            .iter()
            .chain(line.back.iter())
            .map(|job| job.0.clone())
            .collect();
        for job in covers {
            if !waiting.insert(job.0.clone()) {
                continue;
            }
            if front {
                line.front.push_back(job);
            } else {
                line.back.push_back(job);
            }
        }
        !std::mem::replace(&mut line.running, true)
    });
    if start {
        std::thread::spawn(run);
    }
}

/// These songs show now: their covers go first.
pub fn want(track_ids: &[String]) {
    with(|line| {
        let (moved, kept): (VecDeque<Job>, VecDeque<Job>) = std::mem::take(&mut line.back)
            .into_iter()
            .partition(|job| track_ids.contains(&job.0));
        line.back = kept;
        line.front.extend(moved);
    });
}

/// Covers still in the line.
pub fn left() -> usize {
    with(|line| line.front.len() + line.back.len())
}

fn run() {
    let mut told_at = Instant::now();
    loop {
        let (jobs, library, told, gap) = with(|line| {
            let jobs: Vec<Job> = if line.front.is_empty() {
                line.back.pop_front().into_iter().collect()
            } else {
                let n = line.front.len().min(AT_ONCE);
                line.front.drain(..n).collect()
            };
            if jobs.is_empty() {
                line.running = false;
            }
            let gap = line.front.is_empty();
            (jobs, line.library.clone(), line.told.clone(), gap)
        });
        let Some(library) = library else {
            return;
        };
        if jobs.is_empty() {
            if let Some(told) = told {
                told();
            }
            return;
        }
        crate::sources::fetch_covers(&library, &jobs, || {});
        if told_at.elapsed() > Duration::from_secs(2)
            && let Some(told) = &told
        {
            told();
            told_at = Instant::now();
        }
        if gap {
            std::thread::sleep(GAP);
        }
    }
}
