//! The outside player: a player outside the core that plays a song Needle's own engine cannot
//! (copy protection). The app brings it and registers it by name ([`register`]); the core
//! drives it (`load`, `play`, `pause`, `seek`, `set_volume`, `stop`) and keeps everything else
//! its own: the queue, next and previous, repeat and shuffle, the position the apps read, the
//! sleep timer, plays, history, scrobbles and the lock-screen data. The app tells the core what
//! its player does with [`event`].
//!
//! Each song also says what it can do ([`Abilities`]): the apps read only that, and grey out
//! what rests for one song. Nothing here names a service: a source says which player plays its
//! songs ([`set_source_player`]), and a player's name for the listener comes from
//! [`set_player_name`].
use crate::model::{Settings, Track};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, LazyLock, Mutex, RwLock},
};

/// What the app's outside player is asked to do. Every call comes from the core's playback
/// thread and must return at once (post the work to the player's own thread).
pub trait OutsidePlayer: Send + Sync {
    /// Stop what was there and ready this song, from `start_at` seconds. Then tell the core
    /// `Loading`, and `Paused` (ready) or `Failed`.
    fn load(&self, request: LoadRequest);
    /// Play the loaded song (it may still be loading: play once it is ready).
    fn play(&self);
    fn pause(&self);
    fn seek(&self, seconds: f64);
    /// 0 to 1: the listener's volume, with the sleep timer's fade and even loudness in it.
    fn set_volume(&self, volume: f32);
    /// The speed (1 is normal), when [`PlayerCan::rate`] says it can.
    fn set_rate(&self, _rate: f32) {}
    /// Stop, forget the song, and go quiet: no more events for it.
    fn stop(&self);
    /// What this player can do.
    fn can(&self) -> PlayerCan;
}

/// What an outside player can do, as it says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerCan {
    /// It can jump to a place in the song.
    pub seek: bool,
    /// It reports its time several times a second, exactly enough for an A-B loop and the
    /// lyrics timing editor.
    pub exact_time: bool,
    /// It can change the speed.
    pub rate: bool,
    /// It can change the pitch.
    pub pitch: bool,
    /// It can set its own volume. Without it, Needle sends no volume for its songs: the apps
    /// grey Needle's volume slider and the system's volume is the one; the soft change between
    /// engines and the careful "even loudness" level are left out for its songs.
    pub volume: bool,
}

/// One song for an outside player.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoadRequest {
    /// The song's id for the player.
    pub id: String,
    /// What kind of id it is ("song", or another kind the player knows, such as
    /// "library-song"). An outside stream's id may be written `<kind>:<id>`.
    pub kind: String,
    pub start_at: f64,
}

impl LoadRequest {
    /// Read an outside stream's id: `<kind>:<id>`, or a plain id (a "song").
    pub fn new(stream_id: &str, start_at: f64) -> Self {
        let (kind, id) = match stream_id.split_once(':') {
            Some((kind, id))
                if !kind.is_empty()
                    && !id.is_empty()
                    && kind.chars().all(|c| c.is_ascii_lowercase() || c == '-') =>
            {
                (kind.to_string(), id.to_string())
            }
            _ => ("song".to_string(), stream_id.to_string()),
        };
        Self {
            id,
            kind,
            start_at: start_at.max(0.),
        }
    }
}

/// Why an outside song could not play.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    NotSignedIn,
    NoPlan,
    NotInCatalogue,
    ProtectionFailed,
    Network,
    /// The service did not accept Needle's key.
    TokenRefused,
    /// No player for this song on this system (none registered).
    NoPlayer,
    /// Anything else, with the player's own plain sentence when it gave one.
    Unknown(Option<String>),
}

impl Reason {
    /// The reason for an error code an outside player gives (see the player page's protocol).
    /// A code it does not know is `Unknown`.
    pub fn from_code(code: &str, plain: Option<String>) -> Self {
        match code {
            "not-signed-in" => Self::NotSignedIn,
            "no-plan" => Self::NoPlan,
            "not-in-catalogue" => Self::NotInCatalogue,
            "protection-failed" => Self::ProtectionFailed,
            "network" => Self::Network,
            "token-refused" => Self::TokenRefused,
            "no-player" => Self::NoPlayer,
            _ => Self::Unknown(plain.filter(|p| !p.trim().is_empty())),
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::NotSignedIn => "not-signed-in",
            Self::NoPlan => "no-plan",
            Self::NotInCatalogue => "not-in-catalogue",
            Self::ProtectionFailed => "protection-failed",
            Self::Network => "network",
            Self::TokenRefused => "token-refused",
            Self::NoPlayer => "no-player",
            Self::Unknown(_) => "unknown",
        }
    }

    /// One plain sentence for the listener; `name` is what the player is called ("… Music").
    pub fn plain(&self, name: &str) -> String {
        match self {
            Self::NotSignedIn => format!("Sign in to {name} to play this song."),
            Self::NoPlan => format!("This {name} account has no plan that plays full songs."),
            Self::NotInCatalogue => {
                format!("This song is not in the {name} catalogue for this country.")
            }
            Self::ProtectionFailed => {
                format!("The copy protection for {name} did not work on this device.")
            }
            Self::Network => format!("{name} cannot be reached. Check the network."),
            Self::TokenRefused => format!("{name} did not accept Needle's key."),
            Self::NoPlayer => format!("{name} is not on this system."),
            Self::Unknown(Some(plain)) => plain.clone(),
            Self::Unknown(None) => format!("{name} could not play this song."),
        }
    }
}

/// What an outside player's song is doing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", content = "reason", rename_all = "snake_case")]
pub enum PlayerState {
    Loading,
    Playing,
    /// Paused, or loaded and ready to play.
    Paused,
    /// The song is over.
    Ended,
    Failed(Reason),
}

impl PlayerState {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Loading => "loading",
            Self::Playing => "playing",
            Self::Paused => "paused",
            Self::Ended => "ended",
            Self::Failed(_) => "failed",
        }
    }
}

/// What the app's player tells the core.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The state of the loaded song. `id` is the id it was loaded with (an event for another
    /// song, one loaded before, is left out); `None` when the player does not say.
    State {
        id: Option<String>,
        state: PlayerState,
    },
    /// Where the song is, and how long it is (0 while unknown).
    Time { position: f64, duration: f64 },
}

/// A registered player and what it told the core, not read yet.
pub struct Slot {
    pub player: Arc<dyn OutsidePlayer>,
    events: Mutex<VecDeque<Event>>,
}

impl Slot {
    /// The events since the last look, oldest first.
    pub fn take_events(&self) -> Vec<Event> {
        self.events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect()
    }
}

/// The most events kept for a player nobody reads (old ones go first).
const MAX_EVENTS: usize = 1024;

static PLAYERS: LazyLock<RwLock<HashMap<String, Arc<Slot>>>> = LazyLock::new(Default::default);
static NAMES: LazyLock<RwLock<HashMap<String, String>>> = LazyLock::new(Default::default);

/// A source whose songs all play in an outside player: the player's name, and how a song's id
/// on the source becomes the player's id (without asking the source, so the song can start at
/// once).
type DirectId = dyn Fn(&str) -> Option<String> + Send + Sync;
type SourcePlayers = HashMap<String, (String, Arc<DirectId>)>;
static SOURCE_PLAYERS: LazyLock<RwLock<SourcePlayers>> = LazyLock::new(Default::default);
/// Songs found to play in an outside player when their source was asked, by library id.
static SEEN: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

/// The app's outside player for `name` (such as the player a built-in source names). A player
/// registered again replaces the old one; a song playing in the old one starts again in the new
/// one from where it was.
pub fn register(name: &str, player: Arc<dyn OutsidePlayer>) {
    let slot = Arc::new(Slot {
        player,
        events: Mutex::new(VecDeque::new()),
    });
    PLAYERS
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .insert(name.to_string(), slot);
}

/// The app has no player for `name` any more: its songs are skipped, as on a system without one.
pub fn unregister(name: &str) {
    PLAYERS
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .remove(name);
}

/// The registered player for `name`.
pub fn slot(name: &str) -> Option<Arc<Slot>> {
    PLAYERS
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(name)
        .cloned()
}

/// Whether a player is registered for `name`.
pub fn has_player(name: &str) -> bool {
    slot(name).is_some()
}

/// What the app's player for `name` did. Any thread may call it; the core reads it on its own.
pub fn event(name: &str, event: Event) {
    let Some(slot) = slot(name) else {
        return;
    };
    let mut events = slot.events.lock().unwrap_or_else(|e| e.into_inner());
    if events.len() >= MAX_EVENTS {
        events.pop_front();
    }
    events.push_back(event);
}

/// What a player is called for the listener (the source that brings it says).
pub fn set_player_name(player: &str, name: &str) {
    NAMES
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .insert(player.to_string(), name.to_string());
}

/// What a player is called for the listener: its name, or the name of the source with the same
/// id, or the plain words "The outside player".
pub fn player_name(player: &str) -> String {
    if let Some(name) = NAMES.read().unwrap_or_else(|e| e.into_inner()).get(player) {
        return name.clone();
    }
    crate::catalogue::source_name(player).unwrap_or_else(|| "The outside player".into())
}

/// Every song of `source` plays in the outside player `player`; `id` turns a song's id on the
/// source into the player's (see [`LoadRequest::new`]).
pub fn set_source_player(
    source: &str,
    player: &str,
    id: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
) {
    SOURCE_PLAYERS
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .insert(source.to_string(), (player.to_string(), Arc::new(id)));
}

/// Remember that this song plays in `player` (its source said so when asked).
pub fn remember(track_id: &str, player: &str) {
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if seen.len() > 10_000 {
        seen.clear();
    }
    seen.insert(track_id.to_string(), player.to_string());
}

/// The outside stream of a song whose source plays all its songs in an outside player, worked
/// out without asking the source.
pub fn direct(track: &Track) -> Option<crate::sources::OutsideStream> {
    let (source, id) = track.source()?;
    let (player, to_id) = SOURCE_PLAYERS
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(source)
        .cloned()?;
    Some(crate::sources::OutsideStream {
        player,
        id: to_id(&id)?,
    })
}

/// How a song plays.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "player", rename_all = "snake_case")]
pub enum StreamKind {
    /// A file on this device.
    File,
    /// Needle's own engine plays a link (a music server, a catalogue source's link).
    Link,
    /// An outside player plays it.
    Outside(String),
}

/// How `track` plays, as far as the core knows without asking its source: a source's songs are
/// links until the source says otherwise (once a song of it was asked for).
pub fn kind_of(track: &Track) -> StreamKind {
    if !track.is_streamed() {
        return StreamKind::File;
    }
    if let Some(stream) = direct(track) {
        return StreamKind::Outside(stream.player);
    }
    if let Some(player) = SEEN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&track.id)
    {
        return StreamKind::Outside(player.clone());
    }
    StreamKind::Link
}

/// What a song can do now. A tool that cannot work for one song rests for that song and comes
/// back by itself with the next song that can use it; a setting never changes because of a song.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Abilities {
    /// The equalizer and the sound effects.
    pub eq_and_effects: bool,
    pub crossfade: bool,
    pub gapless: bool,
    pub speed: bool,
    pub pitch: bool,
    /// Playing from separated stems.
    pub stems: bool,
    /// The visualizer drawn from the sound itself (the drawn one always works).
    pub real_visualizer: bool,
    pub ab_loop: bool,
    /// Needle's speaker groups, casting, exclusive and USB output.
    pub needle_speakers: bool,
    /// "Save to my music".
    pub save: bool,
    /// "Keep on this device".
    pub keep: bool,
    pub lyrics_timing_editor: bool,
    /// Needle's own volume works for the song (false: the system's volume is the one).
    pub needle_volume: bool,
    /// The item has a picture this app shows (a music video, in an app that shows pictures):
    /// the player offers its "Video" look. Without it the sound plays as a song's.
    pub video: bool,
}

/// What `track` can do (see [`Abilities`]).
pub fn abilities(track: &Track) -> Abilities {
    abilities_for(track, &kind_of(track))
}

/// What a song of this kind can do.
pub fn abilities_for(track: &Track, kind: &StreamKind) -> Abilities {
    match kind {
        StreamKind::File => Abilities {
            eq_and_effects: true,
            crossfade: true,
            gapless: true,
            speed: true,
            pitch: true,
            stems: true,
            real_visualizer: true,
            ab_loop: true,
            needle_speakers: true,
            // A file is on the device already.
            save: false,
            keep: false,
            lyrics_timing_editor: true,
            needle_volume: true,
            video: false,
        },
        StreamKind::Link => {
            let may_keep = !crate::sources::is_stream_only(track);
            Abilities {
                eq_and_effects: true,
                crossfade: true,
                gapless: true,
                speed: true,
                pitch: true,
                // Stems are made from a file on the device.
                stems: false,
                real_visualizer: true,
                ab_loop: true,
                needle_speakers: true,
                save: may_keep,
                keep: may_keep,
                lyrics_timing_editor: true,
                needle_volume: true,
                video: crate::video::shows_picture(track),
            }
        }
        StreamKind::Outside(player) => {
            let can = slot(player).map(|s| s.player.can()).unwrap_or_default();
            player_abilities(can)
        }
    }
}

pub(crate) fn player_abilities(can: PlayerCan) -> Abilities {
    Abilities {
        speed: can.rate,
        pitch: can.pitch,
        ab_loop: can.seek && can.exact_time,
        lyrics_timing_editor: can.seek && can.exact_time,
        needle_volume: can.volume,
        ..Abilities::default()
    }
}

/// The level an outside song plays at with "Even out loudness" on when its source gives no
/// loudness: a careful one, so it is never much louder than the song before it (most music
/// today is mastered far above the level ReplayGain brings songs to).
pub const CAREFUL_LEVEL_DB: f64 = -8.0;

/// The gain for an outside song: none with "Even out loudness" off; else the loudness its
/// source gave (kept as the song's ReplayGain), or [`CAREFUL_LEVEL_DB`].
pub fn loudness_gain(track: &Track, settings: &Settings) -> f64 {
    if !settings.replay_gain {
        return 1.0;
    }
    if track.replay_gain.is_some() || track.album_replay_gain.is_some() {
        return crate::audio::replay_gain_factor(track, settings);
    }
    10f64.powf(CAREFUL_LEVEL_DB / 20.)
}

/// The longest soft change between two engines, in seconds (part of the crossfade's place).
pub const SOFT_CHANGE_MAX: f64 = 2.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn track(path: &str) -> Track {
        Track {
            id: format!("id-{path}"),
            path: path.into(),
            title: "t".into(),
            duration: 100.,
            ..Default::default()
        }
    }

    struct Quiet(PlayerCan);
    impl OutsidePlayer for Quiet {
        fn load(&self, _: LoadRequest) {}
        fn play(&self) {}
        fn pause(&self) {}
        fn seek(&self, _: f64) {}
        fn set_volume(&self, _: f32) {}
        fn stop(&self) {}
        fn can(&self) -> PlayerCan {
            self.0
        }
    }

    #[test]
    fn load_requests_read_the_kind() {
        assert_eq!(
            LoadRequest::new("library-song:i.abc", 3.),
            LoadRequest {
                id: "i.abc".into(),
                kind: "library-song".into(),
                start_at: 3.
            }
        );
        assert_eq!(LoadRequest::new("123", -1.).kind, "song");
        assert_eq!(LoadRequest::new("123", -1.).start_at, 0.);
        // Not a kind: the whole text is the id.
        assert_eq!(LoadRequest::new("A:b", 0.).id, "A:b");
        assert_eq!(LoadRequest::new(":b", 0.).id, ":b");
    }

    #[test]
    fn reasons_have_codes_and_plain_words() {
        for code in [
            "not-signed-in",
            "no-plan",
            "not-in-catalogue",
            "protection-failed",
            "network",
            "token-refused",
            "no-player",
        ] {
            let reason = Reason::from_code(code, None);
            assert_eq!(reason.code(), code);
            assert!(reason.plain("Some Music").contains("Some Music"), "{code}");
        }
        assert_eq!(
            Reason::from_code("never-heard", Some("Too many devices.".into())).plain("X"),
            "Too many devices."
        );
        assert_eq!(
            Reason::NoPlayer.plain("Some Music"),
            "Some Music is not on this system."
        );
    }

    #[test]
    fn abilities_by_kind_and_player() {
        let file = abilities(&track("/music/a.flac"));
        assert!(file.eq_and_effects && file.crossfade && file.stems && file.needle_speakers);
        assert!(!file.save && !file.keep);
        assert!(file.needle_volume);
        let link = abilities(&track("source://outside-test-link/1"));
        assert!(link.eq_and_effects && link.gapless && !link.stems && link.save);
        crate::sources::set_stream_only("outside-test-only", true);
        let only = abilities(&track("source://outside-test-only/1"));
        assert!(!only.save && !only.keep && only.crossfade);

        set_source_player("outside-test-src", "outside-test-player", |id| {
            Some(format!("song:{id}"))
        });
        let song = track("source://outside-test-src/42");
        assert_eq!(
            kind_of(&song),
            StreamKind::Outside("outside-test-player".into())
        );
        assert_eq!(direct(&song).unwrap().id, "song:42");
        // No player on this system: nothing of Needle's tools.
        assert_eq!(abilities(&song), Abilities::default());
        register(
            "outside-test-player",
            Arc::new(Quiet(PlayerCan {
                seek: true,
                exact_time: true,
                rate: true,
                pitch: false,
                volume: true,
            })),
        );
        let outside = abilities(&song);
        assert!(outside.speed && !outside.pitch && outside.ab_loop);
        assert!(outside.needle_volume, "the player says it sets its volume");
        assert!(!outside.eq_and_effects && !outside.crossfade && !outside.gapless);
        assert!(!outside.stems && !outside.real_visualizer && !outside.needle_speakers);
        assert!(!outside.save && !outside.keep);
        unregister("outside-test-player");

        // A plugin's song found to be outside when it was asked.
        let seen = track("source://outside-test-seen/9");
        assert_eq!(kind_of(&seen), StreamKind::Link);
        remember(&seen.id, "outside-test-other");
        assert_eq!(
            kind_of(&seen),
            StreamKind::Outside("outside-test-other".into())
        );
    }

    #[test]
    fn even_loudness_for_outside_songs() {
        let mut settings = Settings {
            replay_gain: false,
            ..Default::default()
        };
        let plain = track("source://x/1");
        assert_eq!(loudness_gain(&plain, &settings), 1.0);
        settings.replay_gain = true;
        let careful = loudness_gain(&plain, &settings);
        assert!((careful - 10f64.powf(-8. / 20.)).abs() < 1e-9);
        let given = Track {
            replay_gain: Some(-3.),
            ..plain
        };
        assert!((loudness_gain(&given, &settings) - 10f64.powf(-3. / 20.)).abs() < 1e-9);
    }

    #[test]
    fn events_wait_for_the_core() {
        register("outside-test-events", Arc::new(Quiet(PlayerCan::default())));
        event(
            "outside-test-events",
            Event::Time {
                position: 1.,
                duration: 2.,
            },
        );
        // Nobody registered: dropped.
        event(
            "outside-test-nobody",
            Event::Time {
                position: 1.,
                duration: 2.,
            },
        );
        let slot = slot("outside-test-events").unwrap();
        assert_eq!(slot.take_events().len(), 1);
        assert!(slot.take_events().is_empty());
        for i in 0..MAX_EVENTS + 10 {
            event(
                "outside-test-events",
                Event::Time {
                    position: i as f64,
                    duration: 0.,
                },
            );
        }
        let events = slot.take_events();
        assert_eq!(events.len(), MAX_EVENTS);
        assert_eq!(
            events[0],
            Event::Time {
                position: 10.,
                duration: 0.
            }
        );
        unregister("outside-test-events");
        assert!(!has_player("outside-test-events"));
    }
}
