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
