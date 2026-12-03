//! The outside player and Apple Music, for the apps (Kotlin and Swift through UniFFI; the Mac
//! too, and its JSON in `mac_outside.rs`).
//!
//! An app that can play a source's songs Needle's engine cannot (Apple Music: the player page
//! in a web view, or MusicKit on the iPhone) registers its player with
//! [`Needle::register_outside_player`]. The core then calls it from its playback thread (post
//! the work to the player's own thread and return at once) and the app tells the core what the
//! player does with [`Needle::outside_player_state`] and [`Needle::outside_player_time`].
//!
//! Each song says what it can do ([`SongAbilities`]): with the playing song
//! ([`Needle::playing_abilities`], and `Playback.current.abilities`), and with each song up
//! next ([`Needle::up_next_abilities`], and the songs of `up_next`). The apps grey out what a
//! song cannot do and read nothing else about where it is from.
use crate::{Needle, NeedleError, Result};
use needle_core::{
    apple_music::{AppleMusicError, source as am},
    catalogue::{self, Change},
    outside as core,
};
use std::sync::Arc;

fn failed(error: impl std::fmt::Display) -> NeedleError {
    NeedleError::Failed(error.to_string())
}

/// An app's outside player. Every call comes from Needle's playback thread: hand the work to
/// the player's own thread (the web view's, MusicKit's) and return at once.
#[uniffi::export(with_foreign)]
pub trait OutsidePlayerHost: Send + Sync {
    /// Stop what was there and ready this song from `start_at` seconds. `kind` is "song" (a
    /// catalogue id) or "library-song" (an id of the listener's library, "i.…"): for the player
    /// page, send `{type: "load", id, kind, startAt}`. Then tell Needle `loading`, and `paused`
    /// (ready) or `failed`.
    fn load(&self, id: String, kind: String, start_at: f64);
    /// Play the loaded song (once it is ready, when it still loads).
    fn play(&self);
    fn pause(&self);
    fn seek(&self, seconds: f64);
    /// 0 to 1. Needle's volume, the sleep timer's fade and even loudness are in it.
    fn set_volume(&self, volume: f32);
    /// The speed (1 is normal); only called when `can().rate`.
    fn set_rate(&self, rate: f32);
    /// Stop, forget the song, and send nothing more for it.
    fn stop(&self);
    /// What the player can do.
    fn can(&self) -> OutsideCan;
}

/// What an outside player can do.
#[derive(Clone, Copy, Debug, Default, uniffi::Record)]
pub struct OutsideCan {
    /// It can jump to a place in the song.
    pub seek: bool,
    /// It reports its time several times a second (the A-B loop and the lyrics timing editor
    /// need it).
    pub exact_time: bool,
    pub rate: bool,
    pub pitch: bool,
    /// It can set its own volume (the iPhone's MusicKit player cannot: say false; the web
    /// player page: what its `volumeApplied` says). False: no volume is sent for its songs.
    #[uniffi(default = true)]
    pub volume: bool,
}

struct Host(Arc<dyn OutsidePlayerHost>);

impl core::OutsidePlayer for Host {
    fn load(&self, request: core::LoadRequest) {
        self.0.load(request.id, request.kind, request.start_at);
    }
    fn play(&self) {
        self.0.play();
    }
    fn pause(&self) {
        self.0.pause();
    }
    fn seek(&self, seconds: f64) {
        self.0.seek(seconds);
    }
    fn set_volume(&self, volume: f32) {
        self.0.set_volume(volume);
    }
    fn set_rate(&self, rate: f32) {
        self.0.set_rate(rate);
    }
    fn stop(&self) {
        self.0.stop();
    }
    fn can(&self) -> core::PlayerCan {
        let can = self.0.can();
        core::PlayerCan {
            seek: can.seek,
            exact_time: can.exact_time,
            rate: can.rate,
            pitch: can.pitch,
            volume: can.volume,
        }
    }
}

/// What a song can do now. A tool that is false rests for this song only: grey it, with one
/// quiet line when it is opened ("Not for … songs. It comes back with the next song that can
/// use it."); it works again by itself with the next song that can use it. Never change a
/// setting because of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct SongAbilities {
    /// The equalizer and the sound effects.
    pub eq_and_effects: bool,
    pub crossfade: bool,
    pub gapless: bool,
    pub speed: bool,
    pub pitch: bool,
    pub stems: bool,
    /// The visualizer drawn from the sound (false: draw the drawn one).
    pub real_visualizer: bool,
    pub ab_loop: bool,
    /// Needle's speaker groups, casting, exclusive and USB output.
    pub needle_speakers: bool,
    /// "Save to my music".
    pub save: bool,
    /// "Keep on this device".
    pub keep: bool,
    pub lyrics_timing_editor: bool,
    /// Needle's own volume slider works for the song. False: grey it and use the system's
    /// volume.
    #[uniffi(default = true)]
    pub needle_volume: bool,
    /// The item has a picture this app shows (a music video): offer the "Video" look.
    #[uniffi(default = false)]
    pub video: bool,
}

impl From<core::Abilities> for SongAbilities {
    fn from(a: core::Abilities) -> Self {
        Self {
            eq_and_effects: a.eq_and_effects,
            crossfade: a.crossfade,
            gapless: a.gapless,
            speed: a.speed,
            pitch: a.pitch,
            stems: a.stems,
            real_visualizer: a.real_visualizer,
            ab_loop: a.ab_loop,
            needle_speakers: a.needle_speakers,
            save: a.save,
            keep: a.keep,
            lyrics_timing_editor: a.lyrics_timing_editor,
            needle_volume: a.needle_volume,
            video: a.video,
        }
    }
}

/// The playing song is in an outside player.
#[derive(Clone, Debug, uniffi::Record)]
pub struct OutsideNow {
    /// The player's name, as registered ("apple-music").
    pub player: String,
    /// What the listener calls it ("Apple Music").
    pub name: String,
    /// "loading", "playing", "paused", "ended" or "failed".
    pub state: String,
    /// With "failed": the reason's code ("not-signed-in", "no-plan", "not-in-catalogue",
    /// "protection-failed", "network", "token-refused", "no-player", "unknown").
    pub reason: Option<String>,
    /// With "failed": the reason in plain words (also in `Playback.error`).
    pub plain: Option<String>,
}

impl From<needle_core::audio::OutsideNow> for OutsideNow {
    fn from(now: needle_core::audio::OutsideNow) -> Self {
        let (reason, plain) = match &now.state {
            core::PlayerState::Failed(reason) => {
                (Some(reason.code().into()), Some(reason.plain(&now.name)))
            }
            _ => (None, None),
        };
        Self {
            state: now.state.name().into(),
            player: now.player,
            name: now.name,
            reason,
            plain,
        }
    }
}

/// Gives Apple Music's developer token: the app's own way (Needle's token service, or a token
/// put into the release). Needle asks it from a thread of its own, and keeps the token until
/// Apple refuses it.
#[uniffi::export(with_foreign)]
pub trait AppleMusicTokens: Send + Sync {
    /// The developer token, or none when there is none to give. `refused` is true when Apple
    /// has just refused the last one: do not give a kept one again.
    fn developer_token(&self, refused: bool) -> Option<String>;
}

/// Apple Music's sign-in and library.
#[derive(Clone, Debug, Default, uniffi::Record)]
pub struct AppleMusicStatus {
    /// The app has started Apple Music ([`Needle::apple_music_start`]).
    pub started: bool,
    pub signed_in: bool,
    /// The country of the catalogue ("us").
    pub storefront: String,
    /// Library songs in Needle.
    pub songs: u32,
    /// When the library was last synced (Unix seconds).
    pub last_sync: Option<i64>,
    pub syncing: bool,
    /// The last sync's problem, in plain words.
    pub error: Option<String>,
    /// This app registered a player for Apple Music's songs. False (Linux, or not set up):
    /// say "Apple Music is not on this system" in one line.
    pub has_player: bool,
    /// The name of the mark the app draws for Apple Music (its own copy of Apple's mark).
    pub mark: String,
}

#[uniffi::export]
impl Needle {
    /// The app's player for songs of `name` (Apple Music's is "apple-music"). Registering
    /// again (its page loaded again) replaces it; a song playing goes on in the new one from
    /// where it was.
    pub fn register_outside_player(&self, name: String, player: Arc<dyn OutsidePlayerHost>) {
        core::register(&name, Arc::new(Host(player)));
    }

    /// The app has no player for `name` any more: its songs are skipped with one plain line.
    pub fn unregister_outside_player(&self, name: String) {
        core::unregister(&name);
    }

    /// What the player did: `state` is "loading", "playing", "paused", "ended" or "failed";
    /// `id` is the id it was loaded with (events for another song are left out); with
    /// "failed", `reason` is the player's error code and `plain` its sentence (used for an
    /// unknown code). Any thread.
    pub fn outside_player_state(
        &self,
        name: String,
        id: Option<String>,
        state: String,
        reason: Option<String>,
        plain: Option<String>,
    ) {
        let state = match state.as_str() {
            "loading" => core::PlayerState::Loading,
            "playing" => core::PlayerState::Playing,
            "paused" => core::PlayerState::Paused,
            "ended" => core::PlayerState::Ended,
            _ => core::PlayerState::Failed(core::Reason::from_code(
                reason.as_deref().unwrap_or("unknown"),
                plain,
            )),
        };
        core::event(&name, core::Event::State { id, state });
    }

    /// Where the player's song is, in seconds, and how long it is (0 while unknown): about 4
    /// times a second while it plays. Any thread.
    pub fn outside_player_time(&self, name: String, position: f64, duration: f64) {
        core::event(&name, core::Event::Time { position, duration });
    }

    /// The playing song is in an outside player: which, and what it does.
    pub fn outside_now(&self) -> Option<OutsideNow> {
        self.player.state().outside.map(Into::into)
    }

    /// What the playing song can do (all false with nothing playing).
    pub fn playing_abilities(&self) -> SongAbilities {
        self.player.state().abilities.into()
    }

    /// What each song up next can do, from `offset`, at most `limit`.
    pub fn up_next_abilities(&self, offset: u32, limit: u32) -> Vec<SongAbilities> {
        self.player
            .state()
            .queue
            .iter()
            .skip(offset as usize)
            .take(limit as usize)
            .map(|q| core::abilities(&q.track).into())
            .collect()
    }

    /// What these library songs can do (a missing id gives all false).
    pub fn song_abilities(&self, ids: Vec<String>) -> Vec<SongAbilities> {
        let tracks = self.library.tracks_by_ids(&ids).unwrap_or_default();
        ids.iter()
            .map(|id| {
                tracks
                    .iter()
                    .find(|t| t.id == *id)
                    .map(|t| core::abilities(t).into())
                    .unwrap_or_default()
            })
            .collect()
    }

    /// Start Apple Music with the app's token provider: its source in Search and Library, its
    /// songs for the app's player ("apple-music"), the kept sign-in, and a sync of the library
    /// when the last one is over 30 minutes old. Call once at start, on a system that can
    /// play it.
    pub fn apple_music_start(&self, tokens: Arc<dyn AppleMusicTokens>) {
        let provider = move |refused: bool| {
            tokens
                .developer_token(refused)
                .ok_or_else(|| AppleMusicError::NoDeveloperToken("the app gave none".into()))
        };
        // Its notices (a sync's notes, lists to read again) join the plugins' (`take_notices`).
        let state = self.plugin_state.clone();
        am::set_notifier(move |notice| {
            let notice = match notice {
                am::Notice::Message(text) => crate::plugins::Notice::Message { text },
                am::Notice::LibraryChanged => crate::plugins::Notice::LibraryChanged,
            };
            state
                .notices
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(notice);
        });
        am::start(&self.library, provider);
    }

    /// The app's Apple Music sign-in finished (the player page's `authorized`, or MusicKit's):
    /// Needle keeps the Music User Token in the system's store, and syncs the library.
    /// `storefront` is the country the sign-in gave, when it gave one.
    pub fn apple_music_sign_in(
        &self,
        user_token: String,
        storefront: Option<String>,
    ) -> Result<()> {
        let source = am::current().ok_or_else(|| failed("Apple Music is not started"))?;
        Ok(source.sign_in(&user_token, storefront.as_deref())?)
    }

    /// Sign out of Apple Music: the token goes, and its library songs are marked missing.
    /// (Sign out of the player too: the page's `unauthorize`.)
    pub fn apple_music_sign_out(&self) -> Result<()> {
        let source = am::current().ok_or_else(|| failed("Apple Music is not started"))?;
        Ok(source.sign_out()?)
    }

    /// The kept Music User Token, for the player page's `configure` only. Never log it.
    pub fn apple_music_user_token(&self) -> Option<String> {
        am::kept_user_token()
    }

    pub fn apple_music_status(&self) -> AppleMusicStatus {
        let Some(source) = am::current() else {
            return AppleMusicStatus {
                has_player: core::has_player(am::PLAYER),
                mark: am::MARK_PLACEHOLDER.into(),
                ..Default::default()
            };
        };
        let status = source.status();
        AppleMusicStatus {
            started: true,
            signed_in: status.signed_in,
            storefront: status.storefront,
            songs: status.songs as u32,
            last_sync: status.last_sync,
            syncing: status.syncing,
            error: status.error,
            has_player: status.has_player,
            mark: am::MARK_PLACEHOLDER.into(),
        }
    }

    /// "Update now": sync the Apple Music library (in the background).
    pub fn apple_music_update_now(&self) {
        if let Some(source) = am::current() {
            source.sync_soon();
        }
    }

    /// Whether the source refuses a change to the listener's music on the service: its plain
    /// line ("… Do this in Apple Music."), or none when it can. `change` is
    /// "remove_from_library", "delete_playlist", "rename_playlist", "remove_from_playlist",
    /// "reorder_playlist" or "remove_favourite". Ask before offering the change.
    pub fn catalogue_refusal(&self, source: String, change: String) -> Option<String> {
        let change = Change::from_name(&change)?;
        catalogue::refusal(&self.plugins, &source, change)
    }

    /// The same for a library song (by its id): its source's refusal, if any.
    pub fn song_refusal(&self, id: String, change: String) -> Option<String> {
        let change = Change::from_name(&change)?;
        let track = self.library.track(&id).ok().flatten()?;
        catalogue::refusal_for(&track, change)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::Mutex,
        time::{Duration, Instant},
    };

    /// What an app's player is told, as the app would get it.
    #[derive(Default)]
    struct AppPlayer {
        calls: Mutex<Vec<String>>,
    }
    impl OutsidePlayerHost for AppPlayer {
        fn load(&self, id: String, kind: String, start_at: f64) {
            self.calls
                .lock()
                .unwrap()
                .push(format!("load {kind} {id} {start_at}"));
        }
        fn play(&self) {
            self.calls.lock().unwrap().push("play".into());
        }
        fn pause(&self) {
            self.calls.lock().unwrap().push("pause".into());
        }
        fn seek(&self, seconds: f64) {
            self.calls.lock().unwrap().push(format!("seek {seconds}"));
        }
        fn set_volume(&self, _: f32) {}
        fn set_rate(&self, _: f32) {}
        fn stop(&self) {
            self.calls.lock().unwrap().push("stop".into());
        }
        fn can(&self) -> OutsideCan {
            OutsideCan {
                seek: true,
                exact_time: true,
                rate: false,
                pitch: false,
                volume: true,
            }
        }
    }

    fn wait(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "timed out: {what}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn an_apps_outside_player_through_the_bridge() {
        let dir = tempfile::tempdir().unwrap();
        let needle = Needle::new(dir.path().to_string_lossy().into()).unwrap();
        let (source, name) = ("bridge-test-source", "bridge-test-player");
        core::set_source_player(source, name, |id| Some(format!("library-song:{id}")));
        core::set_player_name(name, "Pretend Music");
        let player = Arc::new(AppPlayer::default());
        needle.register_outside_player(name.into(), player.clone());
        let track = |id: &str| needle_core::model::Track {
            id: id.into(),
            path: needle_core::sources::path_for(source, id),
            title: id.into(),
            duration: 100.,
            ..Default::default()
        };
        needle.library.upsert(&track("i.one")).unwrap();
        needle.library.upsert(&track("i.two")).unwrap();
        needle
            .play(vec!["i.one".into(), "i.two".into()], 0)
            .unwrap();
        wait("loaded", || {
            player
                .calls
                .lock()
                .unwrap()
                .contains(&"load library-song i.one 0".to_string())
        });
        needle.outside_player_state(
            name.into(),
            Some("i.one".into()),
            "playing".into(),
            None,
            None,
        );
        needle.outside_player_time(name.into(), 12., 100.);
        wait("playing", || {
            needle
                .outside_now()
                .is_some_and(|now| now.state == "playing")
        });
        let playback = needle.playback();
        assert!((playback.position - 12.).abs() < 1.5);
        let now = playback.outside.unwrap();
        assert_eq!(now.name, "Pretend Music");
        let abilities = playback.current.unwrap().abilities.unwrap();
        assert!(!abilities.eq_and_effects && abilities.ab_loop && !abilities.speed);
        assert_eq!(needle.playing_abilities(), abilities);
        assert_eq!(needle.up_next_abilities(0, 10), vec![abilities]);
        assert_eq!(needle.up_next()[0].abilities, Some(abilities));
        assert_eq!(
            needle.song_abilities(vec!["i.two".into(), "nothing".into()])[1],
            SongAbilities::default()
        );
        // A failure says why, in the app's code and in plain words.
        needle.outside_player_state(
            name.into(),
            Some("i.one".into()),
            "failed".into(),
            Some("no-plan".into()),
            None,
        );
        wait("failed", || {
            needle
                .outside_now()
                .is_some_and(|now| now.state == "failed")
        });
        let now = needle.outside_now().unwrap();
        assert_eq!(now.reason.as_deref(), Some("no-plan"));
        assert_eq!(
            now.plain.as_deref(),
            Some("This Pretend Music account has no plan that plays full songs.")
        );
        // After the short wait, the next song loads.
        wait("next", || {
            player
                .calls
                .lock()
                .unwrap()
                .contains(&"load library-song i.two 0".to_string())
        });
        needle.unregister_outside_player(name.into());
        assert!(
            !needle.apple_music_status().started
                || needle.apple_music_status().mark == "apple-music"
        );
        assert_eq!(
            needle.catalogue_refusal("nothing".into(), "rename_playlist".into()),
            None
        );
        needle.shutdown();
    }
}

#[cfg(test)]
mod playlist_tests {
    use super::*;
    use needle_core::server_playlists::{self, Listed, Remote, Server, ServerError};

    /// A service whose one playlist takes only new songs at its end.
    struct OneList;
    impl Server for OneList {
        fn playlists(&self) -> std::result::Result<Vec<Listed>, ServerError> {
            Ok(vec![Listed {
                id: "p.1".into(),
                ..Default::default()
            }])
        }
        fn playlist(&self, id: &str) -> std::result::Result<Remote, ServerError> {
            Ok(Remote {
                id: id.into(),
                name: "Road trip".into(),
                songs: vec![needle_core::sources::Song {
                    id: "s1".into(),
                    title: "One".into(),
                    ..Default::default()
                }],
                append_only: true,
                ..Default::default()
            })
        }
        fn save_playlist(
            &self,
            _: &str,
            _: Option<&str>,
            _: &[String],
        ) -> std::result::Result<(), ServerError> {
            Ok(())
        }
        fn delete_playlist(&self, _: &str) -> std::result::Result<(), ServerError> {
            Ok(())
        }
        fn account(&self) -> String {
            String::new()
        }
    }

    #[test]
    fn an_append_only_playlist_through_the_bridge() {
        let dir = tempfile::tempdir().unwrap();
        let needle = Needle::new(dir.path().to_string_lossy().into()).unwrap();
        let source = "bridge-append-source";
        needle_core::catalogue::describe_sources([needle_core::catalogue::ItemSource {
            id: source.into(),
            name: "Pretend Music".into(),
            mark: None,
            kind: needle_core::catalogue::SourceKind::BuiltIn,
        }]);
        server_playlists::set_refusals(source, |_| "Not here. Do this in Pretend Music.".into());
        server_playlists::sync(&needle.library, source, &OneList, false).unwrap();
        let listed = needle.playlists().unwrap();
        let road = listed.iter().find(|p| p.name == "Road trip").unwrap();
        assert!(road.server && !road.read_only);
        assert_eq!(road.source.as_ref().unwrap().name, "Pretend Music");
        assert!(road.can_add_songs);
        assert!(
            !road.can_rename && !road.can_reorder && !road.can_remove_songs && !road.can_delete
        );
        let page = needle.playlists_page(0, 10).unwrap();
        assert!(!page[0].can_delete && page[0].source.is_some());
        let detail = needle.playlist_detail(road.id.clone()).unwrap();
        assert!(detail.can_add_songs && !detail.can_rename);
        assert_eq!(detail.source.unwrap().kind, "built_in");
        // A rename is refused with the source's line; the playlist stays.
        let refused = needle
            .edit_playlist(
                road.id.clone(),
                "New name".into(),
                String::new(),
                None,
                "Road trip".into(),
                String::new(),
            )
            .err()
            .unwrap()
            .to_string();
        assert!(refused.ends_with("Do this in Pretend Music."), "{refused}");
        assert!(needle.delete_playlist(road.id.clone()).is_err());
        assert_eq!(
            needle.playlist_detail(road.id.clone()).unwrap().name,
            "Road trip"
        );
        // Needle's own playlists can do everything.
        let own = needle
            .create_playlist("Mine".into(), String::new(), vec![], None)
            .unwrap();
        let mine = needle
            .playlists()
            .unwrap()
            .into_iter()
            .find(|p| p.id == own)
            .unwrap();
        assert!(mine.can_rename && mine.can_delete && mine.can_add_songs && mine.source.is_none());
        needle.shutdown();
    }
}
