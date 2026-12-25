//! A music video's picture on Windows: Media Foundation reads the picture-only fragmented MP4
//! from its link in byte ranges (with the link's headers), decodes it on the graphics card (or
//! in software when the card cannot), and hands BGRA frames to the window, in time with
//! Needle's playback clock (`video_ui.rs` chooses which frame shows).
//!
//! - Reading: 2 MB parts (about 5 s of a 1080p picture), asked for as Media Foundation reads,
//!   and the next one ahead on two connections; a seek asks for its fragment's parts at once on
//!   connections of its own. At most 16 parts kept (the farthest from where it reads go first),
//!   and kept for the next start of the same video. A part being fetched is never asked for
//!   twice. At most twice the file's parts (tries after a failure not counted).
//! - The network going away or changing (DESIGN part 18): a failed or stalled request is tried
//!   again, from the byte where its answer broke off, after waits that grow (about 1, 2, 4, 8 s,
//!   then every 15 s), at once when the network may be back (Windows says a network changed, or
//!   another part came). The read waits meanwhile (Media Foundation's read does not fail, so it
//!   does not read again and again), and the window holds the last frame. After 2 minutes the
//!   player says so in words, and the reader goes on trying. When it is back, the late frames
//!   make the window move the picture to the sound's clock (`video_ui.rs`, catch up).
//! - A part refused (401/403/410) or a link past its time: a fresh link from the core (at most
//!   one in 10 s), and the read goes on at the same byte. The core decides how many refusals
//!   it answers; its words end the picture (the sound plays on).
//! - The index: a streaming service's files have none at their end, and Media Foundation then
//!   finds a place by reading every fragment up to it; one is made from the file's segment list
//!   (`made_index`).
//! - Time: with an edit list Media Foundation applies it; without one its times carry the
//!   B-frame delay, which is taken off (`start_offset`).
//! - Decoding runs on a thread of its own, a few frames ahead (a queue of 4); it never touches
//!   the sound. A seek drops what was queued; the window holds the last frame until a right one
//!   comes.
use needle_core::video::PictureLink;
use std::{
    collections::HashMap,
    ffi::c_void,
    sync::{
        Arc, Condvar, Mutex,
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

/// One part of the file (one request): about 5 s of a 1080p picture, one of its fragments.
/// Fewer, larger requests: a streaming service counts them; a seek fetches its fragment's parts
/// at once (see `prefetch`).
const PART: u64 = 2 * 1024 * 1024;
/// Parts kept (32 MB).
const KEPT: usize = 16;
/// Room before the made index at the end: Media Foundation reads the last 64 KB block of a file
/// to look for an index, and that block then lies in the made part, not on the server.
const TAIL_ROOM: usize = 128 * 1024;
/// Read-ahead connections, each one part at a time (together faster than one).
const AHEAD_READERS: usize = 2;
/// Requests for picture parts since the app started (for the test run's count).
pub static REQUESTS: AtomicU64 = AtomicU64::new(0);
/// The speed the picture's parts came at, bytes a second (0: not measured yet), smoothed over
/// the last parts: for Auto's pick (DESIGN part 19, `video_quality::set_view`).
static SPEED: AtomicU64 = AtomicU64::new(0);
/// Answers smaller than this say more of the server's wait than of the line: not measured.
const MEASURED_FROM: usize = 256 * 1024;

/// The measured speed of the picture's parts, bytes a second (0: not measured yet).
pub fn measured_speed() -> u64 {
    SPEED.load(Ordering::Relaxed)
}

fn measure(bytes: usize, took: Duration) {
    if bytes < MEASURED_FROM || took.is_zero() {
        return;
    }
    let now = (bytes as f64 / took.as_secs_f64()) as u64;
    let before = SPEED.load(Ordering::Relaxed);
    SPEED.store(
        if before == 0 {
            now
        } else {
            (before * 3 + now) / 4
        },
        Ordering::Relaxed,
    );
}

/// A picture's height as its choice names it (a standing video counts its shorter side; the
/// core's own rule), 0 when the link does not say.
pub fn lines_of(link: &PictureLink) -> u32 {
    if link.width > 0 && link.height > 0 {
        link.width.min(link.height)
    } else {
        link.height
    }
}

/// The key a picture's parts are kept under: the video and its height (another height of the
/// same video is another file, DESIGN part 19).
pub fn parts_key(id: &str, link: &PictureLink) -> String {
    format!("{id}#{}", lines_of(link))
}
/// Parts read ahead of the one Media Foundation asks for.
const AHEAD: u64 = 1;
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
    /// The video glow: this frame blurred and eased into the glow (`GlowMaker`), about ten times a
    /// second while the glow is on; the window draws it large, so it is soft.
    pub glow: Option<Arc<gpui::RenderImage>>,
}

/// The video glow is on (Settings › Appearance › Video glow): the decoder makes the small
/// pictures for it.
pub static GLOW: AtomicBool = AtomicBool::new(false);
/// The glow's working picture is this many pixels wide (each frame averaged down to it).
const GLOW_SMALL: usize = 64;
/// The picture the window draws large: this many pixels wide, made from the blurred working
/// picture by smooth (bilinear) steps, so the drawing's own scaling has nothing blocky left to
/// show.
const GLOW_OUT: usize = 256;
/// The blur: box passes of this radius (in working pixels) each way; three passes are close
/// to a true soft (Gaussian) blur.
const GLOW_RADIUS: usize = 4;
const GLOW_PASSES: usize = 3;
/// Each new picture's share in the glow (about ten a second): the glow follows the video
/// softly and slowly (about a third of a second), with no flicker at a cut.
const GLOW_EASE: f32 = 0.3;
/// Seconds of the video between two glow pictures (about ten a second).
const GLOW_EVERY: f64 = 0.1;

/// Makes the video glow's pictures on the decoder's thread (owner's point 14: no blocks, no
/// steps, no flicker): each frame averaged down small, blurred in several passes, eased into
/// the glow so far, then made larger by smooth steps with dithering (fine noise of less than
/// one shade) so the soft ramps show no bands. A few thousand pixels a picture: cheap.
#[derive(Default)]
struct GlowMaker {
    /// The glow so far (RGB, 0-255), `w` by `h`.
    eased: Vec<f32>,
    w: usize,
    h: usize,
    /// The dither's noise.
    seed: u32,
}

impl GlowMaker {
    fn make(&mut self, bgra: &[u8], width: usize, height: usize) -> Option<Arc<gpui::RenderImage>> {
        if width < GLOW_SMALL || height == 0 {
            return None;
        }
        let (w, h) = (GLOW_SMALL, (height * GLOW_SMALL / width).max(1));
        // Each working pixel the average of its block (every second row and column: as
        // smooth, half the reading).
        let mut small = vec![0f32; w * h * 3];
        for oy in 0..h {
            let (y0, y1) = (
                oy * height / h,
                ((oy + 1) * height / h).max(oy * height / h + 1),
            );
            for ox in 0..w {
                let (x0, x1) = (
                    ox * width / w,
                    ((ox + 1) * width / w).max(ox * width / w + 1),
                );
                let mut sum = [0u64; 3];
                let mut count = 0u64;
                for y in (y0..y1).step_by(2) {
                    let row = &bgra[(y * width + x0) * 4..(y * width + x1) * 4];
                    for p in row.as_chunks::<8>().0 {
                        sum[0] += p[0] as u64;
                        sum[1] += p[1] as u64;
                        sum[2] += p[2] as u64;
                        count += 1;
                    }
                }
                let count = count.max(1) as f32;
                let at = (oy * w + ox) * 3;
                for c in 0..3 {
                    small[at + c] = sum[c] as f32 / count;
                }
            }
        }
        for _ in 0..GLOW_PASSES {
            box_blur(&mut small, w, h, GLOW_RADIUS, true);
            box_blur(&mut small, w, h, GLOW_RADIUS, false);
        }
        // Eased into the glow so far (a new size starts it again).
        if self.w != w || self.h != h || self.eased.len() != small.len() {
            self.eased = small;
            (self.w, self.h) = (w, h);
        } else {
            for (e, s) in self.eased.iter_mut().zip(&small) {
                *e += (s - *e) * GLOW_EASE;
            }
        }
        // Larger by smooth steps, each shade dithered (two noises: a soft triangle).
        let (ow, oh) = (GLOW_OUT, (h * GLOW_OUT / w).max(1));
        let mut out = vec![0u8; ow * oh * 4];
        let mut seed = if self.seed == 0 {
            0x9E37_79B9
        } else {
            self.seed
        };
        let mut noise = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        let eased = &self.eased;
        let at = |x: usize, y: usize, c: usize| eased[(y * w + x) * 3 + c];
        for oy in 0..oh {
            let fy = ((oy as f32 + 0.5) * h as f32 / oh as f32 - 0.5).clamp(0., (h - 1) as f32);
            let (y0, ty) = (fy.floor() as usize, fy.fract());
            let y1 = (y0 + 1).min(h - 1);
            for ox in 0..ow {
                let fx = ((ox as f32 + 0.5) * w as f32 / ow as f32 - 0.5).clamp(0., (w - 1) as f32);
                let (x0, tx) = (fx.floor() as usize, fx.fract());
                let x1 = (x0 + 1).min(w - 1);
                let o = (oy * ow + ox) * 4;
                for c in 0..3 {
                    let top = at(x0, y0, c) + (at(x1, y0, c) - at(x0, y0, c)) * tx;
                    let bottom = at(x0, y1, c) + (at(x1, y1, c) - at(x0, y1, c)) * tx;
                    let v = top + (bottom - top) * ty + noise() - noise();
                    out[o + c] = v.round().clamp(0., 255.) as u8;
                }
                out[o + 3] = 255;
            }
        }
        self.seed = seed;
        let picture = image::RgbaImage::from_raw(ow as u32, oh as u32, out)?;
        Some(Arc::new(gpui::RenderImage::new(vec![image::Frame::new(
            picture,
        )])))
    }
}

/// One box blur pass of `radius` along rows (`across`) or columns of an RGB picture, the
/// edges held (a running sum: the same cost for any radius).
fn box_blur(px: &mut [f32], w: usize, h: usize, radius: usize, across: bool) {
    let (lines, len) = if across { (h, w) } else { (w, h) };
    let index = |line: usize, i: usize| if across { line * w + i } else { i * w + line };
    let mut copy = vec![0f32; len * 3];
    let span = (2 * radius + 1) as f32;
    for line in 0..lines {
        for i in 0..len {
            let from = index(line, i) * 3;
            copy[i * 3..i * 3 + 3].copy_from_slice(&px[from..from + 3]);
        }
        let pick = |i: isize, c: usize| copy[(i.clamp(0, len as isize - 1) as usize) * 3 + c];
        for c in 0..3 {
            let mut sum: f32 = (-(radius as isize)..=radius as isize)
                .map(|i| pick(i, c))
                .sum();
            for i in 0..len {
                px[index(line, i) * 3 + c] = sum / span;
                let i = i as isize;
                sum += pick(i + radius as isize + 1, c) - pick(i - radius as isize, c);
            }
        }
    }
}

/// What the engine tells the window.
#[derive(Debug, PartialEq)]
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
    /// The picture's requests have failed for the long limit (2 minutes): it holds its frame,
    /// waits, and tries again (`true`); a part came again (`false`).
    Offline(bool),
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

/// Coalesce clock jumps that arrived while Media Foundation was blocked on a range.
fn latest_seek(commands: &Receiver<Command>, pending: Option<Command>) -> Option<Command> {
    pending
        .into_iter()
        .chain(commands.try_iter())
        .max_by_key(|Command::Seek(_, generation)| *generation)
}

fn recovery_target(pts: f64, heard: Option<f64>) -> Option<f64> {
    heard.filter(|now| now.is_finite() && *now >= 0. && *now - pts > 0.6)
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
    /// `key` names the video: its parts are kept when it stops, for the next start of the same
    /// video (the switch to its song and back).
    pub fn start(
        link: PictureLink,
        refresh: Refresh,
        start_at: f64,
        generation: u64,
        key: String,
    ) -> Self {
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
                        key,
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

// ---- The network going away and coming back (DESIGN part 18) ----------------------------

/// Grows when the network may be back: Windows says a network interface changed (Wi-Fi back,
/// another network, a VPN on or off, a wake from sleep), a part came after a failure, or the
/// listener pressed Play. A reader waiting to try again tries at once then.
static NETWORK_TURN: Mutex<u64> = Mutex::new(0);
static NETWORK_TURNED: Condvar = Condvar::new();

/// The network may be back: readers that wait try again now.
pub fn network_back() {
    *NETWORK_TURN.lock().unwrap_or_else(|e| e.into_inner()) += 1;
    NETWORK_TURNED.notify_all();
}

fn network_turn() -> u64 {
    *NETWORK_TURN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Windows tells of each change of a network interface, from the app's start (for its life);
/// after each change the core is told the network's cost (`tell_core`).
pub(super) fn watch_network() {
    use windows::Win32::{
        Foundation::HANDLE,
        NetworkManagement::IpHelper::{
            MIB_IPINTERFACE_ROW, MIB_NOTIFICATION_TYPE, NotifyIpInterfaceChange,
        },
        Networking::WinSock::AF_UNSPEC,
    };
    unsafe extern "system" fn changed(
        _: *const c_void,
        _: *const MIB_IPINTERFACE_ROW,
        _: MIB_NOTIFICATION_TYPE,
    ) {
        network_back();
    }
    static WATCHING: std::sync::Once = std::sync::Once::new();
    WATCHING.call_once(|| {
        let mut handle = HANDLE::default();
        // SAFETY: the callback is a plain function that lives as long as the app; the handle
        // is never closed.
        let done =
            unsafe { NotifyIpInterfaceChange(AF_UNSPEC, Some(changed), None, false, &mut handle) };
        if done.0 != 0 {
            needle_core::logfile::info(format!(
                "Network changes cannot be followed ({}); the picture tries again on its waits",
                done.0
            ));
        }
        tell_core();
    });
}

/// After a change of network (or a part that came after a failure, or Play while there is
/// none): once the changes settle and a network is there, the core is told its cost
/// (`network::set_metered`, said at each change); a song waiting for the network then tries
/// again at once (DESIGN part 18).
fn tell_core() {
    let _ = std::thread::Builder::new()
        .name("network-change".into())
        .spawn(|| {
            let mut seen = network_turn();
            loop {
                {
                    let mut turn = NETWORK_TURN.lock().unwrap_or_else(|e| e.into_inner());
                    while *turn == seen {
                        turn = NETWORK_TURNED.wait(turn).unwrap_or_else(|e| e.into_inner());
                    }
                    seen = *turn;
                }
                // One change of network brings several: wait until they stop (4 s at most).
                let began = Instant::now();
                loop {
                    std::thread::sleep(Duration::from_millis(700));
                    let now = network_turn();
                    let settled = now == seen || began.elapsed() > Duration::from_secs(4);
                    seen = now;
                    if settled {
                        break;
                    }
                }
                // A network that has just come up may not reach the internet yet: asked again
                // for a few seconds; none at all, nothing is said (the next change tells).
                for _ in 0..5 {
                    if let Some(on) = metered_now() {
                        needle_core::network::set_metered(on);
                        break;
                    }
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
        });
}

/// The cost of the connection to the internet now, as Windows sees it (as the core asks it):
/// `None` when there is no connection to the internet.
fn metered_now() -> Option<bool> {
    use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};
    let profile = NetworkInformation::GetInternetConnectionProfile().ok()?;
    let cost = profile.GetConnectionCost().ok()?;
    let kind = cost.NetworkCostType().ok()?;
    let costly = kind == NetworkCostType::Fixed || kind == NetworkCostType::Variable;
    Some(
        costly
            || cost.Roaming().unwrap_or(false)
            || cost.OverDataLimit().unwrap_or(false)
            || cost.ApproachingDataLimit().unwrap_or(false),
    )
}

/// Test runs wait this many times less.
#[cfg(not(test))]
const TIME_SCALE: u32 = 1;
#[cfg(test)]
const TIME_SCALE: u32 = 20;

/// The wait before the next try after `waits` failed ones: about 1, 2, 4, 8 s, then 15 s.
fn pause(waits: u32) -> Duration {
    let secs = [1, 2, 4, 8].get(waits as usize).copied().unwrap_or(15);
    Duration::from_secs(secs) / TIME_SCALE
}

/// How long failed tries go on before the player says so in words (they go on after it).
fn long_limit() -> Duration {
    Duration::from_secs(120) / TIME_SCALE
}

/// At most one fresh link after a refusal in this time (DESIGN part 18, point 6).
fn refusal_gap() -> Duration {
    Duration::from_secs(10) / TIME_SCALE
}

/// A wait ended by a network change is still at least this long after the failure.
fn least_pause() -> Duration {
    Duration::from_millis(300) / TIME_SCALE
}

// ---- Reading the link in parts -----------------------------------------------------------

/// Same policy as the sound reader. Convert an HTTP date once, using the server's Date
/// when available (the device clock can be wrong). Only elapsed time matters after that.
fn picture_retry(status: u16, value: Option<&str>, now: i64) -> Option<Duration> {
    if !matches!(status, 429 | 503) {
        return None;
    }
    let seconds = value.and_then(|v| {
        let v = v.trim();
        if !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) {
            return Some(v.parse::<u64>().unwrap_or(u64::MAX));
        }
        let at = chrono::DateTime::parse_from_rfc2822(v).ok()?.timestamp();
        u64::try_from(at.checked_sub(now)?).ok()
    });
    seconds
        .or_else(|| (status == 429).then_some(300))
        .map(|s| Duration::from_secs(s.clamp(1, 86_400)))
}

/// One deadline per picture origin across links, quality changes, seeks and warm-ups.
/// At expiry let one reader test the server before the others resume. No lock spans I/O.
struct PictureWait {
    until: Instant,
    probing: bool,
}

static PICTURE_WAITS: std::sync::LazyLock<Mutex<HashMap<String, PictureWait>>> =
    std::sync::LazyLock::new(Default::default);

fn defer_picture(origin: &str, delay: Duration) {
    let mut waits = PICTURE_WAITS.lock().unwrap();
    let now = Instant::now();
    waits.retain(|_, w| w.probing || w.until > now);
    let until = now + delay;
    waits
        .entry(origin.to_owned())
        .and_modify(|w| w.until = w.until.max(until))
        .or_insert(PictureWait {
            until,
            probing: false,
        });
}

struct Probe<'a> {
    origin: &'a str,
    sent: bool,
}

impl Drop for Probe<'_> {
    fn drop(&mut self) {
        // Another response may already have extended the wait.
        let mut waits = PICTURE_WAITS.lock().unwrap();
        if let Some(wait) = waits.get_mut(self.origin) {
            wait.probing = false;
            // A link renewal before sending must leave the single probe available.
            if self.sent && wait.until <= Instant::now() {
                waits.remove(self.origin);
            }
        }
    }
}

fn admit_picture(origin: &str, patient: bool) -> Result<Option<Probe<'_>>, Duration> {
    let mut waits = PICTURE_WAITS.lock().unwrap();
    let Some(wait) = waits.get_mut(origin) else {
        return Ok(None);
    };
    let left = wait.until.saturating_duration_since(Instant::now());
    if !left.is_zero() {
        return Err(left);
    }
    if wait.probing || !patient {
        return Err(Duration::from_millis(100));
    }
    wait.probing = true;
    Ok(Some(Probe {
        origin,
        sent: false,
    }))
}

/// The parts of the last video that stopped: its key, its length, its parts.
type Kept = (String, u64, HashMap<u64, Arc<Vec<u8>>>);
static KEPT_PARTS: Mutex<Option<Kept>> = Mutex::new(None);
/// What `prepare` read ahead of a video: its key, its length, and the spans read (where each
/// starts, its bytes).
type Head = (String, u64, Vec<(u64, Vec<u8>)>);
static KEPT_HEAD: Mutex<Option<Head>> = Mutex::new(None);
/// The video whose header `prepare` reads now (a start of it waits for that).
static PREPARING: Mutex<Option<String>> = Mutex::new(None);
static PREPARED: std::sync::Condvar = std::sync::Condvar::new();
/// What Media Foundation reads first when it opens a file: this much at its start (the header
/// and its segment list), and the block of this size that holds the file's last bytes (it looks
/// for an index there). Measured: 256 KB at 0, then the 256 KB block with the end.
const OPEN_READ: u64 = 256 * 1024;
/// A header longer than this is not read ahead.
const HEAD_MOST: usize = 2 * 1024 * 1024;

/// Before a switch (DESIGN part 17): what the decoder reads when it opens the video, read ahead
/// on a thread of its own, so the switch's picture opens without a wait for the network: its
/// header and segment list (the first 256 KB), and its end, where the decoder looks for an
/// index (the last 256 KB; for a header longer than 256 KB, the rest of the header instead).
/// At most 2 requests of 256 KB or so, none when they are here already or are being read; no
/// frame is decoded. The frames at the place it plays from are read only when it starts.
pub fn prepare(link: PictureLink, refresh: Refresh, key: String) {
    let kept = KEPT_PARTS
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|(k, _, parts)| *k == key && parts.contains_key(&0))
        || KEPT_HEAD
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|(k, _, _)| *k == key);
    {
        let mut preparing = PREPARING.lock().unwrap();
        if kept || preparing.is_some() {
            return;
        }
        *preparing = Some(key.clone());
    }
    let done = |head: Option<Head>| {
        if head.is_some() {
            *KEPT_HEAD.lock().unwrap() = head;
        }
        *PREPARING.lock().unwrap() = None;
        PREPARED.notify_all();
    };
    let spawned = std::thread::Builder::new()
        .name("video-ready".into())
        .spawn(move || {
            let stop = Arc::new(AtomicBool::new(false));
            let head = Ranged::bare(link, refresh, stop).ok().and_then(|mut file| {
                let (mut first, length) = file.fetch_span(0, OPEN_READ).ok()?;
                let length = length.max(first.len() as u64);
                file.length = length;
                let mut spans = vec![];
                match head_end(&first, length) {
                    Ok(_) => {
                        // The file's end (where the decoder looks for an index).
                        let from = length.saturating_sub(OPEN_READ).max(first.len() as u64);
                        if from < length
                            && let Ok((end, _)) = file.fetch_span(from, length - from)
                        {
                            spans.push((from, end));
                        }
                    }
                    Err(Some(need)) if need <= HEAD_MOST => {
                        let have = first.len() as u64;
                        let (more, _) = file.fetch_span(have, need as u64 - have).ok()?;
                        first.extend_from_slice(&more);
                        head_end(&first, length).ok()?;
                    }
                    Err(_) => return None,
                }
                spans.insert(0, (0, first));
                Some((key, length, spans))
            });
            done(head);
        });
    if spawned.is_err() {
        done(None);
    }
}

/// Where a video's header ends in its first bytes: at its first fragment or its media. `Err`
/// with the bytes it needs to know that, or `Err(None)` when it cannot be known.
fn head_end(data: &[u8], length: u64) -> Result<usize, Option<usize>> {
    let mut at = 0usize;
    loop {
        if at as u64 >= length {
            return Ok(at.min(data.len()));
        }
        let Some(size) = be32(data, at) else {
            return Err(Some(at + 16));
        };
        let kind = data.get(at + 4..at + 8).ok_or(Some(at + 16))?;
        if kind == b"moof" || kind == b"mdat" {
            return Ok(at);
        }
        let size = match size {
            0 => return Err(None),
            1 => be64(data, at + 8).ok_or(Some(at + 16))? as usize,
            n => n as usize,
        };
        if size < 8 {
            return Err(None);
        }
        if at + size > data.len() {
            return Err(Some(at + size + 16));
        }
        at += size;
    }
}

struct Ranged {
    client: reqwest::blocking::Client,
    link: Mutex<PictureLink>,
    refresh: Refresh,
    /// Refusals told to the core.
    refreshed: AtomicU64,
    /// The video it is (for `KEPT_PARTS`).
    key: String,
    /// The file's own length on the server.
    length: u64,
    /// An index made from the file's segment list, read after its end (see `made_index`).
    tail: Vec<u8>,
    /// What was read ahead (`prepare`): spans of the file (where each starts, its bytes), read
    /// from here while the part they are in is not.
    spans: Vec<(u64, Vec<u8>)>,
    /// The file's fragments: (seconds, place, size), from its segment list.
    segments: Vec<(f64, u64, u64)>,
    parts: Mutex<HashMap<u64, Arc<Vec<u8>>>>,
    /// Parts being fetched now: another reader waits for them instead of asking again.
    fetching: Mutex<std::collections::HashSet<u64>>,
    fetched: std::sync::Condvar,
    /// The part last asked for (what to keep near).
    near: AtomicU64,
    /// The read-ahead queue: (the seek it is for, a part).
    ahead: Mutex<Option<SyncSender<(u64, u64)>>>,
    /// Grows at each seek: parts queued for an older place are not fetched.
    place: AtomicU64,
    /// Once set, nothing more is asked: every read fails at once (Media Foundation may read
    /// again and again after a failed read).
    failed: Mutex<Option<Failure>>,
    /// Requests for this picture (at most `most_requests`).
    asked: AtomicU64,
    stop: Arc<AtomicBool>,
    /// The picture's reader: after a failure it waits and tries again for as long as the
    /// picture plays. The read-ahead before a switch (`prepare`) gives up after 3 quick tries.
    patient: bool,
    /// Since when requests fail (none while they work).
    down_since: Mutex<Option<Instant>>,
    /// The long limit's words were sent.
    told_offline: AtomicBool,
    /// Where the long limit is told (the picture's reader).
    notes: Option<Sender<Note>>,
    /// A blocked read can outlive several seeks and the position it was for.
    waited: AtomicBool,
    /// When the last fresh link after a refusal was asked for.
    last_refusal: Mutex<Option<Instant>>,
}

/// The web client of every picture reader: ONE for the run, so the reader of a new quality, a
/// fresh link or the next start of the video reuses its connections to the host (and their
/// TLS). A request that stalls ends after 20 s; what came of its part is kept, and the rest is
/// asked for again (a slow line still gets there, a dead one is found soon).
fn picture_client() -> Option<reqwest::blocking::Client> {
    static CLIENT: std::sync::LazyLock<Option<reqwest::blocking::Client>> =
        std::sync::LazyLock::new(|| {
            needle_core::tls::client_builder()
                .connect_timeout(Duration::from_secs(15) / TIME_SCALE)
                .timeout(Duration::from_secs(20) / TIME_SCALE)
                .build()
                .ok()
        });
    CLIENT.clone()
}

impl Ranged {
    /// A reader of `link` with nothing read yet.
    fn bare(link: PictureLink, refresh: Refresh, stop: Arc<AtomicBool>) -> Result<Self, Failure> {
        let client = picture_client().ok_or(Failure::Network)?;
        Ok(Self {
            client,
            link: Mutex::new(link),
            refresh,
            refreshed: AtomicU64::new(0),
            key: String::new(),
            length: 0,
            tail: vec![],
            spans: vec![],
            segments: vec![],
            parts: Mutex::new(HashMap::new()),
            fetching: Mutex::new(Default::default()),
            fetched: std::sync::Condvar::new(),
            near: AtomicU64::new(0),
            ahead: Mutex::new(None),
            place: AtomicU64::new(0),
            failed: Mutex::new(None),
            asked: AtomicU64::new(0),
            stop,
            patient: false,
            down_since: Mutex::new(None),
            told_offline: AtomicBool::new(false),
            notes: None,
            waited: AtomicBool::new(false),
            last_refusal: Mutex::new(None),
        })
    }

    fn open(
        link: PictureLink,
        refresh: Refresh,
        stop: Arc<AtomicBool>,
        key: String,
        notes: Sender<Note>,
    ) -> Result<Arc<Self>, Failure> {
        watch_network();
        let mut this = Self::bare(link, refresh, stop)?;
        this.patient = true;
        this.notes = Some(notes);
        // Its first part read ahead now (`prepare`): it waits for that, at most 10 s.
        {
            let preparing = PREPARING.lock().unwrap();
            let _ = PREPARED
                .wait_timeout_while(preparing, Duration::from_secs(10), |p| {
                    p.as_deref() == Some(key.as_str()) && !this.stop.load(Ordering::SeqCst)
                })
                .unwrap();
        }
        // The same video again (its song and back): the parts it had; read ahead: its header.
        let kept = KEPT_PARTS
            .lock()
            .unwrap()
            .take()
            .filter(|(k, _, _)| *k == key);
        let head = KEPT_HEAD
            .lock()
            .unwrap()
            .take()
            .filter(|(k, _, spans)| *k == key && spans.first().is_some_and(|(at, _)| *at == 0));
        let (first, parts, length) = match (kept, head) {
            (Some((_, length, parts)), _) if parts.contains_key(&0) => {
                (parts[&0].to_vec(), parts, length)
            }
            (kept, Some((_, length, spans))) => {
                let first = spans[0].1.clone();
                this.spans = spans;
                (first, kept.map(|k| k.2).unwrap_or_default(), length)
            }
            _ => {
                let (first, length) = this.fetch(0)?;
                let length = length.max(first.len() as u64);
                let parts = HashMap::from([(0, Arc::new(first.clone()))]);
                (first, parts, length)
            }
        };
        this.length = length;
        *this.parts.lock().unwrap() = parts;
        this.key = key;
        if let Some(list) = segment_list(&first, this.length) {
            this.segments = list
                .entries
                .iter()
                .map(|(time, at, size)| (*time as f64 / list.scale as f64, *at, *size))
                .collect();
            let mut tail = (8 + TAIL_ROOM as u32).to_be_bytes().to_vec();
            tail.extend_from_slice(b"free");
            tail.resize(8 + TAIL_ROOM, 0);
            tail.extend(made_index(&first, this.length).unwrap_or_default());
            this.tail = tail;
        }
        let this = Arc::new(this);
        // The read-ahead: each reader one part at a time, on a thread of its own.
        let (tx, rx) = mpsc::sync_channel::<(u64, u64)>(8);
        *this.ahead.lock().unwrap() = Some(tx);
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..AHEAD_READERS {
            let (weak, rx) = (Arc::downgrade(&this), rx.clone());
            std::thread::Builder::new()
                .name("video-ahead".into())
                .spawn(move || {
                    loop {
                        let Ok((place, index)) = rx.lock().unwrap().recv() else {
                            return;
                        };
                        let Some(file) = weak.upgrade() else { return };
                        if file.stop.load(Ordering::SeqCst) {
                            return;
                        }
                        // One another reader has, or has asked for: the next one instead.
                        let free = place == file.place.load(Ordering::SeqCst)
                            && !file.parts.lock().unwrap().contains_key(&index)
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
        self.fetch_span(index * PART, PART)
    }

    /// `size` bytes from `start` (fewer at the file's end): (the bytes, the whole length).
    fn fetch_span(&self, start: u64, size: u64) -> Result<(Vec<u8>, u64), Failure> {
        let result = self.fetch_once(start, size);
        if let Err(failure) = &result
            && !self.stop.load(Ordering::SeqCst)
        {
            self.failed.lock().unwrap().get_or_insert(failure.clone());
        }
        result
    }

    fn fetch_once(&self, start: u64, size: u64) -> Result<(Vec<u8>, u64), Failure> {
        // Failed tries so far (the next wait grows with them).
        let mut waits = 0u32;
        let mut got: Vec<u8> = vec![];
        let mut renewed = false;
        loop {
            if self.stop.load(Ordering::SeqCst) {
                return Err(Failure::Network);
            }
            if let Some(failure) = self.failed.lock().unwrap().clone() {
                return Err(failure);
            }
            let link = self.link.lock().unwrap().clone();
            let origin = reqwest::Url::parse(&link.url)
                .map_err(|_| Failure::Network)?
                .origin()
                .ascii_serialization();
            let mut probe = match admit_picture(&origin, self.patient) {
                Ok(probe) => probe,
                // Speculative reads never wait or use up the probe.
                Err(_) if !self.patient => return Err(Failure::Network),
                Err(left) => {
                    self.waited.store(true, Ordering::Release);
                    // Long waits should not reparse a signed URL on every stop check.
                    let until = Instant::now() + left;
                    while !self.stop.load(Ordering::SeqCst) && Instant::now() < until {
                        if let Some(failure) = self.failed.lock().unwrap().clone() {
                            return Err(failure);
                        }
                        std::thread::sleep(
                            until
                                .saturating_duration_since(Instant::now())
                                .min(Duration::from_millis(100)),
                        );
                    }
                    continue;
                }
            };
            // Check expiry after the server wait. A renewed URL must pass its own gate.
            let turn = network_turn();
            if !renewed && Self::expired(&link) {
                // Keep the probe reserved through renewal so a long wait that expires
                // the URL does not send every read-ahead thread to the source.
                let result = self.renew(false);
                drop(probe);
                match result {
                    Ok(()) => renewed = true,
                    Err(failure) => self.wait_again(&mut waits, turn).map_err(|_| failure)?,
                }
                continue;
            }
            renewed = false;
            if self.asked.fetch_add(1, Ordering::SeqCst) >= self.most_requests() {
                needle_core::logfile::info(
                    "A video's picture asked for more parts than it has: it stops (the sound plays on)",
                );
                return Err(Failure::Refused(
                    "The video's picture cannot load now. The sound plays.".into(),
                ));
            }
            let end = if self.length > 0 {
                (start + size).min(self.length) - 1
            } else {
                start + size - 1
            };
            // After a short or broken answer: the rest of the part.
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
            // Debug test runs: the hard stop for requests to a real service.
            let number =
                needle_core::request_cap::ask("picture", &link.url).map_err(Failure::Refused)?;
            let range = format!("bytes={from}-{end}");
            let asked_at = Instant::now();
            if let Some(probe) = &mut probe {
                probe.sent = true;
            }
            REQUESTS.fetch_add(1, Ordering::Relaxed);
            let mut response = match request.send() {
                Ok(response) => response,
                Err(error) => {
                    needle_core::request_cap::answered(
                        number, "picture", &link.url, &range, None, 0, asked_at,
                    );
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
                    drop(probe);
                    self.asked.fetch_sub(1, Ordering::SeqCst);
                    self.wait_again(&mut waits, turn)?;
                    continue;
                }
            };
            let status = response.status().as_u16();
            if status != 206 {
                needle_core::logfile::info(format!(
                    "A video's picture part: the server answered {status}"
                ));
            }
            if matches!(status, 429 | 503) {
                let headers = response.headers();
                let now = headers
                    .get(reqwest::header::DATE)
                    .and_then(|v| chrono::DateTime::parse_from_rfc2822(v.to_str().ok()?).ok())
                    .map_or_else(|| chrono::Utc::now().timestamp(), |d| d.timestamp());
                let value = headers
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok());
                if let Some(delay) = picture_retry(status, value, now) {
                    defer_picture(&origin, delay);
                    needle_core::request_cap::answered(
                        number,
                        "picture",
                        &link.url,
                        &range,
                        Some(status),
                        0,
                        asked_at,
                    );
                    self.asked.fetch_sub(1, Ordering::SeqCst);
                    // Never treat this as a refusal or a loss of connectivity. The next
                    // iteration rechecks the shared deadline, even after network_back().
                    continue;
                }
            }
            drop(probe);
            if status == 401 || status == 403 || status == 410 {
                // The server answered: the network is there; the link is not good any more.
                self.line_ok();
                self.refused()?;
                continue;
            }
            if status != 206 && status != 200 {
                if status >= 500 {
                    self.asked.fetch_sub(1, Ordering::SeqCst);
                    self.wait_again(&mut waits, turn)?;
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
            let kind = response
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            // The answer as it comes: what came before a break or a stall is kept.
            let mut answer = Vec::new();
            let mut chunk = vec![0u8; 64 * 1024];
            let broke = loop {
                match std::io::Read::read(&mut response, &mut chunk) {
                    Ok(0) => break false,
                    Ok(n) => answer.extend_from_slice(&chunk[..n]),
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => break true,
                }
            };
            needle_core::request_cap::answered(
                number,
                "picture",
                &link.url,
                &range,
                Some(status),
                answer.len() as u64,
                asked_at,
            );
            if !broke {
                measure(answer.len(), asked_at.elapsed());
            }
            needle_core::request_cap::note(&format!(
                "   picture answer: type {kind}, content-range total {}",
                total.map_or("none".to_string(), |t| t.to_string())
            ));
            // A server that ignored the range: keep only this part.
            if status == 200 {
                if broke {
                    needle_core::logfile::info("A video's picture part: the answer broke off");
                    self.wait_again(&mut waits, turn)?;
                    continue;
                }
                self.line_ok();
                let total = answer.len() as u64;
                let from = start.min(total) as usize;
                let to = (start + size).min(total) as usize;
                return Ok((answer[from..to].to_vec(), total));
            }
            let came = answer.len();
            got.extend_from_slice(&answer);
            if broke || came == 0 {
                needle_core::logfile::info(format!(
                    "A video's picture part: the answer broke off after {came} bytes; the rest is asked for again"
                ));
                if came > 0 {
                    // The line works, slowly or for a while: the waits start again.
                    waits = 0;
                } else {
                    self.asked.fetch_sub(1, Ordering::SeqCst);
                }
                self.wait_again(&mut waits, turn)?;
                continue;
            }
            self.line_ok();
            let total = total.unwrap_or(0);
            let wanted = if total > 0 {
                (start + size).min(total) - start
            } else {
                size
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

    /// After a failed try: `Ok` to try again. The picture's reader waits first, longer after
    /// each failure (about 1, 2, 4, 8 s, then every 15 s), and less when the network may be
    /// back; it tries for as long as the picture plays (after the long limit the player says
    /// so). The read-ahead before a switch tries 3 times at once, then gives up. `Err` when the
    /// picture stops.
    fn wait_again(&self, waits: &mut u32, turn: u64) -> Result<(), Failure> {
        if self.stop.load(Ordering::SeqCst) {
            return Err(Failure::Network);
        }
        if !self.patient {
            *waits += 1;
            return if *waits < 3 {
                Ok(())
            } else {
                Err(Failure::Network)
            };
        }
        self.line_down();
        let began = Instant::now();
        let until = began + pause(*waits);
        *waits += 1;
        let mut current = NETWORK_TURN.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if self.stop.load(Ordering::SeqCst) {
                return Err(Failure::Network);
            }
            let now = Instant::now();
            if now >= until || (*current != turn && now - began >= least_pause()) {
                return Ok(());
            }
            let left = until
                .saturating_duration_since(now)
                .min(Duration::from_millis(100));
            current = NETWORK_TURNED
                .wait_timeout(current, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// A request failed: since when they fail; after the long limit, the player is told.
    fn line_down(&self) {
        let since = *self
            .down_since
            .lock()
            .unwrap()
            .get_or_insert_with(Instant::now);
        if since.elapsed() >= long_limit() && !self.told_offline.swap(true, Ordering::SeqCst) {
            needle_core::logfile::info(
                "A video's picture: no connection for 2 minutes; it waits and tries again",
            );
            if let Some(notes) = &self.notes {
                let _ = notes.send(Note::Offline(true));
            }
        }
    }

    /// The server answered: the readers that wait try again at once, and the player's words
    /// go.
    fn line_ok(&self) {
        if self.down_since.lock().unwrap().take().is_some() {
            needle_core::logfile::info("A video's picture: the connection is back");
            network_back();
        }
        if self.told_offline.swap(false, Ordering::SeqCst)
            && let Some(notes) = &self.notes
        {
            let _ = notes.send(Note::Offline(false));
        }
    }

    /// A refused link (401/403/410: the address changed with the network, or the link is past
    /// its time): a fresh one from the core (`fresh_picture` with `refused`), at most one in
    /// 10 s; the read goes on at the same byte. The core's words end the picture.
    fn refused(&self) -> Result<(), Failure> {
        let last = *self.last_refusal.lock().unwrap();
        if let Some(at) = last {
            let until = at + refusal_gap();
            while Instant::now() < until {
                if self.stop.load(Ordering::SeqCst) {
                    return Err(Failure::Network);
                }
                std::thread::sleep(
                    until
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_millis(100)),
                );
            }
        }
        *self.last_refusal.lock().unwrap() = Some(Instant::now());
        self.renew(true)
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

    /// Before a seek to `seconds`: the parts of the fragment it lands in, asked for at once on
    /// the read-ahead connections (Media Foundation would ask for them one after another).
    fn prefetch(self: &Arc<Self>, seconds: f64) {
        // What was queued for the old place is not fetched any more.
        self.place.fetch_add(1, Ordering::SeqCst);
        // The fragment the place is in, and the one before it: Media Foundation starts a seek
        // from the fragment before (measured: a seek to 90 s read the one from 85 s first).
        let mut wanted = vec![];
        if let Some(i) = self
            .segments
            .iter()
            .rposition(|(s, _, _)| *s <= seconds + 0.001)
        {
            for &(_, at, size) in &self.segments[i.saturating_sub(1)..=i] {
                wanted.extend(at / PART..=(at + size.max(1) - 1) / PART);
            }
        }
        wanted.dedup();
        // On connections of their own: the read-ahead ones may still be busy with the old place.
        for index in wanted.into_iter().take(3) {
            if !self.parts.lock().unwrap().contains_key(&index)
                && !self.fetching.lock().unwrap().contains(&index)
            {
                let file = self.clone();
                std::thread::Builder::new()
                    .name("video-seek".into())
                    .spawn(move || {
                        let _ = file.part(index);
                    })
                    .ok();
            }
        }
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
            // Read ahead, while the part it is in is not here.
            if !self.parts.lock().unwrap().contains_key(&index)
                && let Some((from, bytes)) = self
                    .spans
                    .iter()
                    .find(|(from, bytes)| pos >= *from && pos < from + bytes.len() as u64)
            {
                let inside = (pos - from) as usize;
                let n = (bytes.len() - inside).min(out.len() - done);
                out[done..done + n].copy_from_slice(&bytes[inside..inside + n]);
                done += n;
                continue;
            }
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
                        let _ = ahead.try_send((self.place.load(Ordering::SeqCst), next));
                    }
                }
            }
        }
        Ok(done)
    }
}

impl Drop for Ranged {
    fn drop(&mut self) {
        // Kept for the next start of the same video.
        if !self.key.is_empty() {
            let parts = std::mem::take(&mut *self.parts.lock().unwrap());
            // Its first part never came (its start was read ahead): what was read ahead is kept.
            if !parts.contains_key(&0) && !self.spans.is_empty() {
                *KEPT_HEAD.lock().unwrap() = Some((
                    self.key.clone(),
                    self.length,
                    std::mem::take(&mut self.spans),
                ));
            }
            *KEPT_PARTS.lock().unwrap() = Some((std::mem::take(&mut self.key), self.length, parts));
        }
    }
}

#[implement(IStream)]
struct HttpStream {
    file: Arc<Ranged>,
    at: Mutex<u64>,
    /// Calls written to the test trace (the first ones only).
    traced: std::sync::atomic::AtomicU32,
}

/// A line in a debug test run's request log (`needle_core::request_cap`); nothing in release.
fn trace(line: impl AsRef<str>) {
    needle_core::request_cap::note(&format!("   decoder: {}", line.as_ref()));
}

impl HttpStream {
    /// Whether this call is one of the first 300, which the trace shows.
    fn tracing(&self) -> bool {
        self.traced.fetch_add(1, Ordering::Relaxed) < 300
    }
}

impl ISequentialStream_Impl for HttpStream_Impl {
    fn Read(&self, pv: *mut c_void, cb: u32, pcbread: *mut u32) -> HRESULT {
        let mut at = self.at.lock().unwrap();
        // SAFETY: Media Foundation gives a buffer of `cb` bytes.
        let out = unsafe { std::slice::from_raw_parts_mut(pv as *mut u8, cb as usize) };
        let from = *at;
        let result = self.file.read_at(*at, out);
        if self.tracing() {
            trace(format!(
                "Read at {from} for {cb} -> {}",
                match &result {
                    Ok(n) => n.to_string(),
                    Err(failure) => format!("{failure:?}"),
                }
            ));
        }
        match result {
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
        if self.tracing() {
            trace(format!("Seek {mv} from {} -> {}", origin.0, *at));
        }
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
        if self.tracing() {
            trace(format!("Stat -> {} bytes", self.file.total()));
        }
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

/// How far Media Foundation's frame times are from the picture's own (seconds to take off):
/// - With an edit list (`moov/trak/edts/elst`), Media Foundation applies it: 0. (Measured on a
///   1440x1080 High 4.0 file with a 2-frame edit list: its first frame came at 0.000 s.)
/// - Without one, it gives the file's own times: the first fragment's B-frame delay
///   (`moof/traf`: the earliest time a frame of its first run is shown, from the run's
///   composition offsets), or every frame would come 1 to 3 frames late.
///
/// 0 when the file says neither. A picture read from its start takes its first frame's time
/// as 0 instead (see `run`).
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
    if child(trak, b"edts")
        .and_then(|e| child(e, b"elst"))
        .is_some_and(|elst| be32(elst, 4).unwrap_or(0) > 0)
    {
        return 0.;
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

/// A file's segment list (`sidx`): its track, time scale, and each fragment's time, place and
/// size.
struct SegmentList {
    track: u32,
    scale: u64,
    entries: Vec<(u64, u64, u64)>,
}

/// An index for a fragmented file that has none at its end (`mfra`, as a streaming service's
/// files have none), made from its segment list (`sidx`, near the start). Without one, Media
/// Foundation finds a place by reading every fragment up to it: a seek on a slow server waits
/// for all of them. `None` when the file has no plain segment list in its first part.
pub fn made_index(first: &[u8], length: u64) -> Option<Vec<u8>> {
    let list = segment_list(first, length)?;
    let (track, entries) = (list.track, list.entries);
    let mut tfra = vec![1, 0, 0, 0];
    tfra.extend_from_slice(&track.to_be_bytes());
    // One byte each for the fragment's track, run and sample number.
    tfra.extend_from_slice(&0u32.to_be_bytes());
    tfra.extend_from_slice(&(entries.len() as u32).to_be_bytes());
    for (time, offset, _) in &entries {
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

/// The media time the picture track's edit list starts at (its ticks), when it has one.
fn edit_start(bytes: &[u8]) -> Option<u64> {
    let moov = child(bytes, b"moov")?;
    boxes(moov).into_iter().find_map(|(kind, trak)| {
        if &kind != b"trak" {
            return None;
        }
        let hdlr = child(child(trak, b"mdia")?, b"hdlr")?;
        if hdlr.get(8..12) != Some(b"vide") {
            return None;
        }
        let elst = child(child(trak, b"edts")?, b"elst")?;
        if be32(elst, 4)? == 0 {
            return None;
        }
        let start = if elst.first() == Some(&1) {
            be64(elst, 16)? as i64
        } else {
            be32(elst, 12)? as i32 as i64
        };
        (start > 0).then_some(start as u64)
    })
}

fn segment_list(first: &[u8], length: u64) -> Option<SegmentList> {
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
    // Times as shown: less the edit list's start (Media Foundation applies it).
    time = time.saturating_sub(edit_start(first).unwrap_or(0));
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
        let size = (reference & 0x7FFF_FFFF) as u64;
        entries.push((time, offset, size));
        time += duration;
        offset += size;
    }
    Some(SegmentList {
        track,
        scale,
        entries,
    })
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
        if let Ok(native) = reader.GetNativeMediaType(video, 0) {
            let subtype = native.GetGUID(&MF_MT_SUBTYPE).unwrap_or_default();
            let size = native.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0);
            let rate = native.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(0);
            trace(format!(
                "native picture {subtype:?}, {}x{}, {}/{} fps (hardware {hardware})",
                size >> 32,
                size as u32,
                rate >> 32,
                rate as u32
            ));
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
    key: String,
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
        let file = Ranged::open(link, refresh, stop.clone(), key, notes.clone())?;
        let offset = std::cell::Cell::new(
            file.parts
                .lock()
                .unwrap()
                .get(&0)
                .map(|first| start_offset(first))
                .unwrap_or(0.),
        );
        trace(format!(
            "file {} bytes, made index {} bytes, start offset {:.4} s",
            file.length,
            file.tail.len(),
            offset.get()
        ));
        let istream: IStream = HttpStream {
            file: file.clone(),
            at: Mutex::new(0),
            traced: Default::default(),
        }
        .into();
        let stream = MFCreateMFByteStreamOnStream(&istream).map_err(|_| Failure::NoDecoder)?;
        if let Ok(attrs) = stream.cast::<IMFAttributes>() {
            let _ = attrs.SetString(&MF_BYTESTREAM_CONTENT_TYPE, w!("video/mp4"));
        }
        let network_or =
            |fallback: Failure| file.failed.lock().unwrap().clone().unwrap_or(fallback);
        // The graphics card first; software when it cannot.
        let (reader, mut width, mut height, hardware) = match reader(&stream, true) {
            Ok((r, w, h)) => (r, w, h, true),
            Err(error) => {
                trace(format!("the graphics card's reader failed: {error}"));
                let _ = stream.SetCurrentPosition(0);
                match reader(&stream, false) {
                    Ok((r, w, h)) => (r, w, h, false),
                    Err(error) => {
                        trace(format!("the software reader failed: {error}"));
                        return Err(network_or(Failure::NoDecoder));
                    }
                }
            }
        };
        trace(format!(
            "reader made: {width}x{height}, hardware {hardware}, after {} ms",
            began.elapsed().as_millis()
        ));
        let video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let mut generation = first_generation;
        // Frames before this are decoded only to reach it (a seek lands on the keyframe before).
        let mut skip_before = -1.0f64;
        // A seek: false when the place is past the picture (it waits for another seek). It
        // fails only when the file could not be read.
        let seek = |at: f64, skip: &mut f64| -> Result<bool, Failure> {
            *skip = at - 0.02;
            file.prefetch(at + offset.get());
            let media = ((at + offset.get()).max(0.) * 1e7) as i64;
            let done = reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(media));
            trace(format!("seek to {at:.3} s: {done:?}"));
            match done {
                Ok(()) => Ok(true),
                Err(_) => match file.failed.lock().unwrap().clone() {
                    Some(failure) => Err(failure),
                    None => Ok(false),
                },
            }
        };
        let mut zeroed = false;
        let mut last_glow = f64::NEG_INFINITY;
        let mut glow_maker = GlowMaker::default();
        let mut at_end = false;
        let mut pending = (start_at > 0.1).then_some(Command::Seek(start_at, first_generation));
        let mut last_recovery: Option<Instant> = None;
        let mut recovering = false;
        let mut opened = false;
        'reading: loop {
            if stop.load(Ordering::SeqCst) {
                return Ok(());
            }
            if let Some(failure) = file.failed.lock().unwrap().clone() {
                return Err(failure);
            }
            let jump = latest_seek(commands, pending.take());
            let waited = file.waited.swap(false, Ordering::AcqRel);
            if let Some(Command::Seek(at, new)) = jump {
                if new < generation {
                    continue;
                }
                generation = new;
                // The UI's clock includes output latency, rate and pauses. Never estimate
                // the new position by adding time spent asleep to a stale seek.
                let target = if waited {
                    recovering = true;
                    last_recovery = Some(Instant::now());
                    super::video_ui::heard_now().unwrap_or(at)
                } else {
                    at
                };
                at_end = !seek(target, &mut skip_before)?;
            } else if !opened
                && last_recovery.is_none()
                && waited
                && let Some(target) = recovery_target(start_at, super::video_ui::heard_now())
            {
                recovering = true;
                last_recovery = Some(Instant::now());
                at_end = !seek(target, &mut skip_before)?;
            }
            if at_end {
                // At the end: wait for a seek (or the end of the video).
                loop {
                    if stop.load(Ordering::SeqCst) {
                        return Ok(());
                    }
                    match commands.recv_timeout(Duration::from_millis(100)) {
                        Ok(command) => {
                            pending = Some(command);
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
            let read = reader.ReadSample(
                video,
                0,
                None,
                Some(&mut flags),
                Some(&mut stamp),
                Some(&mut sample),
            );
            if !opened || read.is_err() {
                trace(format!(
                    "ReadSample: {read:?}, flags {flags:#x}, time {:.3} s, a sample {}",
                    stamp as f64 / 1e7,
                    sample.is_some()
                ));
            }
            if read.is_err() {
                return Err(network_or(Failure::NoDecoder));
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                at_end = true;
                continue;
            }
            // The picture changed size on the way (a stream that steps up or down): frames
            // copied at the old size came out as torn stripes. Read the new size when the output
            // is still RGB32.
            if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0
                && let Ok(current) = reader.GetCurrentMediaType(video)
                && current
                    .GetGUID(&MF_MT_SUBTYPE)
                    .is_ok_and(|g| g == MFVideoFormat_RGB32)
                && let Ok(size) = current.GetUINT64(&MF_MT_FRAME_SIZE)
            {
                let (w, h) = ((size >> 32) as u32, size as u32);
                if w > 0 && h > 0 && (w, h) != (width, height) {
                    trace(format!("picture size {width}x{height} -> {w}x{h}"));
                    (width, height) = (w, h);
                }
            }
            let Some(sample) = sample else { continue };
            // Read from its start (no seek yet): its first frame is the picture's time 0, what
            // ever the file says (a delay within half a second).
            if !zeroed && skip_before < 0. {
                zeroed = true;
                let first = stamp as f64 / 1e7;
                if (first - offset.get()).abs() < 0.5 && first.abs() < 0.5 {
                    offset.set(first);
                }
            }
            let pts = stamp as f64 / 1e7 - offset.get();
            if pts < skip_before {
                continue;
            }
            // ReadSample itself may have waited for the server. Keep the last good frame
            // instead of handing the window a rapid sequence of frames from the outage.
            let heard = super::video_ui::heard_now();
            if let Some(target) = recovery_target(pts, heard) {
                recovering = true;
                if last_recovery.is_none_or(|at| at.elapsed() >= Duration::from_secs(4)) {
                    last_recovery = Some(Instant::now());
                    pending = Some(Command::Seek(target, generation));
                }
                continue;
            }
            if recovering && heard.is_some_and(|now| now - pts > 0.08) {
                continue;
            }
            recovering = false;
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
            let need = row.saturating_mul(height as usize);
            // A frame whose rows or total size are shorter than the picture's size says (a size
            // change not told): skip it rather than read past its buffer.
            let short_height = two_d
                .GetContiguousLength()
                .is_ok_and(|len| (len as usize) < need);
            if (pitch.unsigned_abs() as usize) < row || short_height {
                let _ = two_d.Unlock2D();
                continue;
            }
            let mut bgra = vec![0u8; need];
            for y in 0..height as usize {
                let from = scan0.offset(y as isize * pitch as isize);
                std::ptr::copy_nonoverlapping(from, bgra[y * row..].as_mut_ptr(), row);
            }
            let _ = two_d.Unlock2D();
            // RGB32's fourth byte is not alpha; GPUI would draw the picture see-through.
            for p in bgra.as_chunks_mut::<4>().0 {
                p[3] = 255;
            }
            // The glow's small picture, from this frame (no second decoder).
            let glow = (GLOW.load(Ordering::Relaxed) && (pts - last_glow).abs() >= GLOW_EVERY)
                .then(|| glow_maker.make(&bgra, width as usize, height as usize))
                .flatten();
            if glow.is_some() {
                last_glow = pts;
            }
            let Some(picture) = image::RgbaImage::from_raw(width, height, bgra) else {
                continue;
            };
            let image = Arc::new(gpui::RenderImage::new(vec![image::Frame::new(picture)]));
            if !opened {
                opened = true;
                trace(format!(
                    "FIRST FRAME at {pts:.3} s, {} ms after the start",
                    began.elapsed().as_millis()
                ));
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
                glow,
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
                        if let Ok(command) = commands.recv_timeout(Duration::from_millis(5)) {
                            pending = Some(command);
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
    use super::*;
    use std::{
        collections::VecDeque,
        io::{Read, Write},
        net::{TcpListener, TcpStream},
    };

    /// What the fake server does with the next request.
    #[derive(Clone, Copy, Debug)]
    enum Act {
        /// Sends this many bytes of the part, then drops the line.
        Drop(usize),
        /// Sends this many bytes, then sends nothing more (longer than the reader's time).
        Stall(usize),
        /// Refuses the link (as after a change of network).
        Refuse,
        Throttle(u16, &'static str),
    }

    /// A fake picture server on this computer (DESIGN part 18, point 7): 5 MB of made-up
    /// bytes, in ranges; it drops, stalls, refuses, or is gone, as the test says.
    struct Fake {
        port: u16,
        acts: Arc<Mutex<VecDeque<Act>>>,
        /// While set: every connection is closed at once (no network).
        down: Arc<AtomicBool>,
        /// Connections closed while `down`.
        closed: Arc<AtomicU64>,
        /// The requests seen: (the path, where the range starts).
        seen: Arc<Mutex<Vec<(String, u64)>>>,
    }

    const SIZE: usize = 5 * 1024 * 1024;

    fn byte(i: usize) -> u8 {
        (i * 7 % 251) as u8
    }

    fn fake() -> Fake {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let acts = Arc::new(Mutex::new(VecDeque::new()));
        let down = Arc::new(AtomicBool::new(false));
        let seen = Arc::new(Mutex::new(vec![]));
        let closed = Arc::new(AtomicU64::new(0));
        let (a, d, c, s) = (acts.clone(), down.clone(), closed.clone(), seen.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (a, d, c, s) = (a.clone(), d.clone(), c.clone(), s.clone());
                std::thread::spawn(move || answer(stream, &a, &d, &c, &s));
            }
        });
        Fake {
            port,
            acts,
            down,
            closed,
            seen,
        }
    }

    fn answer(
        mut stream: TcpStream,
        acts: &Mutex<VecDeque<Act>>,
        down: &AtomicBool,
        closed: &AtomicU64,
        seen: &Mutex<Vec<(String, u64)>>,
    ) {
        if down.load(Ordering::SeqCst) {
            closed.fetch_add(1, Ordering::SeqCst);
            return;
        }
        let mut head = vec![];
        let mut one = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            if stream.read(&mut one).unwrap_or(0) == 0 {
                return;
            }
            head.push(one[0]);
        }
        let head = String::from_utf8_lossy(&head).to_string();
        let path = head.split_whitespace().nth(1).unwrap_or("").to_string();
        let range = head
            .lines()
            .find_map(|l| {
                l.to_ascii_lowercase()
                    .strip_prefix("range: bytes=")
                    .map(String::from)
            })
            .unwrap_or_default();
        let (from, to) = range.split_once('-').unwrap();
        let from: usize = from.trim().parse().unwrap();
        let to: usize = to.trim().parse::<usize>().unwrap().min(SIZE - 1);
        seen.lock().unwrap().push((path, from as u64));
        let act = acts.lock().unwrap().pop_front();
        if let Some(Act::Throttle(status, delay)) = act {
            let _ = write!(
                stream,
                "HTTP/1.1 {status} Wait\r\nRetry-After: {delay}\r\nDate: Sun, 06 Nov 1994 08:49:37 GMT\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            return;
        }
        if let Some(Act::Refuse) = act {
            let _ = stream.write_all(
                b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
            return;
        }
        let body: Vec<u8> = (from..=to).map(byte).collect();
        let _ = stream.write_all(
            format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{to}/{SIZE}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .as_bytes(),
        );
        match act {
            Some(Act::Drop(n)) => {
                let _ = stream.write_all(&body[..n]);
            }
            Some(Act::Stall(n)) => {
                let _ = stream.write_all(&body[..n]);
                let _ = stream.flush();
                std::thread::sleep(Duration::from_secs(3));
            }
            _ => {
                let _ = stream.write_all(&body);
            }
        }
    }

    #[test]
    fn server_wait_is_bounded_and_only_applies_to_throttles() {
        let delay = |status, text| picture_retry(status, text, 784111777).map(|d| d.as_secs());
        assert_eq!(delay(429, None), Some(300));
        assert_eq!(delay(429, Some("-1")), Some(300));
        assert_eq!(delay(503, Some(" 0 ")), Some(1));
        assert_eq!(delay(503, Some(" 7200 ")), Some(7200));
        assert_eq!(delay(503, Some("999999999999999999999")), Some(86400));
        assert_eq!(delay(503, Some("Sun, 06 Nov 1994 08:49:47 GMT")), Some(10));
        assert_eq!(delay(503, Some("Sun, 06 Nov 1994 08:49:36 GMT")), None);
        assert_eq!(delay(503, Some("n/a")), None);
        assert_eq!(delay(403, Some("90")), None);
    }

    #[test]
    fn one_probe_and_a_later_shorter_wait_cannot_reset_the_deadline() {
        let origin = "https://probe.invalid";
        defer_picture(origin, Duration::ZERO);
        // Renewal before sending leaves a single probe, even with several readers.
        drop(admit_picture(origin, true).unwrap().unwrap());
        let mut probe = admit_picture(origin, true).unwrap().unwrap();
        probe.sent = true;
        assert!(admit_picture(origin, true).is_err());
        defer_picture(origin, Duration::from_secs(7200));
        defer_picture(origin, Duration::from_secs(2));
        drop(probe);
        assert!(matches!(admit_picture(origin, true), Err(left) if left.as_secs() > 7100));
        assert!(admit_picture("https://other.invalid", true).is_ok());
    }

    #[test]
    fn throttled_ranges_survive_switches_and_network_wakes() {
        let server = fake();
        server.acts.lock().unwrap().extend([
            Act::Throttle(429, "1"),
            Act::Throttle(503, "Sun, 06 Nov 1994 08:49:38 GMT"),
        ]);
        let reader = |path: &str| {
            let link = PictureLink {
                url: format!("http://127.0.0.1:{}/{path}", server.port),
                ..Default::default()
            };
            Ranged::bare(link, Arc::new(|_| panic!("not a refusal")), Arc::default()).unwrap()
        };
        let began = Instant::now();
        assert!(reader("warm").fetch_span(0, 8).is_err());
        assert!(reader("warm-again").fetch_span(0, 8).is_err());
        assert_eq!(server.seen.lock().unwrap().len(), 1);
        let mut file = reader("switch");
        file.patient = true;
        let read = std::thread::spawn(move || {
            let (bytes, _) = file.fetch_span(42, 8).unwrap();
            assert_eq!(file.asked.load(Ordering::SeqCst), 1);
            bytes
        });
        std::thread::sleep(Duration::from_millis(100));
        network_back();
        assert_eq!(read.join().unwrap(), (42..50).map(byte).collect::<Vec<_>>());
        assert!(began.elapsed() >= Duration::from_secs(2));
        assert_eq!(
            *server.seen.lock().unwrap(),
            vec![
                ("/warm".into(), 0),
                ("/switch".into(), 42),
                ("/switch".into(), 42),
            ]
        );
    }

    #[test]
    fn a_long_wait_stops_with_the_reader() {
        let server = fake();
        let url = format!("http://127.0.0.1:{}", server.port);
        defer_picture(&url, Duration::from_secs(7200));
        let stop = Arc::new(AtomicBool::new(false));
        let mut file = Ranged::bare(
            PictureLink {
                url,
                ..Default::default()
            },
            Arc::new(|_| panic!("no link needed")),
            stop.clone(),
        )
        .unwrap();
        file.patient = true;
        let file = Arc::new(file);
        let worker = file.clone();
        let read = std::thread::spawn(move || worker.fetch_span(0, 8));
        let began = Instant::now();
        while !file.waited.load(Ordering::Acquire) && began.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(5));
        }
        stop.store(true, Ordering::SeqCst);
        assert!(read.join().unwrap().is_err());
        assert!(file.waited.load(Ordering::Acquire));
        assert!(began.elapsed() < Duration::from_secs(2));
        assert!(server.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn a_blocked_reader_keeps_only_the_latest_seek_and_uses_audible_time() {
        let (tx, rx) = mpsc::channel();
        tx.send(Command::Seek(17., 5)).unwrap();
        tx.send(Command::Seek(0., 6)).unwrap();
        tx.send(Command::Seek(15., 5)).unwrap();
        assert!(matches!(
            latest_seek(&rx, Some(Command::Seek(42., 4))),
            Some(Command::Seek(0., 6))
        ));
        assert_eq!(recovery_target(2., Some(61.5)), Some(61.5));
        assert_eq!(recovery_target(2., Some(2.1)), None);
        assert_eq!(recovery_target(2., None), None);
    }

    /// The five cases of DESIGN part 18 for the picture's reader, against the fake server:
    /// a part that breaks off, one that stalls, a refused link (twice), and no network for
    /// longer than the long limit. Times are 20 times shorter than in the app.
    #[test]
    fn the_picture_comes_back_after_the_network() {
        let server = fake();
        let at = |path: &str| PictureLink {
            url: format!("http://127.0.0.1:{}/{path}", server.port),
            ..Default::default()
        };
        let fresh_links = Arc::new(AtomicU64::new(0));
        let refresh: Refresh = {
            let (fresh_links, at) = (fresh_links.clone(), at("fresh"));
            Arc::new(move |refused| {
                assert!(refused);
                fresh_links.fetch_add(1, Ordering::SeqCst);
                Ok(at.clone())
            })
        };
        let (tx, notes) = mpsc::channel();
        let mut file =
            Ranged::bare(at("first"), refresh, Arc::new(AtomicBool::new(false))).unwrap();
        file.patient = true;
        file.notes = Some(tx);
        file.length = SIZE as u64;
        let whole = |index: u64, got: &[u8]| {
            let start = (index * PART) as usize;
            got.len() == PART as usize && got.iter().enumerate().all(|(i, b)| *b == byte(start + i))
        };
        let starts = |seen: &Mutex<Vec<(String, u64)>>| -> Vec<u64> {
            seen.lock().unwrap().drain(..).map(|(_, at)| at).collect()
        };

        // 1. The line breaks in the middle of a part: tried again from the same byte.
        server.acts.lock().unwrap().push_back(Act::Drop(300_000));
        let (got, _) = file.fetch(0).unwrap();
        assert!(whole(0, &got));
        assert_eq!(starts(&server.seen), vec![0, 300_000]);

        // 2. A request stalls: after the reader's time, from the byte where it stood.
        server.acts.lock().unwrap().push_back(Act::Stall(100_000));
        let began = Instant::now();
        let (got, _) = file.fetch(1).unwrap();
        assert!(whole(1, &got));
        assert_eq!(starts(&server.seen), vec![PART, PART + 100_000]);
        assert!(
            began.elapsed() < Duration::from_secs(3),
            "{:?}",
            began.elapsed()
        );

        // 3. The link is refused (a new address): a fresh link, the same byte; and once more
        // (Wi-Fi, 5G, Wi-Fi), never sooner than the gap after the first.
        server.acts.lock().unwrap().push_back(Act::Refuse);
        let (got, _) = file.fetch(2).unwrap();
        assert!(
            got.iter()
                .enumerate()
                .all(|(i, b)| *b == byte(2 * PART as usize + i))
        );
        let first_refusal = Instant::now();
        server.acts.lock().unwrap().push_back(Act::Drop(50_000));
        server.acts.lock().unwrap().push_back(Act::Refuse);
        let (got, _) = file.fetch(0).unwrap();
        assert!(whole(0, &got));
        assert!(first_refusal.elapsed() >= refusal_gap() - Duration::from_millis(50));
        assert_eq!(fresh_links.load(Ordering::SeqCst), 2);
        let seen: Vec<(String, u64)> = server.seen.lock().unwrap().drain(..).collect();
        assert_eq!(
            seen,
            vec![
                ("/first".into(), 2 * PART),
                ("/fresh".into(), 2 * PART),
                ("/fresh".into(), 0),
                ("/fresh".into(), 50_000),
                ("/fresh".into(), 50_000),
            ]
        );

        // 4. No network for longer than the long limit: the read waits (the waits grow), the
        // player is told, and the part comes when the network is back, at once when it says so.
        server.down.store(true, Ordering::SeqCst);
        let file = Arc::new(file);
        let reader = {
            let file = file.clone();
            std::thread::spawn(move || file.fetch(1).map(|(got, _)| got))
        };
        std::thread::sleep(long_limit() + Duration::from_millis(500));
        assert_eq!(notes.try_recv().ok(), Some(Note::Offline(true)));
        // About 1, 2, 4, 8, then 15 s apart (here 20 times less): about 12 tries, not hundreds.
        let tries = server.closed.load(Ordering::SeqCst);
        assert!(
            (6..=16).contains(&tries),
            "{tries} tries while the network was gone"
        );
        server.down.store(false, Ordering::SeqCst);
        let back = Instant::now();
        network_back();
        let got = reader.join().unwrap().unwrap();
        assert!(whole(1, &got));
        assert!(
            back.elapsed() < Duration::from_millis(400),
            "{:?}",
            back.elapsed()
        );
        assert_eq!(notes.try_recv().ok(), Some(Note::Offline(false)));
        // The picture's requests stayed in their count (failed tries are not counted).
        assert!(file.asked.load(Ordering::SeqCst) <= 12);
    }

    /// The header read ahead ends at the first fragment; a longer header asks for its size.
    #[test]
    fn the_header_ends_at_the_first_fragment() {
        fn boxed(kind: &[u8; 4], size: usize) -> Vec<u8> {
            let mut out = (size as u32).to_be_bytes().to_vec();
            out.extend_from_slice(kind);
            out.resize(size, 0);
            out
        }
        let file = [
            boxed(b"ftyp", 24),
            boxed(b"moov", 1000),
            boxed(b"sidx", 200),
            boxed(b"moof", 500),
        ]
        .concat();
        assert_eq!(super::head_end(&file, 50_000), Ok(1224));
        // Only the first 300 bytes: the header needs all of `moov` and the next box's start.
        assert_eq!(
            super::head_end(&file[..300], 50_000),
            Err(Some(24 + 1000 + 16))
        );
        // The whole file is its header.
        assert_eq!(super::head_end(&file[..1224], 1224), Ok(1224));
    }

    /// A `moov` with one video track whose edit list cuts 1024 of 15360 (2 frames at 30 fps).
    #[test]
    fn an_edit_list_leaves_nothing_to_take_off() {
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
        // Media Foundation applies an edit list itself: nothing to take off.
        assert_eq!(super::start_offset(&file), 0.);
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
