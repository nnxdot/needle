//! Keeps Discord's "Listening to" status in step with playback. Needle finds Discord by
//! itself; there is nothing to set up.
use super::AppView;
use needle_core::discord::{Activity, Layout, Presence};

/// What "now playing" is sent once for: one play (a song and its music video are one play,
/// so a Song | Video switch sends nothing again).
fn now_playing_key(track: &needle_core::model::Track) -> String {
    needle_core::video::listen_key(track)
}

/// The names Discord shows: the song's (a video of a song shows its song's title, artist and
/// album, so a switch does not flicker to the upload's title and back).
fn told_names(track: &needle_core::model::Track) -> (String, String, String) {
    let (title, artist, album) = needle_core::video::told_names(track);
    let artist = if artist.trim().is_empty() {
        track.display_artist().to_string()
    } else {
        artist
    };
    (title, artist, album)
}

/// The Discord application Needle appears as (discord.com/developers/applications).
pub const APP_ID: &str = "1552097597454295110";

impl AppView {
    /// Presence runs when it is turned on and this build knows its Discord application.
    pub(super) fn discord_available() -> bool {
        !APP_ID.is_empty()
    }

    /// Tells Last.fm and ListenBrainz what is playing when a song starts or plays again after
    /// a pause, so they show it live. Played songs are still scrobbled when they finish.
    pub(super) fn update_now_playing(&mut self) {
        let enabled = self.settings.lastfm_enabled || self.settings.listenbrainz_enabled;
        let song = self
            .playback
            .current
            .as_ref()
            .filter(|_| enabled && self.playback.playing)
            .map(|item| &item.track);
        let key = song.map(now_playing_key);
        if key == self.now_playing_sent {
            return;
        }
        self.now_playing_sent = key;
        let Some(track) = song else {
            return;
        };
        // A video of a song goes out as the song (its title, artist and album).
        let song = needle_core::integrations::NowPlaying::of(track);
        let settings = self.settings.clone();
        std::thread::spawn(move || {
            let credentials = needle_core::integrations::Credentials::load();
            if let Err(error) =
                needle_core::integrations::send_now_playing(&settings, &credentials, &song)
            {
                needle_core::logfile::error(format!("Now playing: {error:#}"));
            }
        });
    }

    /// Called on every poll; tells Discord only when the song, pause state, or position jumps.
    pub(super) fn update_discord(&mut self) {
        if !self.settings.discord_presence || !Self::discord_available() {
            self.discord = None;
            self.discord_sent = None;
            return;
        }
        // A server song that is still connecting has no start time yet (its clock stands at
        // 0:00): wait until it plays, then tell Discord once, with the right time.
        if self.playback.loading {
            return;
        }
        let presence = self
            .discord
            .get_or_insert_with(|| Presence::start(APP_ID.to_string()));
        let now = chrono::Utc::now().timestamp();
        // Nothing playing for a while (paused or stopped): the status goes away, so it does
        // not sit on the profile. Playing again brings it back.
        if self.playback.playing {
            self.discord_idle_since = None;
        } else if self.discord_idle_since.is_none() {
            self.discord_idle_since = Some(now);
        }
        let idle = self.settings.discord_idle_minutes > 0
            && self
                .discord_idle_since
                .is_some_and(|since| now - since >= self.settings.discord_idle_minutes as i64 * 60);
        let hidden = idle || (!self.playback.playing && !self.settings.discord_paused);
        let activity = self
            .playback
            .current
            .as_ref()
            .filter(|_| !hidden)
            .map(|item| {
                let track = &item.track;
                let started = now - self.playback.position.round() as i64;
                let (title, artist, album) = told_names(track);
                Activity {
                    title,
                    artist,
                    album,
                    started,
                    ends: (track.duration > 0.).then(|| started + track.duration.round() as i64),
                    paused: !self.playback.playing,
                    find_cover: self.settings.discord_covers,
                    cover: None,
                    layout: Layout::from_settings(&self.settings),
                }
            });
        let key = activity
            .as_ref()
            .map(|a| (format!("{}\u{1}{}", a.title, a.artist), a.paused, a.started));
        let refresh = std::mem::take(&mut self.discord_refresh);
        let changed = refresh
            || match (&self.discord_sent, &key) {
                (None, None) => false,
                (Some((song, paused, started)), Some((new_song, new_paused, new_started))) => {
                    song != new_song
                        || paused != new_paused
                        || (!new_paused && (started - new_started).abs() > 2)
                }
                _ => true,
            };
        if changed {
            presence.set(activity);
            self.discord_sent = key;
        }
    }
}

#[cfg(test)]
mod tests {
    use needle_core::catalogue::{
        CatalogueSong, CatalogueVideo, ItemSource, SourceKind, song_track, video_track,
    };

    /// A song and its music video are one play: "now playing" is sent once across a Song |
    /// Video switch, and Discord shows the same names on both sides.
    #[test]
    fn a_switch_is_one_now_playing() {
        let source = ItemSource {
            id: "sample".into(),
            name: "Sample".into(),
            mark: None,
            kind: SourceKind::Catalogue,
        };
        let song = CatalogueSong {
            source: source.clone(),
            id: "s1".into(),
            title: "Made My Night".into(),
            artist: "Le Sample".into(),
            album: "Night".into(),
            video_id: "v1".into(),
            duration: 167.,
            ..Default::default()
        };
        let video = CatalogueVideo {
            source,
            id: "v1".into(),
            title: "Made My Night (Official Video)".into(),
            artist: "Le Sample".into(),
            song_id: "s1".into(),
            duration: 167.,
            ..Default::default()
        };
        let (song, video) = (song_track(&song), video_track(&video));
        assert_ne!(song.id, video.id);
        assert_eq!(
            super::now_playing_key(&song),
            super::now_playing_key(&video)
        );
        let (title, artist, _) = super::told_names(&video);
        assert_eq!(title, "Made My Night");
        assert_eq!(artist, "Le Sample");
        assert_eq!(super::told_names(&song).0, title);
    }
}
