//! The covers of a plugin source's account songs (a playlist sync brings hundreds at once):
//! fetched a few at a time, beside everything else, never all at once. The ones an app shows
//! go first ([`want`]), and so do the songs of a playlist the listener opened or played; the
//! rest come one at a time with a short gap.
use crate::database::Library;
use std::{
    collections::{HashMap, HashSet, VecDeque},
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
    front: VecDeque<Arc<str>>,
    back: VecDeque<Arc<str>>,
    by_cover: HashMap<Arc<str>, Vec<Job>>,
    by_track: HashMap<String, Arc<str>>,
    running: bool,
    library: Option<Library>,
    told: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Line {
    fn enqueue(&mut self, covers: Vec<Job>, front: bool) {
        let mut promote = HashSet::new();
        for job in covers {
            if let Some(key) = self.by_track.get(&job.0) {
                if front {
                    promote.insert(key.clone());
                }
                continue;
            }
            let key = if let Some((key, _)) = self.by_cover.get_key_value(job.2.as_str()) {
                if front {
                    promote.insert(key.clone());
                }
                key.clone()
            } else {
                let key: Arc<str> = job.2.as_str().into();
                if front {
                    self.front.push_back(key.clone());
                } else {
                    self.back.push_back(key.clone());
                }
                key
            };
            self.by_track.insert(job.0.clone(), key.clone());
            self.by_cover.entry(key).or_default().push(job);
        }
        self.promote(promote);
    }

    fn promote(&mut self, visible: HashSet<Arc<str>>) {
        if visible.is_empty() {
            return;
        }
        self.back.retain(|key| {
            if visible.contains(key) {
                self.front.push_back(key.clone());
                false
            } else {
                true
            }
        });
    }

    fn take(&mut self) -> Vec<Job> {
        let mut jobs = vec![];
        let (queue, count) = if self.front.is_empty() {
            (&mut self.back, 1)
        } else {
            (&mut self.front, AT_ONCE)
        };
        for key in queue.drain(..count.min(queue.len())) {
            if let Some(group) = self.by_cover.remove(&key) {
                for job in &group {
                    self.by_track.remove(&job.0);
                }
                jobs.extend(group);
            }
        }
        jobs
    }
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
        line.enqueue(covers, front);
        !std::mem::replace(&mut line.running, true)
    });
    if start {
        std::thread::spawn(run);
    }
}

/// These songs show now: their covers go first.
pub fn want(track_ids: &[String]) {
    with(|line| {
        let visible = track_ids
            .iter()
            .filter_map(|id| line.by_track.get(id).cloned())
            .collect();
        line.promote(visible);
    });
}

/// Covers still in the line.
pub fn left() -> usize {
    with(|line| line.by_track.len())
}

fn run() {
    let mut told_at = Instant::now();
    loop {
        let (jobs, library, told, gap) = with(|line| {
            let jobs = line.take();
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

#[cfg(test)]
mod tests {
    use super::*;

    fn job(id: &str, key: &str) -> Job {
        (id.to_owned(), format!("link/{id}"), key.to_owned())
    }

    #[test]
    fn promote_whole_cover_groups_without_merging_sources() {
        let mut line = Line::default();
        let a = job("a", "source1\0album");
        let b = job("b", "source2\0album");
        let c = job("c", "source2\0album");
        let d = job("d", "source1\0album");
        line.enqueue(vec![a.clone(), b.clone(), c.clone(), d.clone()], false);
        line.enqueue(vec![b.clone()], true);
        assert_eq!(line.by_track.len(), 4);
        assert_eq!(line.take(), [b, c]);
        assert_eq!(line.take(), [a, d]);
        assert!(line.take().is_empty());
        assert!(line.by_track.is_empty());
    }

    #[test]
    fn pace_one_background_cover_and_limit_distinct_visible_covers() {
        let mut line = Line::default();
        let jobs = (0..AT_ONCE + 3)
            .map(|id| job(&id.to_string(), &id.to_string()))
            .collect();
        line.enqueue(jobs, false);
        assert_eq!(line.take().len(), 1);
        line.promote(line.by_track.values().cloned().collect());
        assert_eq!(line.take().len(), AT_ONCE);
        assert_eq!(line.take().len(), 2);
    }
}
