//! Tools that rest for one song (DESIGN part 8). The core says what the playing song can do
//! (`PlaybackState::abilities`); a tool it cannot use is greyed while that song plays, with one
//! quiet line, and works again by itself with the next song that can use it. No setting is
//! ever written here, and nothing is said at a song change.
use super::{AppView, pal};
use gpui::{prelude::*, *};

/// A tool that may rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// The equalizer and the sound effects.
    Eq,
    Crossfade,
    /// Speed and pitch (one tool pane).
    Speed,
    Stems,
    /// The visualizer drawn from the sound (the drawn one takes its place).
    RealVisualizer,
    AbLoop,
    /// Speaker groups, casting, exclusive and USB output.
    Speakers,
    TimingEditor,
    /// Needle's own volume (an outside player that keeps its own: the system's volume).
    Volume,
}

/// The one line every resting tool shows: `from` is where the song is from ("Apple Music").
pub fn rest_line(from: &str) -> String {
    format!("Not for {from} songs. It comes back with the next song that can use it.")
}

/// The line for a tool page the listener is working in (stems open, the timing editor): it
/// waits, and never closes by itself.
pub fn waiting_line(from: &str) -> String {
    format!(
        "The song playing now is from {from}, so this waits. Your work stays, and it goes on with the next song that can use it."
    )
}

impl AppView {
    /// Whether `tool` rests for the playing song. Nothing playing: nothing rests.
    pub(super) fn resting(&self, tool: Tool) -> bool {
        if self.playback.current.is_none() {
            return false;
        }
        let a = &self.playback.abilities;
        !match tool {
            Tool::Eq => a.eq_and_effects,
            Tool::Crossfade => a.crossfade,
            Tool::Speed => a.speed && a.pitch,
            Tool::Stems => a.stems,
            Tool::RealVisualizer => a.real_visualizer,
            Tool::AbLoop => a.ab_loop,
            Tool::Speakers => a.needle_speakers,
            Tool::TimingEditor => a.lyrics_timing_editor,
            Tool::Volume => a.needle_volume,
        }
    }

    /// Where the playing song is from, for the line.
    pub(super) fn playing_from(&self) -> String {
        if let Some(now) = &self.playback.outside {
            return now.name.clone();
        }
        self.playback
            .current
            .as_ref()
            .and_then(|i| super::marks::track_source_name(&i.track))
            .unwrap_or_else(|| "these".into())
    }

    /// The quiet line under a resting tool, or none when it works.
    pub(super) fn rest_note(&self, tool: Tool, cx: &App) -> Option<Div> {
        self.resting(tool).then(|| {
            div()
                .text_size(px(12.))
                .text_color(pal(cx).ink_3)
                .child(rest_line(&self.playing_from()))
        })
    }

    /// A settings row for `tool`: greyed with the line under it while it rests, else as it is.
    pub(super) fn rest_wrap(&self, tool: Tool, row: Div, cx: &App) -> Div {
        match self.rest_note(tool, cx) {
            Some(note) => div()
                .flex()
                .flex_col()
                .child(row.opacity(0.5))
                .child(note.px(px(14.)).pt_1()),
            None => row,
        }
    }

    /// The same as a tooltip text, for a greyed button.
    pub(super) fn rest_tip(&self, tool: Tool) -> Option<String> {
        self.resting(tool).then(|| rest_line(&self.playing_from()))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn says_it_the_same_way() {
        assert_eq!(
            super::rest_line("Apple Music"),
            "Not for Apple Music songs. It comes back with the next song that can use it."
        );
    }
}
