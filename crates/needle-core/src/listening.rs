//! On-demand listening details and library operations. Never run on the audio thread.
use crate::{audio::PlaybackState, database::Library, model::Playlist, sources, tempo::Tempo};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// An exact recording id match. Different recordings of the same title are distinct.
/// Existing repetitions stay intact. Count repeated ids within the selection too.
#[derive(Debug, PartialEq)]
pub struct PlaylistAdditions {
    pub unique: Vec<String>,
    pub duplicates: usize,
}
impl Playlist {
    pub fn plan_additions(&self, incoming: &[String]) -> PlaylistAdditions {
        let mut seen: HashSet<&str> = self.track_ids.iter().map(String::as_str).collect();
        let unique: Vec<_> = incoming
            .iter()
            .filter(|id| seen.insert(id.as_str()))
            .cloned()
            .collect();
        PlaylistAdditions {
            duplicates: incoming.len() - unique.len(),
            unique,
        }
    }
}

/// Independent of the quick speed buttons and the current song's override.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TempoPreset {
    pub name: String,
    pub speed: f32,
    pub semitones: f32,
    pub keep_pitch: bool,
}

impl TempoPreset {
    pub fn tempo(&self) -> Tempo {
        Tempo {
            speed: self.speed,
            semitones: self.semitones,
            keep_pitch: self.keep_pitch,
        }
        .clamped()
    }
}

const TEMPO_PRESETS: &str = "tempo_presets_v1";

impl Library {
    pub fn tempo_presets(&self) -> Result<Vec<TempoPreset>> {
        Ok(self.get_json(TEMPO_PRESETS)?.unwrap_or_default())
    }

    /// A named preset is replaced in place. None deletes the preset.
    pub fn set_tempo_preset(&self, name: &str, value: Option<Tempo>) -> Result<()> {
        let name = name.trim();
        ensure!(
            !name.is_empty() && name.chars().count() <= 64 && !name.chars().any(char::is_control),
            "Use a name of 1 to 64 characters"
        );
        let mut db = self.connection()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut list: Vec<TempoPreset> = Self::get_json_on(&tx, TEMPO_PRESETS)?.unwrap_or_default();
        let at = list.iter().position(|p| p.name == name);
        if let Some(value) = value {
            ensure!(
                value.speed.is_finite() && value.semitones.is_finite(),
                "Invalid speed or pitch"
            );
            let Tempo {
                speed,
                semitones,
                keep_pitch,
            } = value.clamped();
            let preset = TempoPreset {
                name: name.into(),
                speed,
                semitones,
                keep_pitch,
            };
            match at {
                Some(i) => list[i] = preset,
                None => list.push(preset),
            }
        } else if let Some(i) = at {
            list.remove(i);
        }
        Self::set_json_on(&tx, TEMPO_PRESETS, &list)?;
        tx.commit()?;
        Ok(())
    }
}

/// Source metadata, live playback processing and output are separate observations.
/// Unknown rates remain unknown. In particular do not infer an external player's
/// endpoint from the last device Needle opened.
#[derive(Debug, Default, PartialEq)]
pub struct AudioPath {
    pub format: Option<String>,
    pub source_rate: Option<u32>,
    pub source_bits: Option<u32>,
    pub bitrate_kbps: Option<u32>,
    pub tempo: Option<Tempo>,
    pub replay_gain_enabled: bool,
    pub exclusive: bool,
    pub network_output: bool,
    pub external_player: Option<String>,
    pub output: Option<String>,
    pub output_rate: Option<u32>,
    pub output_channels: Option<u16>,
}

impl PlaybackState {
    pub fn audio_path(&self) -> Option<AudioPath> {
        let track = &self.current.as_ref()?.track;
        if let Some(outside) = &self.outside {
            return Some(AudioPath {
                external_player: Some(outside.name.clone()),
                tempo: self.tempo_available.then_some(self.tempo),
                ..Default::default()
            });
        }
        let format = track
            .is_streamed()
            .then(|| sources::link_format(&track.id))
            .flatten()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| track.format.clone());
        Some(AudioPath {
            format: (!format.trim().is_empty()).then_some(format),
            source_rate: u32::try_from(track.sample_rate).ok().filter(|n| *n > 0),
            source_bits: u32::try_from(track.bit_depth).ok().filter(|n| *n > 0),
            bitrate_kbps: self.bitrate.filter(|n| *n > 0),
            tempo: self.tempo_available.then_some(self.tempo),
            replay_gain_enabled: self.replay_gain,
            exclusive: self.exclusive,
            network_output: self.network_output,
            external_player: None,
            output: (!self.output.is_empty()).then(|| self.output.clone()),
            output_rate: (self.output_rate > 0).then_some(self.output_rate),
            output_channels: (self.output_channels > 0).then_some(self.output_channels),
        })
    }

    pub fn retry_after_seconds(&self) -> u64 {
        self.current
            .as_ref()
            .and_then(|item| item.track.source())
            .and_then(|(source, _)| sources::resting(source))
            .and_then(|r| r.retry_after)
            .unwrap_or(0)
    }

    /// Strict allowlist: no song titles, device names, paths, URLs, arbitrary plugin
    /// strings or raw error text. The caller decides whether to share it.
    pub fn playback_report(&self) -> Option<String> {
        self.error.as_ref()?;
        let delivery = if self.outside.is_some() {
            "external"
        } else if self.current.as_ref().is_some_and(|i| i.track.is_streamed()) {
            "stream"
        } else {
            "local"
        };
        Some(format!(
            "Needle {} · {}\n{} / {}\nWaiting for network: {}\nRetry after: {} s",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            self.error_kind.name(),
            delivery,
            self.waiting_for_network,
            self.retry_after_seconds()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{audio::QueueItem, model::Track};
    #[test]
    fn preserve_order_and_existing_repetitions() {
        let p = Playlist {
            track_ids: vec!["a".into(), "a".into()],
            ..Default::default()
        };
        let result = p.plan_additions(&["b", "a", "c", "b", "a"].map(String::from));
        assert_eq!(result.unique, ["b", "c"]);
        assert_eq!(result.duplicates, 3);
        assert_eq!(p.track_ids, ["a", "a"]);
    }
    #[test]
    fn tempo_presets_survive_restart_without_changing_playback() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let old = lib.settings().unwrap().tempo();
        let value = Tempo {
            speed: 0.935,
            semitones: -1.35,
            keep_pitch: false,
        };
        lib.set_tempo_preset(" Practice ", Some(value)).unwrap();
        drop(lib);
        let lib = Library::open(dir.path()).unwrap();
        assert_eq!(lib.tempo_presets().unwrap()[0].tempo(), value.clamped());
        assert_eq!(lib.settings().unwrap().tempo(), old);
        lib.set_tempo_preset("Practice", Some(old)).unwrap();
        assert_eq!(lib.tempo_presets().unwrap().len(), 1);
        assert!(lib.set_tempo_preset(" ", Some(old)).is_err());
        lib.set_tempo_preset("Practice", None).unwrap();
        assert!(lib.tempo_presets().unwrap().is_empty());
    }
    #[test]
    fn output_does_not_fill_missing_source_info_or_leak_into_reports() {
        let mut state = PlaybackState::default();
        assert!(state.audio_path().is_none());
        assert!(state.playback_report().is_none());
        state.current = Some(QueueItem {
            track: Track {
                format: "FLAC".into(),
                title: "private title".into(),
                path: "private track".into(),
                sample_rate: 44100,
                ..Default::default()
            }
            .into(),
            reason: String::new(),
        });
        state.output_rate = 48000;
        state.output = "private headphones".into();
        state.error = Some("private error https://example.org/secret".into());
        let path = state.audio_path().unwrap();
        assert_eq!(
            (path.source_rate, path.output_rate),
            (Some(44100), Some(48000))
        );
        assert_eq!(
            (path.source_bits, path.bitrate_kbps, path.tempo),
            (None, None, None)
        );
        let report = state.playback_report().unwrap();
        assert!(!report.contains("private") && !report.contains("secret"));
    }
}
