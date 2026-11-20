//! The Apple Music developer token: one function, [`developer_token`], that the core's Apple
//! Music source calls (its `TokenProvider`) and the player page's `configure` uses.
//!
//! The token comes from Needle's token service ([`TOKEN_SERVICE`]), which answers
//! `{ "token": "…", "expires": <unix seconds> }`, or 503 when it has no key. It is kept in memory
//! only (never on disk, never in a log) and asked again when under [`RENEW_BEFORE`] is left, or
//! when Apple refused it; at most once in [`ASK_EVERY`]. A debug build may fall back to the
//! owner's test file `%USERPROFILE%\.needle-musickit\dev-token.txt`; a release build never reads
//! it.
use needle_core::apple_music::AppleMusicError;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

/// Needle's token service: the one place its address is written.
pub const TOKEN_SERVICE: &str = "https://needle.nnx.fyi/api/apple-music-token";
/// A token with less than this left is asked for again.
const RENEW_BEFORE: i64 = 30 * 60;
/// The service is asked at most once in this time.
const ASK_EVERY: Duration = Duration::from_secs(60);

/// How getting the token went, for the Apple Music row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum TokenState {
    /// Not asked yet.
    #[default]
    Unknown,
    Ready,
    /// The service has no key (503): "Apple Music is not set up in this build."
    NotSetUp,
    /// The service could not be reached.
    NoNetwork,
    /// Anything else, in plain words (for the log and the row).
    Failed(String),
}

/// What one ask of the service gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The token and when it expires (Unix seconds).
    Token(String, i64),
    NotSetUp,
    NoNetwork,
    Failed(String),
}

/// The kept token and the last ask, apart from the network and the clock so it can be tested.
#[derive(Default)]
struct Cache {
    token: Option<(String, i64)>,
    asked: Option<Instant>,
    state: TokenState,
}

impl Cache {
    fn get(
        &mut self,
        refused: bool,
        now: i64,
        clock: Instant,
        ask: impl FnOnce() -> Answer,
    ) -> Result<String, AppleMusicError> {
        if refused {
            self.token = None;
        }
        if let Some((token, expires)) = &self.token
            && expires - now > RENEW_BEFORE
        {
            return Ok(token.clone());
        }
        let may_ask = self
            .asked
            .is_none_or(|at| clock.duration_since(at) >= ASK_EVERY);
        if may_ask {
            self.asked = Some(clock);
            match ask() {
                Answer::Token(token, expires) if !token.trim().is_empty() => {
                    self.token = Some((token.trim().to_string(), expires));
                    self.state = TokenState::Ready;
                }
                Answer::Token(..) => {
                    self.state = TokenState::Failed("the service gave an empty key".into())
                }
                Answer::NotSetUp => self.state = TokenState::NotSetUp,
                Answer::NoNetwork => self.state = TokenState::NoNetwork,
                Answer::Failed(why) => self.state = TokenState::Failed(why),
            }
        }
        // A token near its end still works until it ends, while the service cannot be asked.
        match &self.token {
            Some((token, expires)) if *expires > now => Ok(token.clone()),
            _ => Err(match &self.state {
                TokenState::NoNetwork => {
                    AppleMusicError::NoNetwork("Needle's key service cannot be reached".into())
                }
                TokenState::NotSetUp => AppleMusicError::NoDeveloperToken(
                    "Apple Music is not set up in this build".into(),
                ),
                TokenState::Failed(why) => AppleMusicError::NoDeveloperToken(why.clone()),
                TokenState::Ready | TokenState::Unknown => {
                    AppleMusicError::NoDeveloperToken("asked a moment ago; try again soon".into())
                }
            }),
        }
    }
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

/// The developer token now. `refused` is true when Apple has just refused the last one. Blocks
/// on the network: call it off the UI thread.
pub fn developer_token(refused: bool) -> Result<String, AppleMusicError> {
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let cache = cache.get_or_insert_with(Cache::default);
    let got = cache.get(
        refused,
        chrono::Utc::now().timestamp(),
        Instant::now(),
        ask_service,
    );
    match got {
        Ok(token) => Ok(token),
        Err(error) => debug_fallback().ok_or(error),
    }
}

/// How the last ask went (no ask is made).
pub fn state() -> TokenState {
    CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|c| c.state.clone())
        .unwrap_or_default()
}

/// One GET to the service. The token never goes into an error or a log line.
fn ask_service() -> Answer {
    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(concat!("Needle/", env!("CARGO_PKG_VERSION")))
        .build()
    {
        Ok(client) => client,
        Err(_) => return Answer::Failed("Needle could not make a web request".into()),
    };
    // No answer at all (no connection, no name lookup, no answer in time): no network.
    let Ok(response) = client.get(TOKEN_SERVICE).send() else {
        return Answer::NoNetwork;
    };
    let status = response.status().as_u16();
    if status == 503 {
        return Answer::NotSetUp;
    }
    if status != 200 {
        return Answer::Failed(format!("the key service answered {status}"));
    }
    #[derive(serde::Deserialize)]
    struct Reply {
        token: String,
        expires: i64,
    }
    match response.json::<Reply>() {
        Ok(reply) => Answer::Token(reply.token, reply.expires),
        Err(_) => Answer::Failed("the key service's answer could not be read".into()),
    }
}

/// The owner's test file, in a debug build only.
#[cfg(debug_assertions)]
fn debug_fallback() -> Option<String> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    let file = std::path::Path::new(&home)
        .join(".needle-musickit")
        .join("dev-token.txt");
    std::fs::read_to_string(file)
        .ok()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

#[cfg(not(debug_assertions))]
fn debug_fallback() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn keeps_renews_and_waits_a_minute_between_asks() {
        let mut cache = Cache::default();
        let start = Instant::now();
        let asks = Cell::new(0);
        let ask = |answer: Answer| {
            asks.set(asks.get() + 1);
            answer
        };
        // First: asked, kept.
        let t = cache.get(false, 0, start, || ask(Answer::Token("a".into(), 6 * 3600)));
        assert_eq!(t.unwrap(), "a");
        assert_eq!(cache.state, TokenState::Ready);
        // Later, plenty left: not asked.
        let t = cache.get(false, 3600, start + Duration::from_secs(3600), || {
            ask(Answer::Token("b".into(), 0))
        });
        assert_eq!((t.unwrap().as_str(), asks.get()), ("a", 1));
        // Under 30 minutes left: asked again.
        let late = 6 * 3600 - 20 * 60;
        let at = start + Duration::from_secs(late as u64);
        let t = cache.get(false, late, at, || {
            ask(Answer::Token("c".into(), late + 6 * 3600))
        });
        assert_eq!((t.unwrap().as_str(), asks.get()), ("c", 2));
        // Refused: asked again, but not twice in one minute.
        let soon = at + Duration::from_secs(10);
        let t = cache.get(true, late + 10, soon, || ask(Answer::Token("d".into(), 0)));
        assert!(t.is_err());
        assert_eq!(asks.get(), 2);
        let after = at + Duration::from_secs(61);
        let t = cache.get(true, late + 61, after, || {
            ask(Answer::Token("e".into(), late + 7 * 3600))
        });
        assert_eq!((t.unwrap().as_str(), asks.get()), ("e", 3));
    }

    #[test]
    fn says_not_set_up_and_no_network_plainly() {
        let mut cache = Cache::default();
        let now = Instant::now();
        let error = cache.get(false, 0, now, || Answer::NotSetUp).unwrap_err();
        assert_eq!(cache.state, TokenState::NotSetUp);
        assert!(error.to_string().contains("not set up in this build"));
        let mut cache = Cache::default();
        let error = cache.get(false, 0, now, || Answer::NoNetwork).unwrap_err();
        assert_eq!(cache.state, TokenState::NoNetwork);
        assert!(matches!(error, AppleMusicError::NoNetwork(_)));
        // A token near its end is still used while the service cannot be reached.
        let mut cache = Cache::default();
        cache
            .get(false, 0, now, || Answer::Token("a".into(), 1000))
            .unwrap();
        let t = cache.get(false, 900, now + Duration::from_secs(120), || {
            Answer::NoNetwork
        });
        assert_eq!(t.unwrap(), "a");
        assert_eq!(cache.state, TokenState::NoNetwork);
    }
}
