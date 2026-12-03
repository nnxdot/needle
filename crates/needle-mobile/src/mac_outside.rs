//! The outside player and Apple Music for the Mac app, as JSON of the core's own types (as
//! `mac.rs` gives rich data to Swift). Registering the player, its events, and the sign-in are
//! the phones' calls (`outside.rs`), which work on the Mac too.
use crate::{Needle, NeedleError, Result};
use needle_core::{apple_music::source as am, outside};
use serde_json::json;

fn to_json<T: serde::Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|e| NeedleError::Failed(e.to_string()))
}

#[uniffi::export]
impl Needle {
    /// The playing song: `{ abilities: Abilities, outside: null | { player, name, state,
    /// reason, plain } }` (`Abilities` as the core has it; `state` as in `OutsideNow`).
    pub fn playing_outside_json(&self) -> Result<String> {
        let state = self.player.state();
        let outside = state.outside.map(|now| {
            let (reason, plain) = match &now.state {
                outside::PlayerState::Failed(reason) => {
                    (Some(reason.code()), Some(reason.plain(&now.name)))
                }
                _ => (None, None),
            };
            json!({
                "player": now.player,
                "name": now.name,
                "state": now.state.name(),
                "reason": reason,
                "plain": plain,
            })
        });
        to_json(&json!({ "abilities": state.abilities, "outside": outside }))
    }

    /// What each song up next can do, from `offset`, at most `limit`: `[Abilities]`, in the
    /// order of `queue_entries`.
    pub fn queue_abilities_json(&self, offset: u32, limit: u32) -> Result<String> {
        let list: Vec<outside::Abilities> = self
            .player
            .state()
            .queue
            .iter()
            .skip(offset as usize)
            .take(limit as usize)
            .map(|q| outside::abilities(&q.track))
            .collect();
        to_json(&list)
    }

    /// What these library songs can do: `{ id: Abilities }` (missing ids are left out).
    pub fn abilities_json(&self, ids: Vec<String>) -> Result<String> {
        let map: std::collections::BTreeMap<String, outside::Abilities> = self
            .library
            .tracks_by_ids(&ids)?
            .iter()
            .map(|t| (t.id.clone(), outside::abilities(t)))
            .collect();
        to_json(&map)
    }

    /// Apple Music's sign-in and library: the core's `Status` (`signed_in`, `storefront`,
    /// `songs`, `last_sync`, `syncing`, `error`, `has_player`), with `started` and `mark`.
    pub fn apple_music_status_json(&self) -> Result<String> {
        let status = am::current().map(|s| s.status());
        let mut value = serde_json::to_value(status.clone().unwrap_or_default())
            .map_err(|e| NeedleError::Failed(e.to_string()))?;
        value["started"] = json!(status.is_some());
        value["has_player"] = json!(outside::has_player(am::PLAYER));
        value["mark"] = json!(am::MARK_PLACEHOLDER);
        to_json(&value)
    }
}
