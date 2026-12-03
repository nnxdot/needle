//! The messages of `assets/apple-music-player/PROTOCOL.md`, as Rust types.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A secret string (the developer token or the Music User Token).
/// `Debug` and `Display` never show it.
#[derive(Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub fn new(s: impl Into<String>) -> Self {
        Self(s.into())
    }

    /// The secret itself. Store it in the system's credential store; never log it.
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Secret({} bytes)", self.0.len())
    }
}

/// What to give the page once, before anything else.
#[derive(Clone, Debug, Default)]
pub struct Configure {
    pub developer_token: Secret,
    /// The Music User Token from an earlier sign-in, if the caller kept one.
    pub user_token: Option<Secret>,
    /// A storefront (country) id such as `us`, if known.
    pub storefront: Option<String>,
    pub app_name: String,
    pub app_build: String,
}

/// Which kind of id [`load`](crate::Player::load) gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SongKind {
    /// An Apple Music catalogue song id (digits).
    Song,
    /// A song in the listener's own Apple Music library (`i.` ids).
    LibrarySong,
}

/// Host to page. Serialized as `{"type": "...", ...fields}`. Public so that a host on another
/// system can write the same messages.
#[derive(Clone, Debug, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Command {
    Configure {
        developer_token: Secret,
        #[serde(skip_serializing_if = "Option::is_none")]
        user_token: Option<Secret>,
        #[serde(skip_serializing_if = "Option::is_none")]
        storefront: Option<String>,
        app_name: String,
        app_build: String,
    },
    Authorize,
    Unauthorize,
    Load {
        id: String,
        kind: SongKind,
        #[serde(skip_serializing_if = "Option::is_none")]
        start_at: Option<f64>,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        allow_preview: bool,
    },
    Play,
    Pause,
    Seek {
        seconds: f64,
    },
    Volume {
        value: f64,
    },
    Stop,
}

impl From<Configure> for Command {
    fn from(c: Configure) -> Self {
        Command::Configure {
            developer_token: c.developer_token,
            user_token: c.user_token.filter(|t| !t.is_empty()),
            storefront: c.storefront.filter(|s| !s.is_empty()),
            app_name: c.app_name,
            app_build: c.app_build,
        }
    }
}

/// The player's state for the loaded song.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayState {
    Loading,
    Playing,
    Paused,
    Ended,
    Failed,
}

/// Why something failed. The listener sees the `plain` sentence that comes with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ErrorCode {
    NotSignedIn,
    NoPlan,
    NotInCatalogue,
    ProtectionFailed,
    Network,
    TokenRefused,
    #[serde(other)]
    Unknown,
}

/// What the player tells the caller. Most are the page's messages; the ones marked
/// "host" come from the web view itself.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Event {
    /// Host: the page finished loading. Commands sent before this wait and go now.
    /// If it comes again, the page was loaded again and needs `configure` again.
    #[serde(skip)]
    PageLoaded,
    /// Apple's script is loaded and configured.
    Ready {
        authorized: bool,
        #[serde(default)]
        storefront: String,
        /// The copy protection MusicKit chose, such as `com.widevine.alpha`. Empty if none.
        #[serde(default)]
        key_system: String,
        #[serde(default)]
        music_kit_version: String,
        /// The volume in force on the media element that makes the sound (0 to 1), when one
        /// exists.
        #[serde(default)]
        volume: Option<f64>,
        /// True when that is the volume asked for; false when the engine kept another one.
        #[serde(default)]
        volume_applied: Option<bool>,
    },
    /// The listener is signed in. The caller keeps `user_token`.
    Authorized {
        user_token: Secret,
        #[serde(default)]
        storefront: String,
    },
    SignedOut,
    State {
        state: PlayState,
        id: String,
        #[serde(default)]
        reason: Option<ErrorCode>,
        /// Only with `playing`: true when Apple plays a 30-second preview.
        #[serde(default)]
        preview: Option<bool>,
        /// Only with `playing`, when known: the copy protection in use.
        #[serde(default)]
        key_system: Option<String>,
        /// The volume in force on the media element that makes the sound (0 to 1), when one
        /// exists.
        #[serde(default)]
        volume: Option<f64>,
        /// True when that is the volume asked for; false when the engine kept another one.
        #[serde(default)]
        volume_applied: Option<bool>,
    },
    /// About 4 a second while playing. Seconds.
    Time {
        position: f64,
        duration: f64,
        /// The volume in force on the media element that makes the sound (0 to 1), when one
        /// exists.
        #[serde(default)]
        volume: Option<f64>,
        /// True when that is the volume asked for; false when the engine kept another one.
        #[serde(default)]
        volume_applied: Option<bool>,
    },
    Error {
        code: ErrorCode,
        plain: String,
        /// Apple's own reason name (such as `MEDIA_LICENSE`), for logs. Never shown.
        #[serde(default)]
        detail: Option<String>,
    },
    /// Host: Apple's sign-in window opened (`true`) or closed (`false`).
    #[serde(skip)]
    SignInWindow(bool),
    /// Host: the web view itself failed. One plain line for a log.
    #[serde(skip)]
    HostError(String),
}

impl Event {
    /// Reads one message from the page. `None` for anything that is not in the protocol.
    pub fn from_page(json: &str) -> Option<Event> {
        serde_json::from_str(json).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_match_the_protocol() {
        let c = Command::from(Configure {
            developer_token: Secret::new("dev"),
            user_token: None,
            storefront: Some("us".into()),
            app_name: "Needle".into(),
            app_build: "1".into(),
        });
        assert_eq!(
            serde_json::to_string(&c).unwrap(),
            r#"{"type":"configure","developerToken":"dev","storefront":"us","appName":"Needle","appBuild":"1"}"#
        );
        let l = Command::Load {
            id: "1".into(),
            kind: SongKind::LibrarySong,
            start_at: Some(3.0),
            allow_preview: false,
        };
        assert_eq!(
            serde_json::to_string(&l).unwrap(),
            r#"{"type":"load","id":"1","kind":"library-song","startAt":3.0}"#
        );
        assert_eq!(
            serde_json::to_string(&Command::Seek { seconds: 60.0 }).unwrap(),
            r#"{"type":"seek","seconds":60.0}"#
        );
        assert_eq!(
            serde_json::to_string(&Command::Stop).unwrap(),
            r#"{"type":"stop"}"#
        );
    }

    #[test]
    fn page_messages_parse() {
        assert_eq!(
            Event::from_page(
                r#"{"type":"state","state":"failed","id":"5","reason":"not-signed-in"}"#
            ),
            Some(Event::State {
                state: PlayState::Failed,
                id: "5".into(),
                reason: Some(ErrorCode::NotSignedIn),
                preview: None,
                key_system: None,
                volume: None,
                volume_applied: None,
            })
        );
        assert_eq!(
            Event::from_page(r#"{"type":"error","code":"something-new","plain":"x"}"#),
            Some(Event::Error {
                code: ErrorCode::Unknown,
                plain: "x".into(),
                detail: None
            })
        );
        assert_eq!(
            Event::from_page(r#"{"type":"signedOut"}"#),
            Some(Event::SignedOut)
        );
        assert_eq!(
            Event::from_page(r#"{"type":"time","position":1.5,"duration":30}"#),
            Some(Event::Time {
                position: 1.5,
                duration: 30.0,
                volume: None,
                volume_applied: None,
            })
        );
        assert_eq!(
            Event::from_page(
                r#"{"type":"time","position":2,"duration":30,"volume":0.5,"volumeApplied":true}"#
            ),
            Some(Event::Time {
                position: 2.0,
                duration: 30.0,
                volume: Some(0.5),
                volume_applied: Some(true),
            })
        );
        assert_eq!(
            serde_json::to_string(&Command::Volume { value: 0.5 }).unwrap(),
            r#"{"type":"volume","value":0.5}"#
        );
        assert_eq!(Event::from_page(r#"{"type":"nope"}"#), None);
        let Some(Event::Authorized { user_token, .. }) =
            Event::from_page(r#"{"type":"authorized","userToken":"abc","storefront":"us"}"#)
        else {
            panic!("authorized")
        };
        assert_eq!(format!("{user_token:?}"), "Secret(3 bytes)");
    }
}
