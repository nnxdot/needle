//! A song's shape for the seek bar: how loud each part of it is, measured once on this device
//! and kept.
use crate::{database::Library, model::Track};
use anyhow::{Result, bail};
use rodio::Source;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

/// Bump when the measuring changes, so songs are measured again.
pub const VERSION: u32 = 1;
/// How many parts a song is cut into.
pub const BINS: usize = 240;

/// A song's shape: for each of `BINS` equal parts, its loudest moment and its average
/// loudness, 0 to 255, relative to the song's own loudest part.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Waveform {
    pub version: u32,
    pub peaks: Vec<u8>,
    pub loudness: Vec<u8>,
}

impl Waveform {
    /// The parts as 0-to-1 heights, `count` of them (fewer or more than `BINS`, for a bar of
    /// any width), from the average loudness.
    pub fn heights(&self, count: usize) -> Vec<f32> {
        if self.loudness.is_empty() || count == 0 {
            return vec![];
        }
        (0..count)
            .map(|i| {
                let from = i * self.loudness.len() / count;
                let to = ((i + 1) * self.loudness.len() / count)
                    .max(from + 1)
                    .min(self.loudness.len());
                let part = &self.loudness[from..to];
                part.iter().map(|&v| v as f32).sum::<f32>() / part.len() as f32 / 255.
            })
            .collect()
    }
}

/// Measure a whole song.
pub fn measure(track: &Track) -> Result<Waveform> {
    measure_source(crate::audio_file::decode_track(track)?)
}

fn measure_source(source: impl Source<Item = f32>) -> Result<Waveform> {
    let channels = source.channels().max(1) as usize;
    let rate = source.sample_rate();
    if rate == 0 {
        bail!("No audio");
    }
    // 20 ms pieces first (the length may be unknown or a little off), then BINS parts.
    let piece = (rate as usize / 50).max(1) * channels;
    let mut pieces: Vec<(f32, f32)> = vec![];
    let (mut peak, mut sum, mut count) = (0f32, 0f32, 0usize);
    for sample in source {
        peak = peak.max(sample.abs());
        sum += sample * sample;
        count += 1;
        if count == piece {
            pieces.push((peak, (sum / count as f32).sqrt()));
            (peak, sum, count) = (0., 0., 0);
        }
    }
    if count > 0 {
        pieces.push((peak, (sum / count as f32).sqrt()));
    }
    Ok(shape(&pieces))
}

/// `BINS` parts from (peak, RMS) pieces, scaled to the loudest.
fn shape(pieces: &[(f32, f32)]) -> Waveform {
    if pieces.is_empty() {
        return Waveform {
            version: VERSION,
            ..Default::default()
        };
    }
    let mut peaks = vec![0f32; BINS];
    let mut loudness = vec![0f32; BINS];
    let mut counts = vec![0usize; BINS];
    for (i, (peak, rms)) in pieces.iter().enumerate() {
        let bin = i * BINS / pieces.len();
        peaks[bin] = peaks[bin].max(*peak);
        loudness[bin] += rms;
        counts[bin] += 1;
    }
    for (value, count) in loudness.iter_mut().zip(&counts) {
        if *count > 0 {
            *value /= *count as f32;
        }
    }
    let scale = |values: &[f32]| -> Vec<u8> {
        let top = values.iter().cloned().fold(0f32, f32::max);
        values
            .iter()
            .map(|v| {
                if top > 0. {
                    (v / top * 255.).round().clamp(0., 255.) as u8
                } else {
                    0
                }
            })
            .collect()
    };
    Waveform {
        version: VERSION,
        peaks: scale(&peaks),
        loudness: scale(&loudness),
    }
}

impl Library {
    fn waveforms_table(&self) -> Result<crate::database::PooledConnection> {
        let db = self.connection()?;
        db.execute(
            "CREATE TABLE IF NOT EXISTS waveforms(track_id TEXT PRIMARY KEY, version INTEGER NOT NULL, data TEXT NOT NULL)",
            [],
        )?;
        Ok(db)
    }

    /// A song's kept shape, if it was measured.
    pub fn waveform(&self, id: &str) -> Result<Option<Waveform>> {
        let data: Option<String> = self
            .waveforms_table()?
            .query_row(
                "SELECT data FROM waveforms WHERE track_id=? AND version=?",
                params![id, VERSION],
                |r| r.get(0),
            )
            .optional()?;
        Ok(data.and_then(|d| serde_json::from_str(&d).ok()))
    }

    pub fn save_waveform(&self, id: &str, waveform: &Waveform) -> Result<()> {
        self.waveforms_table()?.execute(
            "INSERT OR REPLACE INTO waveforms VALUES (?,?,?)",
            params![id, VERSION, serde_json::to_string(waveform)?],
        )?;
        Ok(())
    }

    /// A song's shape, measuring it now when it was not (a whole song decodes in about a
    /// second). A song that cannot be decoded keeps an empty shape, so it is not tried again.
    pub fn waveform_now(&self, track: &Track) -> Result<Waveform> {
        let empty = Waveform {
            version: VERSION,
            ..Default::default()
        };
        let kept = self.waveform(&track.id)?;
        // A server's song: measured from the whole song once it is on this device (kept, or
        // fully downloaded while it played); until then it has no shape yet, nothing is kept,
        // and it is asked again later. Nothing is fetched to measure it. An empty shape kept
        // for it before (measured from a stream still coming) is tried again.
        if track.source().is_some() {
            if let Some(found) = kept.filter(|w| !w.loudness.is_empty()) {
                return Ok(found);
            }
            return self.streamed_waveform(track, crate::sources::local_copy(track));
        }
        if let Some(found) = kept {
            return Ok(found);
        }
        let measured = measure(track).unwrap_or(empty);
        self.save_waveform(&track.id, &measured)?;
        Ok(measured)
    }
}

/// How much of a song's shape is known now (for the seek bar's style: the app shows the style's
/// waiting form, never another style).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeKnown {
    /// Nothing yet (a stream whose first part has not come).
    NotYet,
    /// The start of it, up to `PartShape::until` (a stream that downloads; it fills in).
    Partly,
    /// All of it (measured once and kept).
    Known,
    /// It cannot be known: an outside player plays it, Needle has no sound of it to measure
    /// (show the style's quiet form).
    NoSound,
}

impl ShapeKnown {
    pub fn name(self) -> &'static str {
        match self {
            ShapeKnown::NotYet => "waiting",
            ShapeKnown::Partly => "partial",
            ShapeKnown::Known => "known",
            ShapeKnown::NoSound => "none",
        }
    }
}

/// A song's shape as far as it is known: the parts not known yet are 0.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartShape {
    pub waveform: Waveform,
    pub known: Option<ShapeKnown>,
    /// How much of the song it covers, 0 to 1.
    pub until: f64,
}

/// The last shape measured from each stream's start, and how many bytes it was measured from.
static PARTS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<String, (u64, PartShape)>>,
> = std::sync::LazyLock::new(Default::default);

/// Measured again once this much more of a stream has come (or an eighth more, for a big one:
/// each measure decodes from the start).
const PART_STEP: u64 = 32 * 1024;
/// Measured again once this much more has come, when the last measure found no sound yet (only
/// the stream's header had come).
const FIRST_STEP: u64 = 8 * 1024;

/// For an MP4 (it starts with `ftyp`): how many bytes from the start hold only whole top-level
/// boxes; 0 for anything else.
fn whole_boxes(data: &[u8]) -> usize {
    if data.get(4..8) != Some(b"ftyp") {
        return 0;
    }
    let mut at = 0usize;
    while let Some(head) = data.get(at..at + 8) {
        let mut size = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as u64;
        if size == 1 {
            let Some(large) = data.get(at + 8..at + 16) else {
                break;
            };
            size = u64::from_be_bytes(large.try_into().unwrap_or([0; 8]));
        }
        // 0: to the end of the file (not known while it comes); too small: not a box.
        if size < 8 || at as u64 + size > data.len() as u64 {
            break;
        }
        at += size as usize;
    }
    at
}

/// Whether a stream's start, measured from `measured_at` bytes as `kept`, is measured again now
/// that `bytes` have come.
fn measure_again(measured_at: u64, kept: &PartShape, bytes: u64) -> bool {
    let step = if kept.known == Some(ShapeKnown::Partly) {
        PART_STEP.max(measured_at / 8)
    } else {
        FIRST_STEP
    };
    bytes >= measured_at + step
}

/// `BINS` parts of a song `length` seconds long, from the first part of it in `source` (the
/// rest stays 0), and how much of the song that covers.
fn measure_start(source: impl Source<Item = f32>, length: f64) -> (Waveform, f64) {
    let channels = source.channels().max(1) as usize;
    let rate = source.sample_rate();
    let mut pieces: Vec<(f32, f32)> = vec![];
    if rate > 0 {
        let piece = (rate as usize / 50).max(1) * channels;
        let (mut peak, mut sum, mut count) = (0f32, 0f32, 0usize);
        for sample in source {
            peak = peak.max(sample.abs());
            sum += sample * sample;
            count += 1;
            if count == piece {
                pieces.push((peak, (sum / count as f32).sqrt()));
                (peak, sum, count) = (0., 0., 0);
            }
        }
    }
    let seconds = pieces.len() as f64 * 0.02;
    let until = if length > 0. {
        (seconds / length).min(1.)
    } else {
        0.
    };
    let mut peaks = vec![0f32; BINS];
    let mut loudness = vec![0f32; BINS];
    let mut counts = vec![0usize; BINS];
    for (i, (peak, rms)) in pieces.iter().enumerate() {
        let bin = ((i as f64 * 0.02 / length.max(0.001)) * BINS as f64) as usize;
        let bin = bin.min(BINS - 1);
        peaks[bin] = peaks[bin].max(*peak);
        loudness[bin] += rms;
        counts[bin] += 1;
    }
    for (value, count) in loudness.iter_mut().zip(&counts) {
        if *count > 0 {
            *value /= *count as f32;
        }
    }
    let scale = |values: &[f32]| -> Vec<u8> {
        let top = values.iter().cloned().fold(0f32, f32::max);
        values
            .iter()
            .map(|v| {
                if top > 0. {
                    (v / top * 255.).round().clamp(0., 255.) as u8
                } else {
                    0
                }
            })
            .collect()
    };
    (
        Waveform {
            version: VERSION,
            peaks: scale(&peaks),
            loudness: scale(&loudness),
        },
        until,
    )
}

impl Library {
    /// A song's shape as far as it is known now, for the seek bar (one rule for every app): a
    /// file's or a whole stream's, measured once and kept ("known"); a stream that downloads,
    /// from the part already here ("partial": it fills in, and is kept whole once all of it has
    /// come, like a file's); nothing yet ("waiting"); an outside player's song ("none": there is
    /// no sound to measure). Measuring may take a second the first time: call it off the main
    /// thread.
    pub fn waveform_as_known(&self, track: &Track) -> Result<PartShape> {
        if matches!(
            crate::outside::kind_of(track),
            crate::outside::StreamKind::Outside(_)
        ) {
            return Ok(PartShape {
                known: Some(ShapeKnown::NoSound),
                ..Default::default()
            });
        }
        let whole = self.waveform_now(track)?;
        if !whole.loudness.is_empty() {
            return Ok(PartShape {
                waveform: whole,
                known: Some(ShapeKnown::Known),
                until: 1.,
            });
        }
        Ok(self.part_shape(track, crate::sources::partial_copy(track)))
    }

    /// The shape of the start of a stream that downloads (`part`: its file and how many bytes
    /// from its start have come).
    pub(crate) fn part_shape(
        &self,
        track: &Track,
        part: Option<(std::path::PathBuf, u64)>,
    ) -> PartShape {
        let waiting = PartShape {
            known: Some(ShapeKnown::NotYet),
            ..Default::default()
        };
        let Some((part, bytes)) = part else {
            return waiting;
        };
        if track.duration <= 0. || bytes == 0 {
            return waiting;
        }
        if let Some((measured_at, kept)) = PARTS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&track.id)
            .cloned()
            && !measure_again(measured_at, &kept, bytes)
        {
            return kept;
        }
        let Ok(mut data) = std::fs::read(&part) else {
            return waiting;
        };
        data.truncate(bytes as usize);
        // An MP4 (a fragmented one, as sources stream) ends at its last whole box: a box cut
        // short makes the decoder give up on all of it.
        let whole = whole_boxes(&data);
        if whole > 0 {
            data.truncate(whole);
        }
        let length = data.len() as u64;
        // The format the stream came as (a source's song often names none).
        let hint = Some(track.format.to_lowercase())
            .filter(|f| !f.is_empty())
            .or_else(|| crate::sources::link_format(&track.id))
            .unwrap_or_default();
        let decoder = rodio::Decoder::builder()
            .with_data(std::io::Cursor::new(data))
            .with_byte_len(length)
            .with_hint(&hint)
            .build();
        let Ok(decoder) = decoder else {
            return waiting;
        };
        let (waveform, until) = measure_start(decoder, track.duration);
        let shape = PartShape {
            waveform,
            known: Some(if until > 0. {
                ShapeKnown::Partly
            } else {
                ShapeKnown::NotYet
            }),
            until,
        };
        let mut parts = PARTS.lock().unwrap_or_else(|e| e.into_inner());
        if parts.len() > 50 {
            parts.clear();
        }
        parts.insert(track.id.clone(), (bytes, shape.clone()));
        shape
    }

    /// A server's song's shape from `file`, its whole song on this device; none yet (and
    /// nothing kept) while there is no such file.
    pub(crate) fn streamed_waveform(
        &self,
        track: &Track,
        file: Option<std::path::PathBuf>,
    ) -> Result<Waveform> {
        let empty = Waveform {
            version: VERSION,
            ..Default::default()
        };
        let Some(file) = file else {
            return Ok(empty);
        };
        let measured = crate::audio_file::decode(&file)
            .and_then(measure_source)
            .unwrap_or(empty);
        self.save_waveform(&track.id, &measured)?;
        Ok(measured)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_song_is_measured_once_it_is_here() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("data")).unwrap();
        let music = dir.path().join("music");
        crate::demo::create(&music).unwrap();
        let file = std::fs::read_dir(&music)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| p.is_file())
            .unwrap();
        let track = Track {
            id: "server-song".into(),
            path: format!("{}subsonic/abc", crate::sources::SCHEME),
            ..Default::default()
        };
        // Still coming: no shape, and none kept, so it is asked again.
        assert!(
            library
                .streamed_waveform(&track, None)
                .unwrap()
                .loudness
                .is_empty()
        );
        assert!(library.waveform(&track.id).unwrap().is_none());
        // An empty shape kept by an older Needle is no reason to stop asking.
        library
            .save_waveform(
                &track.id,
                &Waveform {
                    version: VERSION,
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(library.waveform_now(&track).unwrap().loudness.is_empty());
        // Here: measured, and kept.
        let measured = library.streamed_waveform(&track, Some(file)).unwrap();
        assert_eq!(measured.loudness.len(), BINS);
        assert_eq!(library.waveform_now(&track).unwrap(), measured);
    }

    #[test]
    fn shapes_scale_to_the_loudest_part() {
        let quiet_then_loud: Vec<(f32, f32)> = (0..BINS * 2)
            .map(|i| if i < BINS { (0.1, 0.05) } else { (0.8, 0.4) })
            .collect();
        let w = shape(&quiet_then_loud);
        assert_eq!(w.peaks.len(), BINS);
        assert_eq!(w.loudness[BINS - 1], 255);
        assert_eq!(w.loudness[0], 32);
        let h = w.heights(4);
        assert_eq!(h.len(), 4);
        assert!(h[0] < 0.2 && h[3] > 0.99);
        assert!(shape(&[]).loudness.is_empty());
    }

    #[test]
    fn a_tone_file_is_measured_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("data")).unwrap();
        let path = dir.path().join("tone.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 8000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        // One quiet second, then one loud one.
        for i in 0..16_000 {
            let level = if i < 8000 { 2000. } else { 20_000. };
            writer
                .write_sample((level * (i as f32 * 0.3).sin()) as i16)
                .unwrap();
        }
        writer.finalize().unwrap();
        let track = Track {
            id: "t".into(),
            path: path.to_string_lossy().into(),
            duration: 2.,
            ..Default::default()
        };
        let w = library.waveform_now(&track).unwrap();
        assert!(
            w.loudness[10] < 40 && w.loudness[BINS - 10] > 200,
            "{:?}",
            &w.loudness[..12]
        );
        assert_eq!(library.waveform("t").unwrap(), Some(w));
    }

    /// The start of a song (10 s of a 20 s song) gives the first half of its shape; the rest
    /// is not known yet (0).
    #[test]
    fn a_streams_start_gives_part_of_its_shape() {
        let rate = 8000;
        let samples: Vec<f32> = (0..rate * 10)
            .map(|i| ((i as f32) * 0.05).sin() * 0.5)
            .collect();
        let source = rodio::buffer::SamplesBuffer::new(1, rate as u32, samples);
        let (shape, until) = measure_start(source, 20.);
        assert!((until - 0.5).abs() < 0.01, "{until}");
        assert!(shape.loudness[..BINS / 2 - 2].iter().all(|&v| v > 0));
        assert!(shape.loudness[BINS / 2 + 1..].iter().all(|&v| v == 0));
        assert_eq!(ShapeKnown::Partly.name(), "partial");
    }
}
