//! Music videos for the Mac app, as JSON of the core's own types (as `mac.rs` gives rich data
//! to Swift). The catalogue pages' JSON (`catalogue_page_json`, `catalogue_search_json`)
//! already carry `videos`; the switch, the clock listener, the latency, the picture shape and
//! `fresh_picture` are the phones' calls (`video.rs`), which work on the Mac too.
use crate::{Needle, NeedleError, Result};
use needle_core::{
    audio::{Command, QueueItem},
    catalogue as core, video,
};
use serde_json::json;

fn failed(error: impl std::fmt::Display) -> NeedleError {
    NeedleError::Failed(error.to_string())
}

#[uniffi::export]
impl Needle {
    /// The playing item's video part: `{ is_video, picture: PictureLink | null, other_version:
    /// { is_video, title, still, picture: PictureLink | null } | null, clock: Clock, switch_state: "none" | "getting_ready" |
    /// "blending", switch_picture: PictureLink | null }` (the core's types).
    pub fn playing_video_json(&self) -> Result<String> {
        let state = self.player.state();
        let track = state.current.as_ref().map(|c| &*c.track);
        let other = track.and_then(video::other_version).map(|o| {
            json!({
                "is_video": video::is_video(&o),
                "title": o.title,
                // The picture to show at once at the press (DESIGN part 17).
                "still": track.and_then(video::other_still).unwrap_or_default(),
                // Its picture link once get-ready ran (a PictureLink, or null).
                "picture": video::picture_for(&o),
            })
        });
        let value = json!({
            "is_video": track.is_some_and(video::is_video),
            "picture": track.and_then(video::picture_for),
            "other_version": other,
            "clock": state.clock,
            "switch_state": state.switch.name(),
            "switch_picture": state.switch_other.as_ref().and_then(video::picture_for),
            // A video of a song shows (and sends) the song's title.
            "shown_title": track.filter(|t| video::song_id_of(t).is_some()).map(video::shown_title),
        });
        serde_json::to_string(&value).map_err(failed)
    }

    /// Play catalogue music videos (JSON: `[CatalogueVideo]`, as the pages give them) from
    /// `start`.
    pub fn play_catalogue_videos_json(&self, videos_json: String, start: u32) -> Result<()> {
        let videos: Vec<core::CatalogueVideo> =
            serde_json::from_str(&videos_json).map_err(failed)?;
        let items: Vec<QueueItem> = videos
            .iter()
            .map(|v| QueueItem {
                track: core::video_track(v).into(),
                reason: "From a music source".into(),
            })
            .collect();
        if !items.is_empty() {
            let start = (start as usize).min(items.len() - 1);
            self.player.send(Command::PlayAt(items, start));
        }
        Ok(())
    }
}
