//! A small real check of a catalogue plugin's link stream (not shipped, not run by the tests).
//!
//!     cargo run -p needle-core --example link_play -- <plugin folder> "<search text>"
//!
//! It copies the plugin from its folder into a fresh library in a temporary folder, loads it
//! through Needle's real plugin host, turns it on, searches once, asks for the first song's
//! stream, and plays it through the core's stream path (the same decoder the player appends)
//! into nothing, at real-time speed, for 20 seconds. No sound device is opened. It prints the
//! time to the first sound, the download's speed, its requests, and any 403. One song, at
//! most 2 tries, at most 40 requests for the song's media.
use anyhow::{Context, Result, bail};
use needle_core::{
    catalogue::{self, Kind},
    database::Library,
    plugins::{PluginEvent, PluginHost},
    sources,
};
use rodio::Source;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

const PLAY_FOR: Duration = Duration::from_secs(20);
const MOST_REQUESTS: usize = 40;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(folder), Some(query)) = (args.first(), args.get(1)) else {
        bail!("usage: link_play <plugin folder> \"<search text>\"");
    };
    let folder = PathBuf::from(folder);
    // The plugin thread runs JavaScript on its own big stack; this one only waits.
    let work = std::thread::Builder::new().stack_size(16 << 20).spawn({
        let query = query.clone();
        move || run(&folder, &query)
    })?;
    work.join()
        .map_err(|_| anyhow::anyhow!("the check stopped"))?
}

fn plugin_id(folder: &Path) -> Result<String> {
    let manifest = std::fs::read_to_string(folder.join("plugin.toml"))?;
    manifest
        .lines()
        .find_map(|l| {
            let (key, value) = l.split_once('=')?;
            (key.trim() == "id").then(|| value.trim().trim_matches('"').to_string())
        })
        .context("plugin.toml has no id")
}

fn run(folder: &Path, query: &str) -> Result<()> {
    let data = tempfile::tempdir()?;
    needle_core::logfile::init(data.path());
    let library = Library::open(data.path())?;
    let id = plugin_id(folder)?;
    let into = library.directory.join("plugins").join(&id);
    std::fs::create_dir_all(&into)?;
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if path.is_file() && !name.starts_with('.') {
            std::fs::copy(&path, into.join(&name))?;
        }
    }
    let host = PluginHost::start(library.clone(), Default::default(), |_| {});
    let began = Instant::now();
    while !host.plugins().iter().any(|p| p.manifest.id == id) {
        if began.elapsed() > Duration::from_secs(20) {
            bail!("the plugin did not load");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    host.send(PluginEvent::Enable(id.clone(), true));
    while host.catalogues().is_empty() {
        if began.elapsed() > Duration::from_secs(20) {
            bail!("the catalogue source did not start");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let source = catalogue::source(&host, &id).context("no catalogue source")?;
    let found = source.search(query, &[Kind::Song], 0)?;
    let song = found.songs.first().context("the search found no song")?;
    println!("song: {} ({} s)", song.title, song.duration);
    let track = catalogue::song_track(song);
    let cache = data.path().join("stream-cache");
    let plain = |_: &str, _: &str| -> Result<String> { bail!("not a server song") };
    let links: Arc<sources::LinkResolver> = {
        let host = host.clone();
        Arc::new(move |source, id, failed| catalogue::resolve(&host, source, id, failed))
    };

    let mut tries = 0;
    let result = loop {
        tries += 1;
        let asked = Instant::now();
        match sources::open_with_links(&track, &cache, &plain, Some(&links)) {
            Ok(decoder) => break Ok((decoder, asked)),
            Err(error) if tries < 2 => println!("try {tries} failed: {error:#}"),
            Err(error) => break Err(error),
        }
    };
    let (mut decoder, asked) = result?;
    let first = decoder.next();
    let to_first = asked.elapsed();
    // The download began when the link came: the time before it is the source's own.
    let since_link = sources::stream_stats_in(&cache, &track).map_or(0., |s| s.seconds);
    println!(
        "first sound: {:.2} s after asking for the stream, {:.2} s after the link came ({})",
        to_first.as_secs_f64(),
        since_link,
        if first.is_some() {
            "a sample"
        } else {
            "nothing"
        }
    );
    println!(
        "format: {:?}, {} Hz, {} channels",
        sources::link_format(&track.id),
        decoder.sample_rate(),
        decoder.channels()
    );
    // Real time: as many samples as a sound device would take, each 50 ms.
    let per_second = decoder.sample_rate() as f64 * decoder.channels() as f64;
    let started = Instant::now();
    let mut taken = 0f64;
    let mut ended = false;
    // How fast the first parts came: bytes over the download's time while it was not waiting
    // for the player (the first parts come one after the other).
    let mut first_parts: Option<(u64, f64)> = None;
    while started.elapsed() < PLAY_FOR {
        if first_parts.is_none()
            && let Some(stats) = sources::stream_stats_in(&cache, &track)
            && (stats.received >= 3 * 512 * 1024 || stats.done)
        {
            first_parts = Some((stats.received, stats.seconds));
        }
        let due = started.elapsed().as_secs_f64() * per_second;
        while taken < due {
            if decoder.next().is_none() {
                ended = true;
                break;
            }
            taken += 1.;
        }
        if ended {
            break;
        }
        if let Some(stats) = sources::stream_stats_in(&cache, &track)
            && stats.requests > MOST_REQUESTS
        {
            bail!("more than {MOST_REQUESTS} requests: stopped");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    println!(
        "played {:.1} s of sound in {:.1} s{}",
        taken / per_second,
        started.elapsed().as_secs_f64(),
        if ended { " (the song ended)" } else { "" }
    );
    drop(decoder);
    std::thread::sleep(Duration::from_millis(300));
    if let Some(stats) = sources::stream_stats_in(&cache, &track) {
        let speed = stats.received as f64 / stats.seconds.max(0.001) / 1024.;
        println!(
            "download: {} KB of {} KB, {} requests, {} answered 403, {:.0} KB/s over {:.1} s{}",
            stats.received / 1024,
            stats.total.map_or(0, |t| t / 1024),
            stats.requests,
            stats.forbidden,
            speed,
            stats.seconds,
            if stats.done { ", whole" } else { "" }
        );
    }
    if let Some((bytes, seconds)) = first_parts {
        println!(
            "the first {} KB came in {:.2} s: {:.0} KB/s",
            bytes / 1024,
            seconds,
            bytes as f64 / seconds.max(0.001) / 1024.
        );
    }
    println!("tries: {tries}");
    host.send(PluginEvent::Shutdown);
    Ok(())
}
