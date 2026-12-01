//! Needle's heart on a song of a source that takes likes on the listener's account (a plugin
//! with "like" in its capabilities, signed in: see [`crate::web_sign_in`]).
//!
//! The heart likes the song on the service as the listener taps it: one `like_song(id, liked)`
//! call (one request), never again on its own and never in a loop. The heart's state comes from
//! the service (its answers' `liked`, and the listener's last like) where it is known, else
//! from Needle's own favourite. A failed like changes nothing: the app puts the heart back and
//! shows the plain line. Signed out (or a source without likes), the heart is Needle's own
//! favourite only, as for every other song.
use crate::{model::Track, plugins::PluginHost};
use anyhow::{Result, bail};

/// The source and the service's id of a song whose source takes likes now; `None` for any
/// other song (a file, another source, signed out).
pub fn target(track: &Track) -> Option<(String, String)> {
    if crate::video::is_video(track) {
        return None;
    }
    let (source, id) = track.source()?;
    crate::web_sign_in::account(source)
        .can()
        .like
        .then(|| (source.to_string(), id))
}

/// Whether the account likes the song, as the service said (or the listener's last like);
/// `None` when it is not known, or the song's source takes no likes now.
pub fn liked(track: &Track) -> Option<bool> {
    let (source, id) = target(track)?;
    crate::web_sign_in::liked(&source, &id)
}

/// The plain line for a like the service did not take.
pub fn not_taken(source: &str) -> String {
    let name = crate::catalogue::source_name(source).unwrap_or_else(|| source.to_string());
    format!("{name} did not take the like.")
}

/// Like the song on its source's account (`liked` false: take the like away). One request.
/// `Err` with the plain line when the source did not take it (its own no, no network, the
/// session ended); the state known stays as it was.
pub fn like(host: &PluginHost, track: &Track, liked: bool) -> Result<()> {
    let Some((source, id)) = target(track) else {
        bail!("This song's source takes no likes");
    };
    let answer = host.catalogue_call(&source, "like_song", vec![id.clone().into(), liked.into()]);
    match answer {
        Ok(value) if value["error"].as_str().is_none_or(|e| e.trim().is_empty()) => {
            crate::web_sign_in::note_liked(&source, &id, liked);
            Ok(())
        }
        Ok(value) => {
            crate::logfile::info(format!(
                "A like was not taken: {}",
                value["error"].as_str().unwrap_or_default()
            ));
            bail!(not_taken(&source))
        }
        Err(error) => {
            crate::logfile::info(format!("A like was not taken: {error:#}"));
            bail!(not_taken(&source))
        }
    }
}
