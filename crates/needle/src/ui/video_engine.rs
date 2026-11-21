//! A music video's picture on Windows: Media Foundation reads the picture-only fragmented MP4
//! from its link in byte ranges (with the link's headers), decodes it on the graphics card (or
//! in software when the card cannot), and hands BGRA frames to the window, in time with
//! Needle's playback clock (`video_ui.rs` chooses which frame shows).
//!
//! - Reading: 1 MB parts, asked for as Media Foundation reads, and the next three ahead on two
//!   connections; at most 32 parts kept; a part being fetched is never asked for twice; a
//!   failed part stops the reader (no storm of requests); at most twice the file's parts (the farthest from where it reads go first). A part refused (401/403/410) or
//!   a link past its time: a fresh link from the core; the core gives one after a refusal, and a
//!   second refusal ends the picture in its words (the sound plays on).
//! - Time: Media Foundation gives each frame the file's own time and applies neither the edit
//!   list nor the B-frame delay, so every frame would come 1 to 3 frames late; the offset is read
//!   from the file (`start_offset`) and taken off.
//! - Decoding runs on a thread of its own, a few frames ahead (a queue of 4); it never touches
//!   the sound. A seek drops what was queued; the window holds the last frame until a right one
//!   comes.
use needle_core::video::PictureLink;
use std::{
    collections::HashMap,
    ffi::c_void,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender, SyncSender, TrySendError},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_NOTIMPL, HMODULE, S_FALSE, S_OK, STG_E_ACCESSDENIED},
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1},
            Direct3D11::{
                D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device, ID3D11Multithread,
            },
        },
        Media::MediaFoundation::*,
        System::Com::{
            COINIT_MULTITHREADED, CoInitializeEx, ISequentialStream_Impl, IStream, IStream_Impl,
            LOCKTYPE, STATFLAG, STATSTG, STGC, STGTY_STREAM, STREAM_SEEK, STREAM_SEEK_CUR,
            STREAM_SEEK_END, STREAM_SEEK_SET, StructuredStorage::PROPVARIANT,
        },
    },
    core::{GUID, Interface, w},
};
use windows_core::{HRESULT, Ref, implement};

/// One part of the file (one request): about 2 s of a 1080p picture. A streaming service sends
/// each answer at little more than the picture's own rate: a larger part makes the start and a
/// seek wait longer.
const PART: u64 = 1024 * 1024;
/// Parts kept (32 MB).
const KEPT: usize = 32;
/// Read-ahead connections, each one part at a time (together faster than one).
const AHEAD_READERS: usize = 2;
/// Requests for picture parts since the app started (for the test run's count).
pub static REQUESTS: AtomicU64 = AtomicU64::new(0);
/// Parts read ahead of the one Media Foundation asks for.
const AHEAD: u64 = 3;
/// Decoded frames waiting for their time.
const QUEUE: usize = 4;
/// The most lines a frame keeps (a larger picture is scaled down to this).
const MAX_LINES: u32 = 1080;

/// Whether this PC can decode a picture at all (Media Foundation is there: not on Windows "N"
/// without the Media Feature Pack).
pub fn available() -> bool {
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE).is_ok() })
}

/// A frame for the window.
pub struct Frame {
    /// Seconds into the video (the edit-list offset taken off).
    pub pts: f64,
    /// The seek it belongs to.
    pub generation: u64,
    pub image: Arc<gpui::RenderImage>,
    /// Its width (the test dump reads the frame's own number from it).
    #[cfg_attr(not(debug_assertions), allow(dead_code))]
    pub width: u32,
}

/// What the engine tells the window.
pub enum Note {
    Opened {
        width: u32,
        height: u32,
        hardware: bool,
        /// The link given to the first frame decoded.
        first_frame: Duration,
    },
    /// The picture cannot go on; the sound plays. The line is for the listener.
    Failed(Failure),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// This PC has no decoder for it.
    NoDecoder,
    /// The picture link was refused twice (the source's sentence when it gave one).
    Refused(String),
    /// The server could not be reached.
    Network,
}

enum Command {
    Seek(f64, u64),
}

/// A fresh picture link (`refused`: the old one was refused), from the core on another thread.
pub type Refresh = Arc<dyn Fn(bool) -> Result<PictureLink, String> + Send + Sync>;

/// The picture of one video. Dropping it stops the decoder thread (it ends at its next step).
pub struct Engine {
    commands: Sender<Command>,
    pub frames: Receiver<Frame>,
    pub notes: Receiver<Note>,
    stop: Arc<AtomicBool>,
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Engine {
    /// Start reading `link` and decoding from `start_at` seconds.
    pub fn start(link: PictureLink, refresh: Refresh, start_at: f64, generation: u64) -> Self {
        let (commands, command_rx) = mpsc::channel();
        let (frame_tx, frames) = mpsc::sync_channel(QUEUE);
        let (note_tx, notes) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let halt = stop.clone();
        std::thread::Builder::new()
            .name("video-picture".into())
            .spawn(move || {
                let failure = unsafe {
                    run(
                        link,
                        refresh,
                        start_at,
                        generation,
                        &frame_tx,
                        &command_rx,
                        &note_tx,
                        &halt,
                    )
                };
                if let Err(failure) = failure
                    && !halt.load(Ordering::SeqCst)
                {
                    let _ = note_tx.send(Note::Failed(failure));
                }
            })
            .ok();
        Self {
            commands,
            frames,
            notes,
            stop,
        }
    }

    /// What moves the picture to a new place, for the clock's listener (another thread).
    pub fn seeker(&self) -> Seeker {
        Seeker(self.commands.clone())
    }
}

/// Moves a picture to a new place: frames of older seeks are dropped.
#[derive(Clone)]
pub struct Seeker(Sender<Command>);

impl Seeker {
    pub fn seek(&self, at: f64, generation: u64) {
        let _ = self.0.send(Command::Seek(at, generation));
    }
}

// ---- Reading the link in parts -----------------------------------------------------------

struct Ranged {
    client: reqwest::blocking::Client,
    link: Mutex<PictureLink>,
    refresh: Refresh,
    /// Refusals told to the core.
    refreshed: AtomicU64,
    /// The file's own length on the server.
    length: u64,
    /// An index made from the file's segment list, read after its end (see `made_index`).
    tail: Vec<u8>,
    parts: Mutex<HashMap<u64, Arc<Vec<u8>>>>,
    /// Parts being fetched now: another reader waits for them instead of asking again.
    fetching: Mutex<std::collections::HashSet<u64>>,
    fetched: std::sync::Condvar,
    /// The part last asked for (what to keep near).
    near: AtomicU64,
    ahead: Mutex<Option<SyncSender<u64>>>,
    /// Once set, nothing more is asked: every read fails at once (Media Foundation may read
    /// again and again after a failed read).
    failed: Mutex<Option<Failure>>,
    /// Requests for this picture (at most `most_requests`).
    asked: AtomicU64,
    stop: Arc<AtomicBool>,
}

impl Ranged {
    fn open(
        link: PictureLink,
        refresh: Refresh,
        stop: Arc<AtomicBool>,
    ) -> Result<Arc<Self>, Failure> {
        let client = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(45))
            .build()
            .map_err(|_| Failure::Network)?;
        let mut this = Self {
            client,
            link: Mutex::new(link),
            refresh,
            refreshed: AtomicU64::new(0),
            length: 0,
            tail: vec![],
            parts: Mutex::new(HashMap::new()),
            fetching: Mutex::new(Default::default()),
            fetched: std::sync::Condvar::new(),
            near: AtomicU64::new(0),
            ahead: Mutex::new(None),
            failed: Mutex::new(None),
            asked: AtomicU64::new(0),
            stop,
        };
        let (first, length) = this.fetch(0)?;
        this.length = length.max(first.len() as u64);
        this.tail = made_index(&first, this.length).unwrap_or_default();
        this.parts.lock().unwrap().insert(0, Arc::new(first));
        let this = Arc::new(this);
        // The read-ahead: each reader one part at a time, on a thread of its own.
        let (tx, rx) = mpsc::sync_channel::<u64>(8);
        *this.ahead.lock().unwrap() = Some(tx);
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..AHEAD_READERS {
            let (weak, rx) = (Arc::downgrade(&this), rx.clone());
            std::thread::Builder::new()
                .name("video-ahead".into())
                .spawn(move || {
                    loop {
                        let Ok(index) = rx.lock().unwrap().recv() else {
                            return;
                        };
                        let Some(file) = weak.upgrade() else { return };
                        if file.stop.load(Ordering::SeqCst) {
                            return;
                        }
                        // One another reader has, or has asked for: the next one instead.
                        let free = !file.parts.lock().unwrap().contains_key(&index)
                            && !file.fetching.lock().unwrap().contains(&index);
                        if free {
                            let _ = file.part(index);
                        }
                    }
                })
                .ok();
        }
        Ok(this)
    }

    fn expired(link: &PictureLink) -> bool {
        link.expires_at
            .is_some_and(|at| chrono::Utc::now().timestamp() >= at - 10)
    }

    /// A new link from the core: past its time, or `refused` (the core gives one fresh link
    /// after a refusal; at the second it says so in its own words).
    fn renew(&self, refused: bool) -> Result<(), Failure> {
        if refused {
            self.refreshed.fetch_add(1, Ordering::SeqCst);
        }
        match (self.refresh)(refused) {
            Ok(link) => {
                *self.link.lock().unwrap() = link;
                Ok(())
            }
            Err(line) => Err(Failure::Refused(line)),
        }
    }

    /// The most requests one picture may make: twice its parts, and 10 (a seek, a renewal).
    fn most_requests(&self) -> u64 {
        if self.length == 0 {
            return 10;
        }
        self.length.div_ceil(PART) * 2 + 10
    }

    /// One part: (its bytes, the whole length). A failure is kept: nothing more is asked.
    fn fetch(&self, index: u64) -> Result<(Vec<u8>, u64), Failure> {
        let result = self.fetch_once(index);
        if let Err(failure) = &result
            && !self.stop.load(Ordering::SeqCst)
        {
            self.failed.lock().unwrap().get_or_insert(failure.clone());
        }
        result
    }

    fn fetch_once(&self, index: u64) -> Result<(Vec<u8>, u64), Failure> {
        let start = index * PART;
        let mut tries = 0;
        let mut got: Vec<u8> = vec![];
        loop {
            if self.stop.load(Ordering::SeqCst) {
                return Err(Failure::Network);
            }
            if let Some(failure) = self.failed.lock().unwrap().clone() {
                return Err(failure);
            }
            if self.asked.fetch_add(1, Ordering::SeqCst) >= self.most_requests() {
                needle_core::logfile::info(
                    "A video's picture asked for more parts than it has: it stops (the sound plays on)",
                );
                return Err(Failure::Refused(
                    "The video's picture cannot load now. The sound plays.".into(),
                ));
            }
            tries += 1;
            if Self::expired(&self.link.lock().unwrap()) {
                self.renew(false)?;
            }
            let link = self.link.lock().unwrap().clone();
            let end = if self.length > 0 {
                (start + PART).min(self.length) - 1
            } else {
                start + PART - 1
            };
            // After a short answer: the rest of the part.
            let from = start + got.len() as u64;
            let mut request = self
                .client
                .get(&link.url)
                .header("Range", format!("bytes={from}-{end}"));
            for (name, value) in &link.headers {
                if !name.eq_ignore_ascii_case("range") && !name.eq_ignore_ascii_case("host") {
                    request = request.header(name.as_str(), value.as_str());
                }
            }
            REQUESTS.fetch_add(1, Ordering::Relaxed);
            let response = match request.send() {
                Ok(response) => response,
                Err(error) => {
                    needle_core::logfile::info(format!(
                        "A video's picture part: the connection failed ({})",
                        if error.is_timeout() {
                            "it took too long"
                        } else if error.is_connect() {
                            "no connection"
                        } else {
                            "the answer broke off"
                        }
                    ));
                    if tries < 3 {
                        continue;
                    }
                    return Err(Failure::Network);
                }
            };
            let status = response.status().as_u16();
            if status != 206 {
                needle_core::logfile::info(format!(
                    "A video's picture part: the server answered {status}"
                ));
            }
            if status == 401 || status == 403 || status == 410 {
                self.renew(true)?;
                continue;
            }
            if status != 206 && status != 200 {
                if tries < 3 && (status == 429 || status >= 500) {
                    continue;
                }
                return Err(Failure::Refused(format!(
                    "The video's picture cannot load (its server answered {status}). The sound plays."
                )));
            }
            let total = response
                .headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.rsplit('/').next())
                .and_then(|t| t.parse::<u64>().ok());
            let Ok(bytes) = response.bytes() else {
                needle_core::logfile::info("A video's picture part: the answer broke off");
                if tries < 3 {
                    continue;
                }
                return Err(Failure::Network);
            };
            // A server that ignored the range: keep only this part.
            if status == 200 {
                let total = bytes.len() as u64;
                let from = start.min(total) as usize;
                let to = (start + PART).min(total) as usize;
                return Ok((bytes[from..to].to_vec(), total));
            }
            if bytes.is_empty() {
                return Err(Failure::Network);
            }
            got.extend_from_slice(&bytes);
            let total = total.unwrap_or(0);
            let wanted = if total > 0 {
                (start + PART).min(total) - start
            } else {
                PART
            };
            // A short answer (fewer bytes than asked, before the end): ask for the rest.
            if (got.len() as u64) < wanted && total > 0 {
                needle_core::logfile::info(format!(
                    "A video's picture part came short ({} of {wanted} bytes): asking for the rest",
                    got.len()
                ));
                continue;
            }
            return Ok((got, total));
        }
    }

    fn part(&self, index: u64) -> Result<Arc<Vec<u8>>, Failure> {
        loop {
            if let Some(found) = self.parts.lock().unwrap().get(&index) {
                return Ok(found.clone());
            }
            if let Some(failure) = self.failed.lock().unwrap().clone() {
                return Err(failure);
            }
            let mut fetching = self.fetching.lock().unwrap();
            if fetching.contains(&index) {
                // Another reader asks for it now: wait for that answer.
                let _ = self
                    .fetched
                    .wait_timeout(fetching, Duration::from_millis(200))
                    .unwrap();
                if self.stop.load(Ordering::SeqCst) {
                    return Err(Failure::Network);
                }
                continue;
            }
            fetching.insert(index);
            break;
        }
        let result = self.fetch(index);
        self.fetching.lock().unwrap().remove(&index);
        self.fetched.notify_all();
        let (bytes, _) = result?;
        let bytes = Arc::new(bytes);
        let mut parts = self.parts.lock().unwrap();
        parts.insert(index, bytes.clone());
        // Keep the parts nearest to where it reads.
        if parts.len() > KEPT {
            let near = self.near.load(Ordering::Relaxed) as i64;
            if let Some(far) = parts
                .keys()
                .copied()
                .max_by_key(|k| (*k as i64 - near).abs())
            {
                parts.remove(&far);
            }
        }
        Ok(bytes)
    }

    /// The length the decoder sees: the file and the index after it.
    fn total(&self) -> u64 {
        self.length + self.tail.len() as u64
    }

    fn read_at(&self, at: u64, out: &mut [u8]) -> Result<usize, Failure> {
        if let Some(failure) = self.failed.lock().unwrap().clone() {
            return Err(failure);
        }
        let mut done = 0;
        while done < out.len() && at + (done as u64) < self.total() {
            let pos = at + done as u64;
            if pos >= self.length {
                let inside = (pos - self.length) as usize;
                let n = (self.tail.len() - inside).min(out.len() - done);
                out[done..done + n].copy_from_slice(&self.tail[inside..inside + n]);
                done += n;
                continue;
            }
            let index = pos / PART;
            self.near.store(index, Ordering::Relaxed);
            let part = self.part(index)?;
            let inside = (pos % PART) as usize;
            if inside >= part.len() {
                break;
            }
            let n = (part.len() - inside).min(out.len() - done);
            out[done..done + n].copy_from_slice(&part[inside..inside + n]);
            done += n;
            // The next parts, before they are asked for.
            if let Some(ahead) = self.ahead.lock().unwrap().as_ref() {
                let last = self.length.div_ceil(PART);
                for next in index + 1..(index + 1 + AHEAD).min(last) {
                    if !self.parts.lock().unwrap().contains_key(&next)
                        && !self.fetching.lock().unwrap().contains(&next)
                    {
                        let _ = ahead.try_send(next);
                    }
                }
            }
        }
        Ok(done)
    }
}

#[implement(IStream)]
struct HttpStream {
    file: Arc<Ranged>,
    at: Mutex<u64>,
}

impl ISequentialStream_Impl for HttpStream_Impl {
    fn Read(&self, pv: *mut c_void, cb: u32, pcbread: *mut u32) -> HRESULT {
        let mut at = self.at.lock().unwrap();
        // SAFETY: Media Foundation gives a buffer of `cb` bytes.
        let out = unsafe { std::slice::from_raw_parts_mut(pv as *mut u8, cb as usize) };
        match self.file.read_at(*at, out) {
            Ok(n) => {
                *at += n as u64;
                if !pcbread.is_null() {
                    // SAFETY: a pointer to a u32 it gave.
                    unsafe { *pcbread = n as u32 };
                }
                if n < cb as usize { S_FALSE } else { S_OK }
            }
            Err(failure) => {
                *self.file.failed.lock().unwrap() = Some(failure);
                E_FAIL
            }
        }
    }

    fn Write(&self, _: *const c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}

impl IStream_Impl for HttpStream_Impl {
    fn Seek(&self, mv: i64, origin: STREAM_SEEK, new: *mut u64) -> windows_core::Result<()> {
        let mut at = self.at.lock().unwrap();
        let base = match origin {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => *at as i64,
            STREAM_SEEK_END => self.file.total() as i64,
            _ => return Err(E_FAIL.into()),
        };
        *at = (base + mv).max(0) as u64;
        if !new.is_null() {
            // SAFETY: a pointer to a u64 it gave.
            unsafe { *new = *at };
        }
        Ok(())
    }
    fn SetSize(&self, _: u64) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn CopyTo(
        &self,
        _: Ref<'_, IStream>,
        _: u64,
        _: *mut u64,
        _: *mut u64,
    ) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Commit(&self, _: &STGC) -> windows_core::Result<()> {
        Ok(())
    }
    fn Revert(&self) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Stat(&self, stat: *mut STATSTG, _: &STATFLAG) -> windows_core::Result<()> {
        // SAFETY: a pointer to a STATSTG it gave.
        unsafe {
            *stat = STATSTG {
                r#type: STGTY_STREAM.0 as u32,
                cbSize: self.file.total(),
                ..Default::default()
            };
        }
        Ok(())
    }
    fn Clone(&self) -> windows_core::Result<IStream> {
        Err(E_NOTIMPL.into())
    }
}

// ---- The start offset ----------------------------------------------------------------------

fn be32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn be64(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(data.get(at..at + 8)?.try_into().ok()?))
}

/// The boxes in `data`, each its kind and body (a box cut off at the end: what there is of it).
fn boxes(data: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = vec![];
    let mut at = 0usize;
    while at + 8 <= data.len() {
        let size = be32(data, at).unwrap_or(0) as usize;
        let mut kind = [0u8; 4];
        kind.copy_from_slice(&data[at + 4..at + 8]);
        let (head, size) = match size {
            1 => (16, be64(data, at + 8).unwrap_or(0) as usize),
            0 => (8, data.len() - at),
            n => (8, n),
        };
        if size < head || at + size > data.len() {
            out.push((kind, &data[(at + head).min(data.len())..]));
            break;
        }
        out.push((kind, &data[at + head..at + size]));
        at += size;
    }
    out
}

fn child<'a>(data: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(data)
        .into_iter()
        .find(|(k, _)| k == name)
        .map(|(_, b)| b)
}

/// Where the picture's own time 0 is, in seconds of the file's time: Media Foundation gives each
/// frame the file's time and applies neither of these, so every frame would come 1 to 3 frames
/// late.
/// - The edit list (`moov/trak/edts/elst`): the media time its first entry starts at.
/// - Without one: the first fragment's B-frame delay (`moof/traf`: the earliest time a frame
///   of its first run is shown, from `tfdt` and the run's composition offsets).
///
/// 0 when the file says neither.
pub fn start_offset(bytes: &[u8]) -> f64 {
    let Some(moov) = child(bytes, b"moov") else {
        return 0.;
    };
    let Some((trak, scale)) = boxes(moov).into_iter().find_map(|(kind, trak)| {
        let mdia = child(trak, b"mdia").filter(|_| &kind == b"trak")?;
        let hdlr = child(mdia, b"hdlr")?;
        if hdlr.get(8..12) != Some(b"vide") {
            return None;
        }
        let mdhd = child(mdia, b"mdhd")?;
        let scale = be32(mdhd, if mdhd.first() == Some(&1) { 20 } else { 12 })?;
        (scale > 0).then_some((trak, scale as f64))
    }) else {
        return 0.;
    };
    if let Some(elst) = child(trak, b"edts").and_then(|e| child(e, b"elst"))
        && be32(elst, 4).unwrap_or(0) > 0
    {
        let media_time = if elst.first() == Some(&1) {
            be64(elst, 16).map(|t| t as i64)
        } else {
            be32(elst, 12).map(|t| t as i32 as i64)
        };
        return media_time
            .filter(|t| *t > 0)
            .map_or(0., |t| t as f64 / scale);
    }
    first_fragment_delay(bytes).map_or(0., |ticks| ticks as f64 / scale)
}

/// The earliest time (in the track's ticks) a frame of the first fragment's first run is shown,
/// less the fragment's decode start: the B-frame delay.
fn first_fragment_delay(bytes: &[u8]) -> Option<i64> {
    let moof = child(bytes, b"moof")?;
    let traf = child(moof, b"traf")?;
    let tfhd = child(traf, b"tfhd")?;
    let tfhd_flags = be32(tfhd, 0)? & 0xFF_FFFF;
    // tfhd: track id, then the fields its flags say, in this order.
    let mut at = 8;
    for (flag, size) in [(0x1, 8), (0x2, 4)] {
        if tfhd_flags & flag != 0 {
            at += size;
        }
    }
    let default_duration = (tfhd_flags & 0x8 != 0).then(|| be32(tfhd, at)).flatten();
    let trun = child(traf, b"trun")?;
    let head = be32(trun, 0)?;
    let (version, flags) = (head >> 24, head & 0xFF_FFFF);
    if flags & 0x800 == 0 {
        return None;
    }
    let count = be32(trun, 4)? as usize;
    let mut at = 8;
    if flags & 0x1 != 0 {
        at += 4;
    }
    if flags & 0x4 != 0 {
        at += 4;
    }
    let mut decode = 0i64;
    let mut earliest = i64::MAX;
    for _ in 0..count.min(512) {
        let mut duration = default_duration.unwrap_or(0) as i64;
        if flags & 0x100 != 0 {
            duration = be32(trun, at)? as i64;
            at += 4;
        }
        if flags & 0x200 != 0 {
            at += 4;
        }
        if flags & 0x400 != 0 {
            at += 4;
        }
        let raw = be32(trun, at)?;
        at += 4;
        let offset = if version == 1 {
            raw as i32 as i64
        } else {
            raw as i64
        };
        earliest = earliest.min(decode + offset);
        decode += duration;
    }
    (earliest != i64::MAX && earliest > 0).then_some(earliest)
}

/// An index for a fragmented file that has none at its end (`mfra`, as a streaming service's
/// files have none), made from its segment list (`sidx`, near the start). Without one, Media
/// Foundation finds a place by reading every fragment up to it: a seek on a slow server waits
/// for all of them. `None` when the file has no plain segment list in its first part.
pub fn made_index(first: &[u8], length: u64) -> Option<Vec<u8>> {
    // The segment list's place in the file (its end is where its offsets start).
    let mut at = 0usize;
    let mut found = None;
    while at + 8 <= first.len() {
        let size = be32(first, at)? as usize;
        if size < 8 {
            return None;
        }
        if &first[at + 4..at + 8] == b"sidx" {
            found = Some((at, size));
            break;
        }
        if &first[at + 4..at + 8] == b"moof" {
            return None;
        }
        at += size;
    }
    let (at, size) = found?;
    let sidx = first.get(at + 8..at + size)?;
    let version = *sidx.first()?;
    let track = be32(sidx, 4)?;
    let scale = be32(sidx, 8)? as u64;
    let (mut time, first_offset, mut pos) = if version == 0 {
        (be32(sidx, 12)? as u64, be32(sidx, 16)? as u64, 20)
    } else {
        (be64(sidx, 12)?, be64(sidx, 20)?, 28)
    };
    let count = u16::from_be_bytes(sidx.get(pos + 2..pos + 4)?.try_into().ok()?) as usize;
    pos += 4;
    if scale == 0 || count == 0 {
        return None;
    }
    let mut offset = (at + size) as u64 + first_offset;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let reference = be32(sidx, pos)?;
        let duration = be32(sidx, pos + 4)? as u64;
        pos += 12;
        // A list of lists: not read here.
        if reference >> 31 != 0 {
            return None;
        }
        if offset >= length {
            break;
        }
        entries.push((time, offset));
        time += duration;
        offset += (reference & 0x7FFF_FFFF) as u64;
    }
    let mut tfra = vec![1, 0, 0, 0];
    tfra.extend_from_slice(&track.to_be_bytes());
    // One byte each for the fragment's track, run and sample number.
    tfra.extend_from_slice(&0u32.to_be_bytes());
    tfra.extend_from_slice(&(entries.len() as u32).to_be_bytes());
    for (time, offset) in &entries {
        tfra.extend_from_slice(&time.to_be_bytes());
        tfra.extend_from_slice(&offset.to_be_bytes());
        tfra.extend_from_slice(&[1, 1, 1]);
    }
    let boxed = |kind: &[u8; 4], body: &[u8]| {
        let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    };
    let tfra = boxed(b"tfra", &tfra);
    let whole = (8 + tfra.len() + 16) as u32;
    let mut mfro = vec![0, 0, 0, 0];
    mfro.extend_from_slice(&whole.to_be_bytes());
    Some(boxed(b"mfra", &[tfra, boxed(b"mfro", &mfro)].concat()))
}

// ---- Decoding ------------------------------------------------------------------------------

unsafe fn d3d_manager() -> windows::core::Result<IMFDXGIDeviceManager> {
    unsafe {
        let mut device: Option<ID3D11Device> = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
        let device = device.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        let _ = device
            .cast::<ID3D11Multithread>()?
            .SetMultithreadProtected(true);
        let mut token = 0u32;
        let mut manager: Option<IMFDXGIDeviceManager> = None;
        MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
        let manager = manager.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        manager.ResetDevice(&device, token)?;
        Ok(manager)
    }
}

/// A source reader for the picture, asking for BGRA: on the graphics card when `hardware`.
unsafe fn reader(
    stream: &IMFByteStream,
    hardware: bool,
) -> windows::core::Result<(IMFSourceReader, u32, u32)> {
    unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 4)?;
        let attrs = attrs.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        if hardware {
            attrs.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &d3d_manager()?)?;
            attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
        } else {
            attrs.SetUINT32(&MF_SOURCE_READER_DISABLE_DXVA, 1)?;
        }
        attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
        let reader = MFCreateSourceReaderFromByteStream(stream, &attrs)?;
        let video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        reader.SetStreamSelection(video, true)?;
        let wanted = MFCreateMediaType()?;
        wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        // 1080 lines at most: each frame crosses to the window through the processor, and a
        // larger one costs more than it shows (Media Foundation's video processor scales it).
        if let Ok(native) = reader.GetNativeMediaType(video, 0)
            && let Ok(size) = native.GetUINT64(&MF_MT_FRAME_SIZE)
        {
            let (w, h) = ((size >> 32) as u32, size as u32);
            if h > MAX_LINES && w > 0 {
                let scaled_w = ((w as u64 * MAX_LINES as u64 / h as u64) as u32) & !1;
                wanted.SetUINT64(
                    &MF_MT_FRAME_SIZE,
                    ((scaled_w as u64) << 32) | MAX_LINES as u64,
                )?;
            }
        }
        reader.SetCurrentMediaType(video, None, &wanted)?;
        let current = reader.GetCurrentMediaType(video)?;
        let size = current.GetUINT64(&MF_MT_FRAME_SIZE)?;
        Ok((reader, (size >> 32) as u32, size as u32))
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn run(
    link: PictureLink,
    refresh: Refresh,
    start_at: f64,
    first_generation: u64,
    frames: &SyncSender<Frame>,
    commands: &Receiver<Command>,
    notes: &Sender<Note>,
    stop: &Arc<AtomicBool>,
) -> Result<(), Failure> {
    unsafe {
        let began = Instant::now();
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|_| Failure::NoDecoder)?;
        MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|_| Failure::NoDecoder)?;
        let file = Ranged::open(link, refresh, stop.clone())?;
        let offset = file
            .parts
            .lock()
            .unwrap()
            .get(&0)
            .map(|first| start_offset(first))
            .unwrap_or(0.);
        let istream: IStream = HttpStream {
            file: file.clone(),
            at: Mutex::new(0),
        }
        .into();
        let stream = MFCreateMFByteStreamOnStream(&istream).map_err(|_| Failure::NoDecoder)?;
        if let Ok(attrs) = stream.cast::<IMFAttributes>() {
            let _ = attrs.SetString(&MF_BYTESTREAM_CONTENT_TYPE, w!("video/mp4"));
        }
        let network_or =
            |fallback: Failure| file.failed.lock().unwrap().clone().unwrap_or(fallback);
        // The graphics card first; software when it cannot.
        let (reader, width, height, hardware) = match reader(&stream, true) {
            Ok((r, w, h)) => (r, w, h, true),
            Err(_) => {
                let _ = stream.SetCurrentPosition(0);
                match reader(&stream, false) {
                    Ok((r, w, h)) => (r, w, h, false),
                    Err(_) => return Err(network_or(Failure::NoDecoder)),
                }
            }
        };
        let video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let mut generation = first_generation;
        // Frames before this are decoded only to reach it (a seek lands on the keyframe before).
        let mut skip_before = -1.0f64;
        // A seek: false when the place is past the picture (it waits for another seek). It
        // fails only when the file could not be read.
        let seek = |at: f64, skip: &mut f64| -> Result<bool, Failure> {
            *skip = at - 0.02;
            let media = ((at + offset).max(0.) * 1e7) as i64;
            match reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(media)) {
                Ok(()) => Ok(true),
                Err(_) => match file.failed.lock().unwrap().clone() {
                    Some(failure) => Err(failure),
                    None => Ok(false),
                },
            }
        };
        let mut at_end = false;
        if start_at > 0.1 {
            at_end = !seek(start_at, &mut skip_before)?;
        }
        let mut opened = false;
        'reading: loop {
            if stop.load(Ordering::SeqCst) {
                return Ok(());
            }
            if let Some(failure) = file.failed.lock().unwrap().clone() {
                return Err(failure);
            }
            while let Ok(Command::Seek(at, new)) = commands.try_recv() {
                generation = new;
                at_end = !seek(at, &mut skip_before)?;
            }
            if at_end {
                // At the end: wait for a seek (or the end of the video).
                loop {
                    if stop.load(Ordering::SeqCst) {
                        return Ok(());
                    }
                    match commands.recv_timeout(Duration::from_millis(100)) {
                        Ok(Command::Seek(at, new)) => {
                            generation = new;
                            at_end = !seek(at, &mut skip_before)?;
                            continue 'reading;
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(_) => return Ok(()),
                    }
                }
            }
            let mut flags = 0u32;
            let mut stamp = 0i64;
            let mut sample: Option<IMFSample> = None;
            if reader
                .ReadSample(
                    video,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut stamp),
                    Some(&mut sample),
                )
                .is_err()
            {
                return Err(network_or(Failure::NoDecoder));
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                at_end = true;
                continue;
            }
            let Some(sample) = sample else { continue };
            let pts = stamp as f64 / 1e7 - offset;
            if pts < skip_before {
                continue;
            }
            let Ok(buffer) = sample.GetBufferByIndex(0) else {
                continue;
            };
            let Ok(two_d) = buffer.cast::<IMF2DBuffer>() else {
                continue;
            };
            let mut scan0 = std::ptr::null_mut();
            let mut pitch = 0i32;
            if two_d.Lock2D(&mut scan0, &mut pitch).is_err() {
                continue;
            }
            let row = width as usize * 4;
            let mut bgra = vec![0u8; row * height as usize];
            for y in 0..height as usize {
                let from = scan0.offset(y as isize * pitch as isize);
                std::ptr::copy_nonoverlapping(from, bgra[y * row..].as_mut_ptr(), row);
            }
            let _ = two_d.Unlock2D();
            // RGB32's fourth byte is not alpha; GPUI would draw the picture see-through.
            for p in bgra.as_chunks_mut::<4>().0 {
                p[3] = 255;
            }
            let Some(picture) = image::RgbaImage::from_raw(width, height, bgra) else {
                continue;
            };
            let image = Arc::new(gpui::RenderImage::new(vec![image::Frame::new(picture)]));
            if !opened {
                opened = true;
                let _ = notes.send(Note::Opened {
                    width,
                    height,
                    hardware,
                    first_frame: began.elapsed(),
                });
            }
            let mut frame = Frame {
                pts,
                generation,
                image,
                width,
            };
            // Wait for room, still listening for a seek and the stop.
            loop {
                if stop.load(Ordering::SeqCst) {
                    return Ok(());
                }
                match frames.try_send(frame) {
                    Ok(()) => break,
                    Err(TrySendError::Disconnected(_)) => return Ok(()),
                    Err(TrySendError::Full(back)) => {
                        frame = back;
                        if let Ok(Command::Seek(at, new)) =
                            commands.recv_timeout(Duration::from_millis(5))
                        {
                            generation = new;
                            at_end = !seek(at, &mut skip_before)?;
                            continue 'reading;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    /// A `moov` with one video track whose edit list cuts 1024 of 15360 (2 frames at 30 fps).
    #[test]
    fn reads_the_edit_list_offset() {
        fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
            let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
            out.extend_from_slice(kind);
            out.extend_from_slice(body);
            out
        }
        let mut mdhd = vec![0u8; 24];
        mdhd[12..16].copy_from_slice(&15360u32.to_be_bytes());
        let mut hdlr = vec![0u8; 24];
        hdlr[8..12].copy_from_slice(b"vide");
        let mdia = [boxed(b"mdhd", &mdhd), boxed(b"hdlr", &hdlr)].concat();
        let mut elst = vec![0u8; 16];
        elst[4..8].copy_from_slice(&1u32.to_be_bytes());
        elst[12..16].copy_from_slice(&1024i32.to_be_bytes());
        let trak = [
            boxed(b"edts", &boxed(b"elst", &elst)),
            boxed(b"mdia", &mdia),
        ]
        .concat();
        let file = [
            boxed(b"ftyp", b"isom0000"),
            boxed(b"moov", &boxed(b"trak", &trak)),
        ]
        .concat();
        let offset = super::start_offset(&file);
        assert!((offset - 1024. / 15360.).abs() < 1e-9, "{offset}");
        assert_eq!(super::start_offset(b"nothing here"), 0.);
    }

    /// The index made from a segment list: each fragment's time and place, and the box at the
    /// very end that says the index's size.
    #[test]
    fn makes_an_index_from_the_segment_list() {
        fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
            let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
            out.extend_from_slice(kind);
            out.extend_from_slice(body);
            out
        }
        // sidx v0: track 1, 15360 a second, starts at 1024, the first fragment right after it;
        // three fragments of 1000, 2000 and 3000 bytes, 5 s each.
        let mut sidx = vec![0u8; 4];
        for n in [1u32, 15360, 1024, 0] {
            sidx.extend_from_slice(&n.to_be_bytes());
        }
        sidx.extend_from_slice(&[0, 0, 0, 3]);
        for size in [1000u32, 2000, 3000] {
            sidx.extend_from_slice(&size.to_be_bytes());
            sidx.extend_from_slice(&(5 * 15360u32).to_be_bytes());
            sidx.extend_from_slice(&0x9000_0000u32.to_be_bytes());
        }
        let head = [boxed(b"ftyp", b"isom0000"), boxed(b"moov", &[0; 8])].concat();
        let sidx = boxed(b"sidx", &sidx);
        let first = [head.clone(), sidx.clone()].concat();
        let start = (head.len() + sidx.len()) as u64;
        let index = super::made_index(&first, start + 6000).unwrap();
        assert_eq!(&index[4..8], b"mfra");
        // mfro, last: its size is the whole index's.
        let n = index.len();
        assert_eq!(&index[n - 12..n - 8], b"mfro");
        assert_eq!(
            u32::from_be_bytes(index[n - 4..].try_into().unwrap()) as usize,
            n
        );
        // tfra: 3 entries, each a time and a place.
        let tfra = &index[8..];
        assert_eq!(&tfra[4..8], b"tfra");
        assert_eq!(u32::from_be_bytes(tfra[20..24].try_into().unwrap()), 3);
        let entry = |i: usize| {
            let e = &tfra[24 + i * 19..];
            (
                u64::from_be_bytes(e[..8].try_into().unwrap()),
                u64::from_be_bytes(e[8..16].try_into().unwrap()),
            )
        };
        assert_eq!(entry(0), (1024, start));
        assert_eq!(entry(1), (1024 + 5 * 15360, start + 1000));
        assert_eq!(entry(2), (1024 + 10 * 15360, start + 3000));
    }

    /// No edit list: the first fragment's B-frame delay (3 frames of 512, shown at 1024, 3072
    /// and 1536: the earliest is 1024 of 15360).
    #[test]
    fn reads_the_b_frame_delay_without_an_edit_list() {
        fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
            let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
            out.extend_from_slice(kind);
            out.extend_from_slice(body);
            out
        }
        let mut mdhd = vec![0u8; 24];
        mdhd[12..16].copy_from_slice(&15360u32.to_be_bytes());
        let mut hdlr = vec![0u8; 24];
        hdlr[8..12].copy_from_slice(b"vide");
        let mdia = [boxed(b"mdhd", &mdhd), boxed(b"hdlr", &hdlr)].concat();
        let moov = boxed(b"moov", &boxed(b"trak", &boxed(b"mdia", &mdia)));
        // tfhd: default-base-is-moof and a default duration of 512.
        let mut tfhd = 0x0002_0008u32.to_be_bytes().to_vec();
        tfhd.extend_from_slice(&1u32.to_be_bytes());
        tfhd.extend_from_slice(&512u32.to_be_bytes());
        // trun: a data offset and each sample's composition offset.
        let mut trun = 0x0000_0801u32.to_be_bytes().to_vec();
        trun.extend_from_slice(&3u32.to_be_bytes());
        trun.extend_from_slice(&0u32.to_be_bytes());
        for offset in [1024u32, 2560, 512] {
            trun.extend_from_slice(&offset.to_be_bytes());
        }
        let traf = [boxed(b"tfhd", &tfhd), boxed(b"trun", &trun)].concat();
        let file = [moov, boxed(b"moof", &boxed(b"traf", &traf))].concat();
        let offset = super::start_offset(&file);
        assert!((offset - 1024. / 15360.).abs() < 1e-9, "{offset}");
    }
}
