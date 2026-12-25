//! Short-lived fallback for browsing a plugin catalogue. Ask live first. Keep only the
//! parsed page, never arbitrary plugin JSON, links for playback, or a copy of the query.
//! In particular a fallback must not reapply "liked" or "subscribed" from an older reply.
use super::{PluginCatalogue, SignIn};
use anyhow::Result;
use serde::Serialize;
use serde_json::Value;
use std::{
    any::Any,
    collections::VecDeque,
    io::Write,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

const KEEP: Duration = Duration::from_secs(10 * 60);
const COUNT: usize = 48;
// Charge each parsed page by its JSON size, including all repeated tags and playlist rows.
const BYTES: usize = 4 << 20;
const PAGE_BYTES: usize = 1 << 20;

#[derive(PartialEq, Eq, Clone, Copy)]
struct Key {
    source: blake3::Hash,
    request: blake3::Hash,
}

struct Page {
    key: Key,
    at: Instant,
    size: usize,
    // Keep the typed value. PlaylistRow's discriminator and a video's own kind both
    // serialize as "kind", so the bridge JSON cannot round-trip a mixed playlist.
    data: Arc<dyn Any + Send + Sync>,
}

#[derive(Default)]
struct Pages {
    entries: VecDeque<Page>,
    // An invalidation during a live call must also prevent a late insert.
    revision: u64,
}

static PAGES: LazyLock<Mutex<Pages>> = LazyLock::new(Default::default);

fn pages() -> std::sync::MutexGuard<'static, Pages> {
    PAGES.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn forget_pages(source: &str) {
    let source = blake3::hash(source.as_bytes());
    let mut pages = pages();
    pages.revision = pages.revision.wrapping_add(1);
    pages.entries.retain(|p| p.key.source != source);
}

impl Pages {
    fn expire(&mut self) {
        self.entries.retain(|p| p.at.elapsed() < KEEP);
    }

    fn get(&mut self, key: Key) -> Option<Arc<dyn Any + Send + Sync>> {
        self.expire();
        self.entries
            .iter()
            .find(|p| p.key == key)
            .map(|p| p.data.clone())
    }

    fn replace(&mut self, key: Key, revision: u64, page: Option<Page>) {
        if self.revision != revision {
            return;
        }
        self.expire();
        self.entries.retain(|p| p.key != key);
        let Some(page) = page else { return };
        let mut size = self.entries.iter().map(|p| p.size).sum::<usize>() + page.size;
        while self.entries.len() >= COUNT || size > BYTES {
            let Some(old) = self.entries.pop_front() else {
                return;
            };
            size -= old.size;
        }
        self.entries.push_back(page);
    }
}

// Stop serializing as soon as a page exceeds the per-answer limit, even if the source
// returned many shelves, long descriptions or a large mark repeated on every item.
#[derive(Default)]
struct Bounded(usize);

impl Write for Bounded {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > PAGE_BYTES - self.0 {
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        self.0 += bytes.len();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn snapshot<T: Serialize + Clone + Send + Sync + 'static>(key: Key, page: &T) -> Option<Page> {
    let mut size = Bounded::default();
    serde_json::to_writer(&mut size, page).ok()?;
    Some(Page {
        key,
        at: Instant::now(),
        size: size.0,
        data: Arc::new(page.clone()),
    })
}

// The plugin thread passes failures as text. Recognise the transport errors from
// sources::http_error, plugin_net and the host timeout. A global offline flag alone could
// hide a sign-in failure, a refusal or a plugin error from an unrelated source.
fn transient(message: &str) -> bool {
    let line = message
        .lines()
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let plain = line.trim().trim_end_matches('.');
    let plain = plain.strip_prefix("error: ").unwrap_or(plain);
    matches!(
        plain,
        "offline" | "network unavailable" | "no connection" | "network timeout"
    ) || line.contains("could not connect to ")
        || line.contains("did not answer in time")
        || (line.contains("the connection to ") && line.contains(" failed"))
        || line.split_once("answered ").is_some_and(|(_, status)| {
            matches!(
                status.split_whitespace().next(),
                Some("408" | "500" | "502" | "503" | "504")
            )
        })
}

impl PluginCatalogue {
    fn page_scope(&self) -> Option<blake3::Hash> {
        // Other sign-in mechanisms do not publish account changes here.
        if !matches!(self.info.sign_in, SignIn::None | SignIn::WebPage) {
            return None;
        }
        let plugin = self
            .host
            .plugins()
            .into_iter()
            .find(|p| p.enabled && p.catalogue.as_ref() == Some(&self.info))?;
        let account = crate::web_sign_in::account(&self.info.id);
        let mut hash = blake3::Hasher::new();
        hash.update(self.host.folder().as_os_str().as_encoded_bytes());
        serde_json::to_writer(
            &mut hash,
            &(
                &self.info,
                plugin.manifest.version,
                account.site,
                account.signed_in,
                account.changes,
            ),
        )
        .ok()?;
        Some(hash.finalize())
    }

    pub(super) fn page<T: Serialize + Clone + Send + Sync + 'static>(
        &self,
        function: &'static str,
        can: bool,
        args: Vec<Value>,
        parse: impl FnOnce(&Value) -> Result<T>,
    ) -> Result<T> {
        let revision = pages().revision;
        let Some(scope) = can.then(|| self.page_scope()).flatten() else {
            return parse(&self.ask(function, can, args)?);
        };
        let mut hash = blake3::Hasher::new();
        hash.update(scope.as_bytes());
        serde_json::to_writer(&mut hash, &(function, &args))?;
        let key = Key {
            source: blake3::hash(self.info.id.as_bytes()),
            request: hash.finalize(),
        };
        // Neither the plugin call nor parsing, measuring or copying holds the lock.
        let answer = self.ask(function, can, args);
        if self.page_scope() != Some(scope) {
            return parse(&answer?);
        }
        match answer {
            Ok(value) => {
                let page = parse(&value);
                let data = page.as_ref().ok().and_then(|p| snapshot(key, p));
                pages().replace(key, revision, data);
                page
            }
            Err(error) => {
                if let Some(own) = crate::sources::source_error(&error)
                    && own.retry_after.is_none()
                {
                    if transient(&own.message) {
                        let saved = pages().get(key);
                        if let Some(data) = saved
                            && let Some(page) = data.downcast_ref::<T>()
                            && self.page_scope() == Some(scope)
                        {
                            return Ok(page.clone());
                        }
                    } else {
                        // A refusal must not be undone by a later outage.
                        pages().replace(key, revision, None);
                    }
                }
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: usize) -> Key {
        Key {
            source: blake3::hash(b"test"),
            request: blake3::hash(&n.to_le_bytes()),
        }
    }

    #[test]
    fn fallback_expires_from_success_and_respects_both_limits() {
        let mut pages = Pages::default();
        for n in 0..=COUNT {
            pages.replace(key(n), 0, snapshot(key(n), &n));
        }
        assert_eq!(pages.entries.len(), COUNT);
        assert!(pages.get(key(0)).is_none());
        let old = pages.entries.front_mut().unwrap();
        old.at -= KEEP;
        assert!(pages.get(key(1)).is_none());
        assert!(pages.get(key(2)).is_some());
        pages.revision += 1;
        pages.replace(key(0), 0, snapshot(key(0), &42));
        assert!(
            pages.get(key(0)).is_none(),
            "an invalidated call returned late"
        );
        assert!(snapshot(key(0), &"x".repeat(PAGE_BYTES)).is_none());
        let large = "y".repeat(PAGE_BYTES - 2);
        for n in 0..=BYTES / PAGE_BYTES {
            pages.replace(key(n), 1, snapshot(key(n), &large));
        }
        assert_eq!(pages.entries.len(), BYTES / PAGE_BYTES);
        assert!(pages.get(key(0)).is_none());
    }

    #[test]
    fn only_transport_failures_and_temporary_gateway_errors_qualify() {
        for message in [
            "Error: Offline",
            "The server answered 500 Internal Server Error",
            "Could not connect to localhost",
            "The music source did not answer in time",
            "Error: The connection to localhost failed",
            "The server answered 502",
        ] {
            assert!(transient(message));
        }
        for message in [
            "Sign in again.",
            "The server answered 401",
            "Forbidden",
            "The server answered 429",
            "Song removed",
            "Could not parse the response",
        ] {
            assert!(!transient(message));
        }
    }
}
