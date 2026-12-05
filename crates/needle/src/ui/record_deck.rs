//! DJ mode on the Record look (the core's `deck`): the mouse on the record scratches, and the
//! cream arm, lifted, stops the record and its sound; put back, it plays.
//!
//! While the button is held on the record, the record turns with the mouse around its middle
//! and the sound follows: clockwise forwards, the other way back, one turn
//! [`TURN_SECONDS`] of sound. Let go, the core brings the sound back to its speed. Where the
//! core cannot scratch (a video, an outside player's song, exclusive output), the record only
//! turns as before. A press on the arm plays or pauses: the arm swings off the record or back
//! on, and pausing or playing anywhere else moves it the same way.
use super::AppView;
use gpui::{Bounds, Context, Pixels, Point, Window};
use needle_core::{audio::Command, deck::TURN_SECONDS};
use std::{cell::Cell, f32::consts::TAU, rc::Rc, time::Instant};

/// How far the arm swings off the record, lifted (degrees, against the clock).
pub(super) const ARM_LIFTED: f32 = -48.;
/// How long the arm takes to swing, either way.
const ARM_SWING: f32 = 0.3;
/// The arm on the record (as a share of the record's side): its pivot and its tip.
pub(super) const PIVOT: (f32, f32) = (0.96, 0.04);
const TIP: (f32, f32) = (0.73, 0.30);

#[derive(Default)]
pub(super) struct DeckUi {
    /// Where the record was drawn last (for the mouse's angle round its middle).
    pub(super) bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The hand on the record: its angle round the middle last seen, and how far it has turned
    /// the record since it took it (radians, clockwise), from the record's angle then.
    drag: Option<Drag>,
    /// A press on the arm, played or paused when let go.
    arm_pressed: bool,
    /// The arm's swing: from where, to where (degrees), and since when.
    arm: Option<(f32, f32, Instant)>,
    arm_down: Option<bool>,
    /// The arm's angle as last worked out (for drawing).
    pub(super) arm_now: f32,
}

struct Drag {
    last: f32,
    turned: f32,
    from: f32,
    scratching: bool,
}

impl AppView {
    /// The record's angle while the hand holds it (degrees), else `None`.
    pub(super) fn held_record_angle(&self) -> Option<f32> {
        self.deck_ui
            .drag
            .as_ref()
            .map(|d| (d.from + d.turned.to_degrees()).rem_euclid(360.))
    }

    /// The arm's angle now (degrees: 0 on the record, [`ARM_LIFTED`] off it), swinging to where
    /// the music says (on while it plays). Reduce motion: at once.
    pub(super) fn arm_angle(&mut self, window: &mut Window) -> f32 {
        let down = self.playback.playing;
        let target = if down { 0. } else { ARM_LIFTED };
        let ui = &mut self.deck_ui;
        if ui.arm_down != Some(down) {
            let now = match ui.arm {
                Some((from, to, at)) => swing(from, to, at),
                None => target,
            };
            let first = ui.arm_down.is_none();
            ui.arm_down = Some(down);
            let moving = !self.settings.reduce_motion && super::motion::system_allows_animation();
            ui.arm = (!first && moving).then(|| (now, target, Instant::now()));
        }
        let angle = match ui.arm {
            Some((from, to, at)) => {
                let angle = swing(from, to, at);
                if at.elapsed().as_secs_f32() < ARM_SWING {
                    window.request_animation_frame();
                } else {
                    ui.arm = None;
                }
                angle
            }
            None => target,
        };
        ui.arm_now = angle;
        angle
    }

    /// The button went down on the record at `at`: on the arm it presses the arm; elsewhere
    /// on the record the hand takes it.
    pub(super) fn record_down(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(bounds) = self.deck_ui.bounds.get() else {
            return;
        };
        let side = f32::from(bounds.size.width);
        let local = at - bounds.origin;
        let (x, y) = (f32::from(local.x) / side, f32::from(local.y) / side);
        let arm = if self.playback.playing {
            0.
        } else {
            ARM_LIFTED
        };
        if near_arm(x, y, arm) {
            self.deck_ui.arm_pressed = true;
            return;
        }
        let (dx, dy) = (x - 0.5, y - 0.5);
        // On the record only (not its shadow round it).
        if dx * dx + dy * dy > 0.25 {
            return;
        }
        let from = self.record_angle();
        let scratching = self.playback.scratch;
        if scratching {
            self.player.send(Command::Scratch(true));
        }
        self.deck_ui.drag = Some(Drag {
            last: dy.atan2(dx),
            turned: 0.,
            from,
            scratching,
        });
        cx.notify();
    }

    /// The mouse moved with the button held: the record turns with it, and the sound follows.
    pub(super) fn record_moved(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let (Some(bounds), Some(drag)) = (self.deck_ui.bounds.get(), self.deck_ui.drag.as_mut())
        else {
            return;
        };
        let middle = bounds.center();
        let (dx, dy) = (f32::from(at.x - middle.x), f32::from(at.y - middle.y));
        // Too near the middle, the angle means nothing.
        if dx * dx + dy * dy < 16. {
            return;
        }
        let angle = dy.atan2(dx);
        let mut step = angle - drag.last;
        if step > TAU / 2. {
            step -= TAU;
        } else if step < -TAU / 2. {
            step += TAU;
        }
        drag.last = angle;
        drag.turned += step;
        if drag.scratching {
            self.player
                .scratch_to(drag.turned as f64 / TAU as f64 * TURN_SECONDS);
        }
        cx.notify();
    }

    /// The button came up (on the record or anywhere): the record is let go, or the arm pressed.
    pub(super) fn record_up(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.deck_ui.arm_pressed) {
            self.player.send(Command::Arm(!self.playback.playing));
            // Shown at once; the core says so on its next look.
            self.playback.playing = !self.playback.playing;
            cx.notify();
            return;
        }
        let Some(drag) = self.deck_ui.drag.take() else {
            return;
        };
        if drag.scratching {
            self.player.send(Command::Scratch(false));
        }
        // It turns on from where the hand left it.
        let angle = (drag.from + drag.turned.to_degrees()).rem_euclid(360.);
        self.record_spin = (angle, None);
        cx.notify();
    }
}

/// The arm's angle `at` into a swing from `from` to `to` (eased out).
fn swing(from: f32, to: f32, at: Instant) -> f32 {
    let t = (at.elapsed().as_secs_f32() / ARM_SWING).min(1.);
    from + (to - from) * super::motion::ease_out(t)
}

/// Whether the point (`x`, `y`, as shares of the record's side) is on the arm turned `angle`
/// degrees about its pivot: within a little of the line from the pivot to the tip.
fn near_arm(x: f32, y: f32, angle: f32) -> bool {
    let (sin, cos) = angle.to_radians().sin_cos();
    let (vx, vy) = (TIP.0 - PIVOT.0, TIP.1 - PIVOT.1);
    let (tx, ty) = (vx * cos - vy * sin, vx * sin + vy * cos);
    let (px, py) = (x - PIVOT.0, y - PIVOT.1);
    let along = ((px * tx + py * ty) / (tx * tx + ty * ty)).clamp(0., 1.);
    let (ex, ey) = (px - tx * along, py - ty * along);
    ex * ex + ey * ey < 0.06 * 0.06
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arm_is_found_where_it_is_drawn() {
        // On the record: its middle, and next to its tip.
        assert!(near_arm(0.85, 0.17, 0.));
        assert!(near_arm(0.74, 0.29, 0.));
        // The record's middle is not the arm.
        assert!(!near_arm(0.5, 0.5, 0.));
        // Lifted, it hangs down by the record's edge: the old place is free.
        assert!(!near_arm(0.74, 0.29, ARM_LIFTED));
        let (sin, cos) = ARM_LIFTED.to_radians().sin_cos();
        let (vx, vy) = (TIP.0 - PIVOT.0, TIP.1 - PIVOT.1);
        let tip = (PIVOT.0 + vx * cos - vy * sin, PIVOT.1 + vx * sin + vy * cos);
        assert!(near_arm(tip.0, tip.1, ARM_LIFTED));
        // And off the record (its tip past the edge).
        let (dx, dy) = (tip.0 - 0.5, tip.1 - 0.5);
        assert!(dx * dx + dy * dy > 0.25, "{tip:?}");
    }
}
