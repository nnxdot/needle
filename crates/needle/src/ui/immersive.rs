//! Full screen: the big player (made like the phone's) across the whole screen; its top strip
//! and its tools fade away while the pointer rests and the music plays.
use super::{AppView, motion, pal};
use gpui::{prelude::*, *};
use std::time::{Duration, Instant};

/// How long the pointer rests before the controls fade.
const IDLE: Duration = Duration::from_secs(3);

impl AppView {
    /// Enter or leave immersive mode, taking the window to full screen and back.
    pub(super) fn set_immersive(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.immersive == on {
            return;
        }
        self.immersive = on;
        self.immersive_moved = Instant::now();
        if on {
            // Remember the window's size, to give it back afterwards: leaving full screen can
            // otherwise leave the window as large as the screen.
            self.immersive_restore =
                (!window.is_maximized() && !window.is_fullscreen()).then(|| window.viewport_size());
        }
        // Leaving undoes what entering did, even when the system has not reported full screen
        // yet (entering and leaving quickly): asking the window would say it is not.
        // A quiet test copy (debug builds, NEEDLE_TEST_QUIET) draws full screen's layout in its
        // window off the screens: the system's full screen would put it on a display.
        #[cfg(debug_assertions)]
        let quiet = std::env::var_os("NEEDLE_TEST_QUIET").is_some();
        #[cfg(not(debug_assertions))]
        let quiet = false;
        // Windows: disable DWM system backdrop (Mica/Acrylic) before entering borderless
        // fullscreen so DWM does not clash with the fullscreen DirectComposition surface, and
        // restore it when leaving.
        self.update_glass(window, cx);
        if quiet {
        } else if on {
            self.immersive_toggled = !window.is_fullscreen();
            if self.immersive_toggled {
                window.toggle_fullscreen();
            }
        } else if std::mem::take(&mut self.immersive_toggled) {
            window.toggle_fullscreen();
        }
        if !on
            && !quiet
            && let Some(size) = self.immersive_restore.take()
        {
            // After the system has taken the window out of full screen.
            cx.spawn_in(window, async move |_, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let _ = cx.update(|window, _| {
                    if !window.is_fullscreen() && !window.is_maximized() {
                        window.resize(size);
                    }
                });
            })
            .detach();
        }
        // Bring the sung line into view as the lyrics appear.
        self.lyric_glide = on && self.lyric_line.is_some();
        window.focus(&self.focus);
        cx.notify();
    }

    /// Whether the playing song has lyrics to show.
    pub(super) fn has_lyrics(&self) -> bool {
        let current = self.playback.current.as_ref().map(|c| &c.track.id);
        matches!(&self.lyrics, Some((id, Some(lyrics)))
            if Some(id) == current && !lyrics.instrumental
                && (!lyrics.lines.is_empty() || !lyrics.plain.trim().is_empty()))
    }

    /// The song's moving cover, an animated WebP or GIF beside its file, looked up once per
    /// song (Settings › Appearance › Moving covers). The computer plays no cover videos.
    pub(super) fn moving_cover(&mut self, track: &needle_core::model::Track) -> Option<String> {
        let mut kept = self.moving_cover.take();
        let found = self.moving_cover_in(&mut kept, track);
        self.moving_cover = kept;
        found
    }

    /// The album page's moving cover: its first song's, kept while the page shows.
    pub(super) fn update_album_moving(&mut self) {
        let first = match self.page {
            super::Page::Album { .. } => self.tracks.first().cloned(),
            _ => None,
        };
        let Some(track) = first else {
            self.album_moving = None;
            return;
        };
        let mut kept = self.album_moving.take();
        let found = self.moving_cover_in(&mut kept, &track);
        self.album_moving = Some((track.id.clone(), found));
    }

    /// A moving cover, looked up once for each song kept in `kept`.
    fn moving_cover_in(
        &mut self,
        kept: &mut Option<(String, Option<String>)>,
        track: &needle_core::model::Track,
    ) -> Option<String> {
        // With Reduce motion on (in Needle or in the system), the cover keeps still.
        if !self.settings.animated_covers
            || self.settings.reduce_motion
            || !super::motion::system_allows_animation()
        {
            return None;
        }
        // A music server's song: its moving cover comes from the server, once per album, on
        // another thread; until then the still cover shows, and this looks again.
        if track.source().is_some() {
            let (found, looked) =
                needle_core::media::server_moving_cover_kept(&self.library, track);
            if !looked && self.moving_cover_asked.insert(track.id.clone()) {
                let (library, track) = (self.library.clone(), track.clone());
                std::thread::spawn(move || {
                    needle_core::media::fetch_server_moving_cover(&library, &track);
                });
            }
            return found
                .filter(|p| {
                    p.extension().is_some_and(|e| {
                        e.eq_ignore_ascii_case("webp") || e.eq_ignore_ascii_case("gif")
                    })
                })
                .map(|p| p.to_string_lossy().to_string());
        }
        if kept.as_ref().is_none_or(|(id, _)| *id != track.id) {
            let found = needle_core::media::animated_picture(&self.library, track)
                .map(|p| p.to_string_lossy().to_string());
            *kept = Some((track.id.clone(), found));
        }
        kept.as_ref().and_then(|(_, path)| path.clone())
    }

    /// Full screen: the big player across the whole screen (the window's own buttons are the
    /// system's to hide), with its round buttons at the top. The top strip and the tools rest
    /// out of sight while the music plays and the pointer is still, as before; over a video the
    /// pointer rests too.
    pub(super) fn immersive_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let playing = self.playback.playing;
        let video = self.big_look() == "video";
        // The controls rest out of sight while the music plays and the pointer is still (not
        // while More is open).
        let shown =
            !playing || self.big_opts.more.is_some() || self.immersive_moved.elapsed() < IDLE;
        if shown != self.immersive_shown {
            // From the strength they have now: quick to show (the pointer moved), slow to rest.
            let from = self.immersive_strength(self.immersive_shown);
            self.immersive_shown = shown;
            let target = if shown { 1. } else { 0. };
            // With Reduce motion, a short fade both ways.
            let ms = if shown || !motion::enabled(cx) {
                150.
            } else {
                600.
            };
            self.immersive_fade = (from, Instant::now(), ms * (target - from).abs());
        }
        let strength = self.immersive_strength(shown);
        if strength != if shown { 1. } else { 0. } {
            window.request_animation_frame();
        }
        // Look again when the pointer has rested long enough: one wait at a time, and the
        // next render starts another if the pointer moved in the meantime.
        if shown && playing && !self.immersive_waiting {
            self.immersive_waiting = true;
            let wait =
                IDLE.saturating_sub(self.immersive_moved.elapsed()) + Duration::from_millis(50);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |this, cx| {
                    this.immersive_waiting = false;
                    cx.notify();
                });
            })
            .detach();
        }
        self.big_opts.rest = strength;
        let title_h = self.title_height(window);
        let player = self.big_player(window, cx);
        div()
            .id("immersive")
            .size_full()
            .relative()
            .overflow_hidden()
            // Opaque backing under full screen so no pixel stays see-through to DWM.
            .bg(pal(cx).canvas.opacity(1.))
            .text_color(pal(cx).ink)
            .on_mouse_move(cx.listener(|this, _, _, cx| {
                this.immersive_moved = Instant::now();
                cx.notify();
            }))
            // Over a video the pointer rests out of sight with the controls.
            .when(video && !shown, |el| el.cursor(CursorStyle::None))
            .child(player)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(title_h))
                    .flex()
                    .opacity(strength)
                    .child(self.big_top(cx)),
            )
            .into_any_element()
    }

    /// How strong the controls are now (0 to 1) on their way to shown (or resting).
    fn immersive_strength(&self, shown: bool) -> f32 {
        let target = if shown { 1. } else { 0. };
        let (from, since, ms) = self.immersive_fade;
        if ms <= 0. {
            return target;
        }
        let t = (since.elapsed().as_secs_f32() * 1000. / ms).min(1.);
        from + (target - from) * motion::ease_out(t)
    }
}
