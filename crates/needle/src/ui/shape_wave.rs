//! The seek bar's loading wave and its rising bars (DESIGN part 22; the owner: "make a small
//! ripple effect to show that the stream is loading"; the motion is the demo the owner
//! accepted, `shots\owner-1129\loading-wave-demo.html`).
//!
//! While the playing item's sound downloads (the core's `sound_loading`), a small bell runs
//! over the dots (the part of the bar with no shape yet), from the end of the known shape to
//! the bar's end, again and again. When more of the shape is known, its new bars grow from the
//! dots, one after another from the left. When the download ends, the wave fades; then nothing
//! moves and no frames are asked. With Reduce motion (Needle's or the system's): no wave, and
//! new bars fade in.

use gpui::*;
use std::time::Instant;

/// How fast the bell moves, in dots a second (the demo's).
const SPEED: f32 = 46.;
/// How wide the bell is, in dots (its 1/e half-width).
const BELL: f32 = 2.6;
/// How tall a dot under the bell's top grows, of the bar's full height.
const LIFT: f32 = 0.40;
/// How much brighter a dot under the bell's top gets (its opacity, added).
const BRIGHTER: f32 = 0.28;
/// One new bar's rise, and how much later the last new bar starts than the first.
const RISE: f32 = 0.22;
const SPREAD: f32 = 0.18;
/// With Reduce motion, new bars fade in this fast.
const FADE_IN: f32 = 0.15;
/// The wave's fade once the download ends.
const WAVE_FADE: f32 = 0.2;

/// What the seek bar knows of the shape and of the download, and since when.
#[derive(Clone, Debug, Default)]
pub(super) struct ShapeMotion {
    /// The item the shape is for.
    id: String,
    /// How much of the item the shape covers (0 to 1), and where its newest part starts.
    until: f32,
    from: f32,
    /// When the newest part came.
    grew: Option<Instant>,
    /// The core's `sound_loading`, and when the wave started and when the download ended.
    loading: bool,
    wave_since: Option<Instant>,
    ended: Option<Instant>,
}

/// The wave and the rise for one frame (all the seek bars of a frame draw the same).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct ShapeFrame {
    pub until: f32,
    from: f32,
    /// Seconds since the newest part came, while it still rises (or fades in).
    rise: Option<f32>,
    /// How strong the wave is (0: none), and how long it has run (seconds).
    wave: f32,
    wave_t: f32,
    /// Reduce motion: no wave, new bars fade in.
    still: bool,
}

impl ShapeFrame {
    /// Whether something moves: then (only then) the bar asks for the next frame.
    pub fn moving(&self) -> bool {
        self.wave > 0. || self.rise.is_some()
    }
}

impl ShapeMotion {
    /// A shape came for `id`, known as far as `until`. The first for an item is shown as it
    /// is (it fades in, as before); a later one that knows more has its new bars rise.
    pub fn shape(&mut self, id: &str, until: f32) {
        if self.id != id {
            self.id = id.to_string();
            self.until = until;
            self.from = until;
            self.grew = None;
        } else if until > self.until + 0.001 {
            self.from = self.until;
            self.until = until;
            self.grew = Some(Instant::now());
        }
    }

    /// The core's `sound_loading` for the playing item, as polled.
    pub fn set_loading(&mut self, loading: bool) {
        if loading == self.loading {
            return;
        }
        self.loading = loading;
        let now = Instant::now();
        if loading {
            // A wave still fading goes on from where it is.
            let fading = self
                .ended
                .is_some_and(|at| at.elapsed().as_secs_f32() < WAVE_FADE);
            if self.wave_since.is_none() || !fading {
                self.wave_since = Some(now);
            }
            self.ended = None;
        } else {
            self.ended = Some(now);
        }
    }

    /// This frame's wave and rise for the seek bar of `current` (the playing item).
    pub fn frame(&self, current: Option<&str>, still: bool) -> ShapeFrame {
        let known = current.is_some_and(|c| c == self.id);
        let until = if known { self.until } else { 0. };
        let rise = self
            .grew
            .filter(|_| known)
            .map(|at| at.elapsed().as_secs_f32())
            .filter(|&e| e < if still { FADE_IN } else { RISE + SPREAD });
        let wave = if still || until >= 0.999 {
            0.
        } else if self.loading {
            1.
        } else {
            self.ended.map_or(0., |at| {
                (1. - at.elapsed().as_secs_f32() / WAVE_FADE).max(0.)
            })
        };
        ShapeFrame {
            until,
            from: if known { self.from } else { 0. },
            rise,
            wave,
            wave_t: self.wave_since.map_or(0., |at| at.elapsed().as_secs_f32()),
            still,
        }
    }
}

/// The colours: the played part's, the rest's (the dots' too), and how much has played.
#[derive(Clone, Copy)]
pub(super) struct ShapeLook {
    pub accent: Hsla,
    pub rest: Hsla,
    pub played: f32,
}

/// Draw the shape's bars and dots in `b`, with this frame's wave and rise.
pub(super) fn paint(
    b: Bounds<Pixels>,
    heights: &[f32],
    f: &ShapeFrame,
    look: &ShapeLook,
    window: &mut Window,
) {
    let count = heights.len().max(1);
    let n = count as f32;
    let step = b.size.width / n;
    let bar = (step * 0.62).max(px(1.));
    let dot = (b.size.height * 0.06).max(px(2.));
    // The bell's middle, in dots: from a little before the known shape's end to past the bar's
    // end, at a steady speed.
    let head = {
        let span = (1. - f.until) * n + 10.;
        f.until * n - 4. + (f.wave_t * SPEED) % span.max(1.)
    };
    for (i, h) in heights.iter().enumerate() {
        let at = (i as f32 + 0.5) / n;
        let x = b.left() + step * i as f32;
        let full = (b.size.height * h.max(0.06)).max(px(2.));
        let color = if at <= look.played {
            look.accent
        } else {
            look.rest
        };
        let quad = |tall: Pixels, color: Hsla, window: &mut Window| {
            let y = b.top() + (b.size.height - tall) / 2.;
            window.paint_quad(
                fill(Bounds::new(point(x, y), size(bar, tall)), color).corner_radii(bar / 2.),
            );
        };
        if at < f.until {
            // A bar; the newest part's rise from the dots (left to right), or its fade in.
            match f.rise {
                Some(e) if at >= f.from && f.still => {
                    let t = (e / FADE_IN).clamp(0., 1.);
                    quad(dot, look.rest.opacity(1. - t), window);
                    quad(full, color.opacity(t), window);
                }
                Some(e) if at >= f.from => {
                    let part = (at - f.from) / (f.until - f.from).max(0.001);
                    let t = super::motion::ease_out(((e - part * SPREAD) / RISE).clamp(0., 1.));
                    quad(dot + (full - dot) * t, color, window);
                }
                _ => quad(full, color, window),
            }
        } else {
            // A dot; under the wave it rises to a short line and brightens.
            let lift = if f.wave > 0. {
                let d = (i as f32 - head) / BELL;
                (-d * d).exp() * f.wave
            } else {
                0.
            };
            let tall = dot.max(b.size.height * LIFT * lift);
            let color = if at <= look.played {
                look.accent
            } else {
                Hsla {
                    a: (look.rest.a + BRIGHTER * lift).min(1.),
                    ..look.rest
                }
            };
            quad(tall, color, window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ShapeMotion;

    /// The wave runs only while the sound loads and the shape is not whole; it fades when the
    /// download ends; with Reduce motion it never shows. New bars rise once, then stop.
    #[test]
    fn the_wave_and_the_rise_start_and_stop() {
        let mut m = ShapeMotion::default();
        m.shape("a", 0.3);
        assert!(!m.frame(Some("a"), false).moving(), "nothing loads: still");
        m.set_loading(true);
        let f = m.frame(Some("a"), false);
        assert!(f.wave > 0. && f.moving());
        assert!(!m.frame(Some("a"), true).moving(), "Reduce motion: no wave");
        // Another item's bar knows none of this shape: the wave runs over all its dots.
        assert_eq!(m.frame(Some("b"), false).until, 0.);
        m.shape("a", 0.44);
        assert!(
            m.frame(Some("a"), false).rise.is_some(),
            "the new bars rise"
        );
        assert!(m.frame(Some("a"), true).rise.is_some(), "or fade in");
        std::thread::sleep(std::time::Duration::from_millis(450));
        assert!(m.frame(Some("a"), false).rise.is_none(), "the rise is over");
        m.set_loading(false);
        assert!(m.frame(Some("a"), false).wave > 0., "the wave fades");
        std::thread::sleep(std::time::Duration::from_millis(250));
        assert!(!m.frame(Some("a"), false).moving(), "then nothing moves");
        // A whole shape has no dots: no wave even while the sound still loads.
        m.set_loading(true);
        m.shape("a", 1.);
        std::thread::sleep(std::time::Duration::from_millis(450));
        assert!(!m.frame(Some("a"), false).moving());
    }
}
