//! On-demand, side-effect-free reads unless the caller explicitly edits a
//! preset or requests queue recovery. No additional timers or network calls.
use crate::{Needle, NeedleError, Result, core2::SpeedPitch};
use needle_core::{plugin_link, tempo::Tempo};

#[derive(uniffi::Record)]
pub struct QueueDetails {
    pub seconds_left: f64,
    pub can_undo: bool,
}

#[derive(uniffi::Record)]
pub struct PlaylistAdditions {
    pub unique: Vec<String>,
    pub duplicates: u64,
}

#[derive(uniffi::Record)]
pub struct NamedTempo {
    pub name: String,
    pub speed: f32,
    pub semitones: f32,
    pub keep_pitch: bool,
}

#[derive(uniffi::Record)]
pub struct AudioPath {
    pub format: Option<String>,
    pub source_rate: Option<u32>,
    pub source_bits: Option<u32>,
    pub bitrate_kbps: Option<u32>,
    pub speed: Option<f32>,
    pub semitones: Option<f32>,
    pub keep_pitch: Option<bool>,
    pub replay_gain_enabled: bool,
    pub exclusive: bool,
    pub network_output: bool,
    pub external_player: Option<String>,
    pub output: Option<String>,
    pub output_rate: Option<u32>,
    pub output_channels: Option<u16>,
}

#[derive(uniffi::Record)]
pub struct VersionChange {
    pub previous: String,
    pub version: String,
    pub installed_at: i64,
    pub notes: String,
}

#[uniffi::export]
impl Needle {
    pub fn queue_details(&self) -> QueueDetails {
        QueueDetails {
            seconds_left: self.player.queue_remaining_seconds(),
            can_undo: self.player.can_undo_queue(),
        }
    }

    pub fn set_queue_undo_enabled(&self, enabled: bool) {
        self.player.set_queue_undo_enabled(enabled);
    }

    pub fn undo_queue(&self) -> bool {
        self.player.undo_queue()
    }

    pub fn discard_queue_undo(&self) {
        self.player.discard_queue_undo()
    }

    pub fn playlist_additions(&self, id: String, songs: Vec<String>) -> Result<PlaylistAdditions> {
        let playlist = self.playlist(&id)?;
        if playlist.query.is_some() {
            return Err(NeedleError::Failed(
                "A smart playlist picks its own songs".into(),
            ));
        }
        let plan = playlist.plan_additions(&songs);
        Ok(PlaylistAdditions {
            unique: plan.unique,
            duplicates: plan.duplicates as u64,
        })
    }

    pub fn named_tempos(&self) -> Result<Vec<NamedTempo>> {
        Ok(self
            .library
            .tempo_presets()?
            .into_iter()
            .map(|p| NamedTempo {
                name: p.name,
                speed: p.speed,
                semitones: p.semitones,
                keep_pitch: p.keep_pitch,
            })
            .collect())
    }

    /// None deletes the named preset. A preset never overrides song-only scope.
    pub fn set_named_tempo(&self, name: String, value: Option<SpeedPitch>) -> Result<()> {
        self.library.set_tempo_preset(
            &name,
            value.map(|v| Tempo {
                speed: v.speed,
                semitones: v.semitones,
                keep_pitch: v.keep_pitch,
            }),
        )?;
        Ok(())
    }

    pub fn audio_path(&self) -> Option<AudioPath> {
        let p = self.player.state().audio_path()?;
        Some(AudioPath {
            format: p.format,
            source_rate: p.source_rate,
            source_bits: p.source_bits,
            bitrate_kbps: p.bitrate_kbps,
            speed: p.tempo.map(|v| v.speed),
            semitones: p.tempo.map(|v| v.semitones),
            keep_pitch: p.tempo.map(|v| v.keep_pitch),
            replay_gain_enabled: p.replay_gain_enabled,
            exclusive: p.exclusive,
            network_output: p.network_output,
            external_player: p.external_player,
            output: p.output,
            output_rate: p.output_rate,
            output_channels: p.output_channels,
        })
    }

    pub fn playback_report(&self) -> Option<String> {
        self.player.state().playback_report()
    }

    pub fn playback_retry_after_seconds(&self) -> u64 {
        self.player.state().retry_after_seconds()
    }

    /// A network-wide observation only. For each source the existing catalogue
    /// snapshot carries sign-in, sync status and remaining service cooldown.
    pub fn network_seems_down(&self) -> bool {
        needle_core::network::seems_down()
    }

    pub fn plugin_update_history(&self, id: String) -> Vec<VersionChange> {
        plugin_link::update_history(&self.library.directory.join("plugins"), &id)
            .into_iter()
            .map(|v| VersionChange {
                previous: v.previous,
                version: v.version,
                installed_at: v.installed_at,
                notes: v.notes,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_are_passive_and_presets_are_separate_from_playback() {
        let dir = tempfile::tempdir().unwrap();
        let n = Needle::new_quiet(dir.path().to_string_lossy().into_owned()).unwrap();
        assert!(n.audio_path().is_none());
        assert!(!n.queue_details().can_undo && !n.undo_queue());
        assert_eq!(n.queue_details().seconds_left, 0.);
        assert!(n.playback_report().is_none());
        assert_eq!(n.playback_retry_after_seconds(), 0);
        assert!(n.plugin_update_history("../".into()).is_empty());
        let before = n.speed_and_pitch();
        let mut value = before.clone();
        value.speed = 1.5;
        value.semitones = -2.;
        n.set_named_tempo("Demo".into(), Some(value)).unwrap();
        let presets = n.named_tempos().unwrap();
        assert_eq!((presets[0].speed, presets[0].semitones), (1.5, -2.));
        assert_eq!(n.speed_and_pitch().speed, before.speed);
        n.set_named_tempo("Demo".into(), None).unwrap();
        assert!(n.named_tempos().unwrap().is_empty());
        n.shutdown();
    }
}
