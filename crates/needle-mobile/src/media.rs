//! Lyrics (with karaoke timing, and lyrics timed on the phone), covers and artist photos,
//! speakers on the network, the sync file, the demo library, What's new, and crash reports.
use crate::{Needle, NeedleError, Result, log};
use needle_core::video;
use needle_core::{
    audio::Command,
    cast::{self, Speaker},
    media::{self, LyricLine as CoreLine, LyricWord},
    model::Track,
};
use std::{path::PathBuf, time::Duration};

#[derive(Clone, uniffi::Record)]
pub struct Word {
    pub time: f64,
    pub text: String,
}

#[derive(Clone, uniffi::Record)]
pub struct LyricLine {
    pub time: f64,
    pub text: String,
    /// Word timing, for karaoke; empty when only the line is timed.
    pub words: Vec<Word>,
}

#[derive(Clone, uniffi::Record)]
pub struct Lyrics {
    /// Timed lines; empty when only plain text is known.
    pub lines: Vec<LyricLine>,
    pub plain: String,
    pub instrumental: bool,
    /// Where they came from: "file", "online", "plugin", "own" (written or timed by the listener
    /// in Needle, kept in the library: any song), or "phone" (timed on this phone before).
    pub source: String,
    /// The song id an edit of these lyrics saves to (`save_timed_lyrics`): the item's own, or
    /// for a video that shows its song's lyrics, the song's. "" when not said.
    #[uniffi(default = "")]
    pub belongs_to: String,
    /// The lines carry times (light the line that sings). False: plain lyrics, also a song's
    /// timed lyrics shown for its video when the two lengths differ by more than 2 s.
    #[uniffi(default = false)]
    pub timed: bool,
    /// The item these lyrics were asked for (the `id` given to `lyrics`): an answer that comes
    /// after another item started is for the old one; drop it.
    #[uniffi(default = "")]
    pub item_id: String,
}

#[derive(Clone, uniffi::Record)]
pub struct Output {
    /// What to pass to [`Needle::set_output`]; empty for this phone.
    pub id: String,
    pub name: String,
    /// "phone", "Chromecast", "DLNA", or "AirPlay".
    pub kind: String,
}

#[derive(Clone, uniffi::Record)]
pub struct SyncReport {
    pub songs_matched: u32,
    pub listens_added: u32,
    pub playlists_added: u32,
    pub songs_not_found: u32,
}

#[derive(Clone, uniffi::Record)]
pub struct Notes {
    pub version: String,
    pub text: String,
}

// The app's own notes: its versions carry the desktop's numbers, and list the phone's changes only.
const NOTES: &str = include_str!("../whats-new.md");

impl Needle {
    /// Lyrics timed on the phone live in the app's own storage, since Android does not let it
    /// write beside the music files.
    fn own_lyrics(&self, id: &str) -> PathBuf {
        self.library
            .directory
            .join("lyrics")
            .join(format!("{id}.lrc"))
    }

    fn track(&self, id: &str) -> Result<Track> {
        if let Some(row) = self.library.track(id)? {
            return Ok(row);
        }
        // A catalogue item or a music video playing or in the queue (not a library row).
        let state = self.player.state();
        state
            .current
            .iter()
            .chain(state.queue.iter())
            .find(|i| i.track.id == id)
            .map(|i| i.track.clone())
            .ok_or_else(|| NeedleError::Failed("That song is no longer in the library".into()))
    }

    /// Lyrics timed on this phone for `id`, when there are some.
    fn phone_lyrics(&self, id: &str) -> Option<Lyrics> {
        let text = std::fs::read_to_string(self.own_lyrics(id)).ok()?;
        let lines = media::parse_lrc(&text);
        (!lines.is_empty()).then(|| Lyrics {
            lines: lines.into_iter().map(line).collect(),
            plain: String::new(),
            instrumental: false,
            source: "phone".into(),
            belongs_to: id.to_string(),
            timed: true,
            item_id: id.to_string(),
        })
    }
}

fn line(l: CoreLine) -> LyricLine {
    LyricLine {
        time: l.time,
        text: l.text,
        words: l
            .words
            .into_iter()
            .map(|w| Word {
                time: w.time,
                text: w.text,
            })
            .collect(),
    }
}

#[uniffi::export]
impl Needle {
    /// A song's lyrics: ones timed on this phone, then its own file or a `.lrc` beside it,
    /// then (when on) LRCLIB and the lyrics plugins.
    ///
    /// A music video shows its own lyrics when it has some, else its song's (timed only when
    /// the two lengths are within 2 s); `belongs_to` says whose they are, for an edit.
    pub fn lyrics(&self, id: String) -> Result<Option<Lyrics>> {
        let found = self.lyrics_of(&id)?;
        // Each answer names the item it is for.
        Ok(found.map(|l| Lyrics { item_id: id, ..l }))
    }

    fn lyrics_of(&self, id: &str) -> Result<Option<Lyrics>> {
        let id = id.to_string();
        let track = self.track(&id)?;
        if let Some(own) = self.phone_lyrics(&id) {
            return Ok(Some(own));
        }
        let online = self.library.settings().is_ok_and(|s| s.online_media);
        let found = match media::shown_lyrics(&self.library, &track, online, Some(&self.plugins)) {
            Ok(found) => found,
            Err(error) => {
                log(true, &format!("Lyrics for {}: {error:#}", track.title));
                None
            }
        };
        // A video with nothing of its own: its song's lyrics timed on this phone count too.
        if found.as_ref().is_none_or(|(_, owner)| *owner != id)
            && let Some(song) = video::song_of(&self.library, &track)
            && let Some(mut theirs) = self.phone_lyrics(&song.id)
        {
            // Timed by the shift found by sound (DESIGN part 16), as the core does for the
            // song's other lyrics; else plain lines when the lengths differ.
            if let Some(shift) = (!video::same_length(track.duration, song.duration))
                .then(|| media::video_shift(&track, &song))
                .flatten()
            {
                for line in &mut theirs.lines {
                    line.time += shift;
                    for word in &mut line.words {
                        word.time += shift;
                    }
                }
            } else if !video::same_length(track.duration, song.duration) {
                theirs.plain = theirs
                    .lines
                    .iter()
                    .map(|l| l.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                theirs.lines.clear();
                theirs.timed = false;
            }
            return Ok(Some(theirs));
        }
        Ok(found.map(|(l, owner)| shown(l, owner)))
    }

    /// Test builds only (the bridge built with the `test-hooks` feature): look lyrics up at a
    /// fake LRCLIB on the test machine, `base` such as "http://10.0.2.2:8085" (it answers
    /// `GET {base}/api/get?track_name=…&artist_name=…&album_name=…&duration=…` with LRCLIB's
    /// JSON, `trackName`, `artistName`, `syncedLyrics` / `plainLyrics`, or 404); `None` goes
    /// back to normal. While set it is the only place asked, whatever "Look up lyrics and
    /// artists" says, and nothing is kept. Any other build refuses with a plain line.
    pub fn set_test_lyrics_server(&self, base: Option<String>) -> Result<()> {
        Ok(media::set_test_lyrics_server(base)?)
    }

    /// Lyrics for a song playing on the computer, looked up from the phone (LRCLIB and the
    /// lyrics plugins, when online lookups are on) by its title, artist, album, and length.
    pub fn pc_lyrics(&self, song: crate::connect::PcSong) -> Option<Lyrics> {
        let online = self.library.settings().is_ok_and(|s| s.online_media);
        let track = crate::connect::streamed(&song);
        match media::lyrics(&self.library, &track, online, Some(&self.plugins)) {
            Ok(found) => found.map(|l| shown(l, String::new())),
            Err(error) => {
                log(true, &format!("Lyrics for {}: {error:#}", track.title));
                None
            }
        }
    }

    /// Saves the listener's own timing of a song's lyrics (one time per line, in seconds), in
    /// the core's store: any song, with a file or not (a server's, a source's, Apple Music's).
    /// `id` is the song the lyrics belong to (`Lyrics.belongs_to`).
    pub fn save_timed_lyrics(&self, id: String, lines: Vec<LyricLine>) -> Result<()> {
        let lines: Vec<CoreLine> = lines
            .into_iter()
            .map(|l| CoreLine {
                time: l.time,
                text: l.text,
                words: l
                    .words
                    .into_iter()
                    .map(|w| LyricWord {
                        time: w.time,
                        text: w.text,
                    })
                    .collect(),
            })
            .collect();
        media::save_lyrics_timed(&self.library, &id, &lines)?;
        // The phone's own older copy gives way.
        let _ = std::fs::remove_file(self.own_lyrics(&id));
        Ok(())
    }

    /// Saves the listener's own lyrics for a song as text (plain lines, or LRC with times):
    /// any song, with a file or not. Empty text forgets them.
    pub fn save_lyrics_text(&self, id: String, text: String) -> Result<()> {
        media::save_lyrics_text(&self.library, &id, &text)?;
        let _ = std::fs::remove_file(self.own_lyrics(&id));
        Ok(())
    }

    /// Forgets the listener's own lyrics for a song (a file's own lyrics stay).
    pub fn delete_timed_lyrics(&self, id: String) {
        let _ = media::delete_own_lyrics(&self.library, &id);
        let _ = std::fs::remove_file(self.own_lyrics(&id));
    }

    /// An artist's photo from the library's folder, or (when online lookups are on) from
    /// MusicBrainz and Wikimedia Commons.
    pub fn artist_photo(&self, name: String) -> Option<String> {
        let online = self.library.settings().is_ok_and(|s| s.online_media);
        match media::artist_image(&self.library, &name, online) {
            Ok(path) => path.map(|p| p.to_string_lossy().to_string()),
            Err(e) => {
                log(false, &format!("Artist photo for {name}: {e:#}"));
                None
            }
        }
    }

    /// An artist's logo (a picture with a clear background) from fanart.tv, when online
    /// lookups are on and a fanart.tv key is set; kept once found.
    pub fn artist_logo(&self, name: String) -> Option<String> {
        let online = self.library.settings().is_ok_and(|s| s.online_media);
        match media::artist_logo(&self.library, &name, online) {
            Ok(path) => path.map(|p| p.to_string_lossy().to_string()),
            Err(e) => {
                needle_core::logfile::warn(format!("Artist logo for {name}: {e:#}"));
                None
            }
        }
    }

    /// A song's moving cover, only if it is here already: never downloads (for a phone on
    /// mobile data with Moving covers on mobile data off).
    pub fn animated_cover_kept(&self, id: String) -> Option<String> {
        let track = self.library.track(&id).ok().flatten()?;
        media::animated_cover(&self.library, &track).map(|p| p.to_string_lossy().to_string())
    }

    /// A song's moving cover: a video beside its file (cover.mp4, animated.mov, and so on),
    /// or an animated WebP or GIF; for a music server's song, its album's moving cover, which
    /// may be downloaded the first time (call it off the main thread).
    pub fn animated_cover(&self, id: String) -> Option<String> {
        let track = self.library.track(&id).ok().flatten()?;
        // A music server's song: its album's cover as the server keeps it, when it moves.
        if track.source().is_some() {
            return media::fetch_server_moving_cover(&self.library, &track)
                .map(|p| p.to_string_lossy().to_string());
        }
        media::animated_cover(&self.library, &track).map(|p| p.to_string_lossy().to_string())
    }

    /// A wide picture of an artist for the top of their page, from fanart.tv (as for logos).
    pub fn artist_banner(&self, name: String) -> Option<String> {
        let online = self.library.settings().is_ok_and(|s| s.online_media);
        match media::artist_banner(&self.library, &name, online) {
            Ok(path) => path.map(|p| p.to_string_lossy().to_string()),
            Err(e) => {
                needle_core::logfile::warn(format!("Artist picture for {name}: {e:#}"));
                None
            }
        }
    }

    /// Whether a fanart.tv key is set, for artists' logos.
    pub fn has_fanart_key(&self) -> bool {
        needle_core::integrations::fanart_key().is_some()
    }

    /// Whether the fanart.tv key in use is the person's own (saved here), not Needle's.
    pub fn has_own_fanart_key(&self) -> bool {
        needle_core::integrations::fanart_key_is_own()
    }

    /// Keeps a fanart.tv key in the system's store; an empty one removes it.
    pub fn set_fanart_key(&self, key: String) -> Result<()> {
        use needle_core::integrations::{SecretKind, clear_secret, save_secret};
        if key.trim().is_empty() {
            clear_secret(SecretKind::FanartKey)?;
        } else {
            save_secret(SecretKind::FanartKey, key.trim())?;
        }
        // What the last key was given (or refused) is asked again with this one.
        media::forget_fanart(&self.library)?;
        Ok(())
    }

    /// Looks up a missing cover online (Cover Art Archive) for a song's album. Returns how
    /// many songs got it.
    pub fn fetch_cover(&self, id: String) -> Result<u32> {
        let track = self.track(&id)?;
        Ok(media::fetch_album_art(&self.library, &track)? as u32)
    }

    /// This phone, then speakers found on the network (Chromecast, DLNA, AirPlay). Takes a
    /// few seconds; the app must hold Wi-Fi multicast while it looks.
    pub fn outputs(&self) -> Vec<Output> {
        let mut outputs = vec![Output {
            id: String::new(),
            name: "This phone".into(),
            kind: "phone".into(),
        }];
        outputs.extend(
            cast::discover::discover(Duration::from_secs(3))
                .into_iter()
                .map(|s: Speaker| Output {
                    id: s.device_name(),
                    name: s.name.clone(),
                    kind: s.kind.label().into(),
                }),
        );
        outputs
    }

    /// Where the music plays now: an [`Output`] id, or empty for this phone.
    pub fn current_output(&self) -> String {
        self.library
            .settings()
            .ok()
            .and_then(|s| s.output_device)
            .filter(|d| cast::is_network(d))
            .unwrap_or_default()
    }

    /// The phone's output opens at this rate, in 32-bit float or 16-bit whole numbers, or as
    /// Android likes when `rate` is 0. Kept for older callers: [`Self::set_usb_output`] also
    /// knows 32-bit whole numbers.
    /// (`floating` rather than `float`: the C header of the iPhone's bindings cannot name a
    /// parameter after a C type.)
    pub fn set_usb_format(&self, rate: u32, floating: bool) -> Result<()> {
        self.set_usb_output(
            rate,
            if floating {
                UsbSample::Float32
            } else {
                UsbSample::Int16
            },
        )
    }

    /// The phone's output opens at this rate and sample format (for a bit-perfect USB DAC,
    /// whose mixer takes only its own format), or as Android likes when `rate` is 0. The
    /// output opens again at once if it plays on the phone.
    pub fn set_usb_output(&self, rate: u32, sample: UsbSample) -> Result<()> {
        use needle_core::audio::StreamSample;
        let format = (rate > 0).then_some(needle_core::audio::StreamFormat {
            rate,
            sample: match sample {
                UsbSample::Int16 => StreamSample::Int16,
                UsbSample::Int32 => StreamSample::Int32,
                UsbSample::Float32 => StreamSample::Float32,
            },
        });
        needle_core::audio::set_stream_format(format);
        let settings = self.library.settings()?;
        if !settings
            .output_device
            .as_deref()
            .is_some_and(cast::is_network)
        {
            self.player.send(Command::Configure(Box::new(settings)));
        }
        Ok(())
    }

    /// Plays on a speaker (its [`Output`] id), or on this phone (empty).
    pub fn set_output(&self, id: String) -> Result<()> {
        let mut settings = self.library.settings()?;
        settings.output_device = (!id.is_empty()).then_some(id);
        self.player.send(Command::Configure(Box::new(settings)));
        Ok(())
    }

    /// Writes history, ratings, and playlists to a file locked with `passphrase`.
    pub fn export_sync(&self, path: String, passphrase: String) -> Result<()> {
        Ok(needle_core::sync::export(
            &self.library,
            std::path::Path::new(&path),
            &passphrase,
        )?)
    }

    /// Reads a sync file from Needle on another device into this library.
    pub fn import_sync(&self, path: String, passphrase: String) -> Result<SyncReport> {
        let r = needle_core::sync::import(&self.library, std::path::Path::new(&path), &passphrase)?;
        Ok(SyncReport {
            songs_matched: r.matched_tracks as u32,
            listens_added: r.imported_listens as u32,
            playlists_added: r.imported_playlists as u32,
            songs_not_found: r.unmatched_tracks as u32,
        })
    }

    /// Makes a few short songs in `folder` and adds it as a music folder, to try Needle with.
    pub fn add_demo_library(&self, folder: String) -> Result<()> {
        needle_core::demo::create(std::path::Path::new(&folder))?;
        self.add_folder(folder)
    }

    /// What's new in each version of Needle, newest first.
    pub fn whats_new(&self) -> Vec<Notes> {
        let mut notes = vec![];
        for section in NOTES.split("\n# ").map(|s| s.trim_start_matches("# ")) {
            let (version, text) = section.split_once('\n').unwrap_or((section, ""));
            if !version.trim().is_empty() {
                notes.push(Notes {
                    version: version.trim().to_string(),
                    text: text.trim().to_string(),
                });
            }
        }
        notes
    }

    /// Whether crash reports are sent (without file paths or names).
    pub fn crash_reports(&self) -> bool {
        self.library.settings().is_ok_and(|s| s.crash_reports)
    }

    pub fn set_crash_reports(&self, on: bool) -> Result<()> {
        // Saved here: the player keeps only its own settings, and this is none of them.
        self.library.update_settings(|s| s.crash_reports = on)?;
        Ok(())
    }

    /// Mac: macOS's own reports of Needle's crashes (in the app, not only in the core), kept to
    /// be sent, when crash reports are on. Returns how many were new.
    pub fn collect_system_crashes(&self) -> u32 {
        #[cfg(target_os = "macos")]
        if self.crash_reports() {
            return needle_core::logfile::collect_mac_crashes(&self.library.directory) as u32;
        }
        0
    }

    /// iPhone: a crash the system reported (through MetricKit), kept to be sent, when crash
    /// reports are on.
    pub fn keep_crash_report(&self, text: String) -> bool {
        self.crash_reports() && needle_core::logfile::keep_report(&self.library.directory, &text)
    }

    /// Sends crash reports waiting from earlier runs, when that is on; returns how many.
    pub fn send_crash_reports(&self) -> u32 {
        let on = self.crash_reports();
        needle_core::logfile::send_pending(&self.library.directory, on) as u32
    }
}

#[derive(Clone, uniffi::Record)]
pub struct ThemeInfo {
    /// Scoped identity: `custom:name` or `custom:plugin/name`.
    pub id: String,
    pub read_only: bool,
    pub name: String,
    /// "dark" (Night), "midnight", or "light" (Day).
    pub base: String,
    /// The colours it changes, by slot ("page", "accent", …), as `#rrggbb`.
    pub colors: std::collections::HashMap<String, String>,
}

fn read_theme(path: &std::path::Path) -> Option<ThemeInfo> {
    let meta = std::fs::metadata(path).ok()?;
    // As on desktop: a theme is a small file.
    if meta.len() > 64 * 1024 {
        return None;
    }
    let value: toml::Value = toml::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let id = path.file_stem()?.to_string_lossy().to_string();
    Some(ThemeInfo {
        name: value
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(&id)
            .to_string(),
        base: value
            .get("base")
            .and_then(|v| v.as_str())
            .unwrap_or("dark")
            .to_string(),
        colors: value
            .get("colors")
            .and_then(|c| c.as_table())
            .map(|t| {
                t.iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                    .filter(|(_, v)| v.starts_with('#'))
                    .collect()
            })
            .unwrap_or_default(),
        id,
        read_only: false,
    })
}

#[uniffi::export]
impl Needle {
    /// Custom themes, as on desktop: TOML files in Needle's `themes` folder and in the `themes`
    /// folders of plugins.
    pub fn themes(&self) -> Vec<ThemeInfo> {
        let mut folders = vec![(self.library.directory.join("themes"), String::new())];
        folders.extend(
            self.plugins
                .plugins()
                .into_iter()
                .filter(|p| p.enabled)
                .map(|p| (p.folder.join("themes"), format!("{}/", p.manifest.id))),
        );
        let mut themes: Vec<ThemeInfo> = folders
            .iter()
            .flat_map(|(folder, prefix)| {
                std::fs::read_dir(folder)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter_map(|e| {
                        let path = e.path();
                        if !path.extension().is_some_and(|e| e == "toml") {
                            return None;
                        }
                        let mut theme = read_theme(&path)?;
                        theme.id = format!("custom:{prefix}{}", theme.id);
                        theme.read_only = !prefix.is_empty();
                        Some(theme)
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        themes.sort_by_key(|t| t.name.to_lowercase());
        themes
    }

    /// Adds a theme file (from the website, or made on desktop) to Needle's themes.
    pub fn import_theme(&self, path: String) -> Result<String> {
        let source = std::path::Path::new(&path);
        let theme = read_theme(source)
            .ok_or_else(|| NeedleError::Failed("That is not a Needle theme file".into()))?;
        let text = std::fs::read_to_string(source).map_err(anyhow::Error::from)?;
        save_theme_file(&self.library, None, &theme.name, &text)?;
        Ok(theme.name)
    }
}

/// New/imported themes get fresh identities; replacement requires an explicit owned ID.
pub(crate) fn save_theme_file(
    library: &needle_core::database::Library,
    id: Option<&str>,
    name: &str,
    text: &str,
) -> Result<String> {
    use std::io::Write;
    let folder = library.directory.join("themes");
    std::fs::create_dir_all(&folder).map_err(anyhow::Error::from)?;
    let slug = match id {
        Some(id) => owned_theme_slug(id)?.to_owned(),
        None => {
            let name: String = name
                .to_lowercase()
                .chars()
                .map(|c| if c.is_alphanumeric() { c } else { '-' })
                .collect();
            format!("{}-{}", name.trim_matches('-'), uuid::Uuid::new_v4())
        }
    };
    let destination = folder.join(format!("{slug}.toml"));
    if id.is_some() && !destination.is_file() {
        return Err(NeedleError::Failed(
            "That user theme is no longer available".into(),
        ));
    }
    let temporary = folder.join(format!(".{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| -> anyhow::Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        if id.is_some() {
            std::fs::rename(&temporary, &destination)?;
        } else if let Err(error) = std::fs::hard_link(&temporary, &destination) {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                return Err(error.into());
            }
            // Android lets no app make a hard link, also in its own folder (Permission
            // denied): the file is then written straight under its name, which must be new.
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&destination)?;
            let written = file
                .write_all(text.as_bytes())
                .and_then(|()| file.sync_all());
            drop(file);
            if let Err(error) = written {
                let _ = std::fs::remove_file(&destination);
                return Err(error.into());
            }
        }
        Ok(())
    })();
    let _ = std::fs::remove_file(temporary);
    result?;
    Ok(format!("custom:{slug}"))
}

pub(crate) fn owned_theme_slug(id: &str) -> Result<&str> {
    let slug = id
        .strip_prefix("custom:")
        .ok_or_else(|| NeedleError::Failed("Choose a user theme to edit".into()))?;
    if slug.is_empty() || slug.contains(['/', '\\', ':']) || matches!(slug, "." | "..") {
        return Err(NeedleError::Failed(
            "Plugin themes are read-only; save a new copy instead".into(),
        ));
    }
    Ok(slug)
}

/// Lyrics from the core, as the app shows them, and whose they are.
fn shown(l: media::Lyrics, belongs_to: String) -> Lyrics {
    Lyrics {
        belongs_to,
        timed: !l.lines.is_empty(),
        item_id: String::new(),
        source: match l.source {
            media::LyricsSource::Sidecar | media::LyricsSource::Embedded => "file",
            media::LyricsSource::Plugin => "plugin",
            media::LyricsSource::Own => "own",
            _ => "online",
        }
        .into(),
        lines: l.lines.into_iter().map(line).collect(),
        plain: l.plain,
        instrumental: l.instrumental,
    }
}

/// How the phone's output stores each sample, for [`Needle::set_usb_output`]: what a
/// bit-perfect USB DAC's mixer asks for (Android's ENCODING_PCM_16BIT, ENCODING_PCM_32BIT,
/// ENCODING_PCM_FLOAT).
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum UsbSample {
    Int16,
    Int32,
    Float32,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The app is told whose lyrics they are and whether they are timed.
    #[test]
    fn lyrics_say_whose_and_timed() {
        let timed = shown(
            media::Lyrics {
                lines: vec![CoreLine {
                    time: 1.,
                    text: "A line".into(),
                    words: vec![],
                }],
                plain: String::new(),
                instrumental: false,
                source: media::LyricsSource::Lrclib,
                provider: String::new(),
            },
            "song-1".into(),
        );
        assert!(timed.timed);
        assert_eq!(timed.belongs_to, "song-1");
        let plain = shown(
            media::Lyrics {
                lines: vec![],
                plain: "A line".into(),
                instrumental: false,
                source: media::LyricsSource::Lrclib,
                provider: String::new(),
            },
            "video-1".into(),
        );
        assert!(!plain.timed);
        assert_eq!(plain.belongs_to, "video-1");
    }

    /// The phone's answer names the item it was asked for: one item's lyrics never pass for
    /// another's (two videos one after the other, the second with none).
    #[test]
    fn each_answer_names_its_item() {
        let dir = tempfile::tempdir().unwrap();
        let needle = Needle::new(dir.path().to_string_lossy().into()).unwrap();
        let first = needle_core::model::Track {
            id: "first-video".into(),
            path: dir.path().join("first.wav").to_string_lossy().into(),
            title: "First".into(),
            ..Default::default()
        };
        let second = needle_core::model::Track {
            id: "second-video".into(),
            path: dir.path().join("second.wav").to_string_lossy().into(),
            title: "Second".into(),
            ..Default::default()
        };
        std::fs::write(
            dir.path().join("first.lrc"),
            "[00:01.00]Only the first's line",
        )
        .unwrap();
        needle.library.upsert(&first).unwrap();
        needle.library.upsert(&second).unwrap();
        let one = needle.lyrics("first-video".into()).unwrap().unwrap();
        assert_eq!(one.item_id, "first-video");
        assert_eq!(one.lines[0].text, "Only the first's line");
        assert!(
            needle.lyrics("second-video".into()).unwrap().is_none(),
            "none, never the first's"
        );
        needle.shutdown();
    }
}
