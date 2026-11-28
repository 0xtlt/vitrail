//! Pure HUD state machine: when each capsule enters, refreshes or leaves,
//! generation-checked auto-dismiss, and the motion parameters.
//!
//! Every timer the controller schedules carries the generation it was armed
//! with; a newer `present`/`dismiss` bumps the generation so the stale timer
//! does nothing when it fires. That is how rapid switches keep the HUD up
//! instead of dismissing it early.

use crate::config::HudPosition;
use crate::hud_model::{HudToast, HudToastKind};

/// Entrance: fade 0 → 1, scale 0.96 → 1, 6 pt travel, ease-out cubic.
pub const ENTER_MS: u64 = 110;
/// Exit: fade 1 → 0, scale 1 → 0.96, 6 pt travel back towards the edge.
pub const EXIT_MS: u64 = 120;
/// Reduce Motion cross-fade.
pub const FADE_MS: u64 = 140;
/// How long the layout strip stays after the last show / switch.
pub const STRIP_DWELL_MS: u64 = 1150;
/// Extra time after an exit animation before the panel is ordered out.
pub const EXIT_SETTLE_MS: u64 = 20;

pub const MOTION_SCALE: f64 = 0.96;
pub const MOTION_TRAVEL: f64 = 6.0;

/// Spring moving the selection capsule between cells.
pub const HIGHLIGHT_MASS: f64 = 1.0;
pub const HIGHLIGHT_STIFFNESS: f64 = 520.0;
pub const HIGHLIGHT_DAMPING: f64 = 38.0;

/// Ease-out cubic control points.
pub const EASE_OUT_CUBIC: [f32; 4] = [0.215, 0.61, 0.355, 1.0];
/// Ease-in cubic control points.
pub const EASE_IN_CUBIC: [f32; 4] = [0.55, 0.055, 0.675, 0.19];

/// The vertical offset (layer coordinates, y up) a capsule starts from on
/// entry and ends at on exit: it travels from / towards its screen edge.
pub fn travel(position: HudPosition) -> f64 {
    match position {
        HudPosition::Bottom => -MOTION_TRAVEL,
        HudPosition::Top => MOTION_TRAVEL,
    }
}

/// Damping ratio of the highlight spring (< 1 overshoots slightly).
pub fn highlight_damping_ratio() -> f64 {
    HIGHLIGHT_DAMPING / (2.0 * (HIGHLIGHT_STIFFNESS * HIGHLIGHT_MASS).sqrt())
}

/// What an entrance / exit animates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionSpec {
    pub duration_ms: u64,
    /// Scale at the hidden end (1 = none).
    pub scale: f64,
    /// Vertical offset at the hidden end (0 = none).
    pub travel: f64,
}

impl MotionSpec {
    pub fn enter(position: HudPosition, reduce_motion: bool) -> Self {
        if reduce_motion {
            Self::fade()
        } else {
            Self {
                duration_ms: ENTER_MS,
                scale: MOTION_SCALE,
                travel: travel(position),
            }
        }
    }

    pub fn exit(position: HudPosition, reduce_motion: bool) -> Self {
        if reduce_motion {
            Self::fade()
        } else {
            Self {
                duration_ms: EXIT_MS,
                scale: MOTION_SCALE,
                travel: travel(position),
            }
        }
    }

    fn fade() -> Self {
        Self {
            duration_ms: FADE_MS,
            scale: 1.0,
            travel: 0.0,
        }
    }

    pub fn is_fade_only(&self) -> bool {
        self.scale == 1.0 && self.travel == 0.0
    }
}

/// Where a capsule is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Presence {
    #[default]
    Hidden,
    Shown,
    /// Exit animation running; becomes `Hidden` on [`Element::finish_leave`].
    Leaving,
}

/// What [`Element::present`] asks the renderer to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transition {
    /// Play the entrance (it was hidden or leaving).
    Enter,
    /// Already up: update the content in place, no entrance.
    Refresh,
}

/// One capsule (the strip or the toast) and its timer generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Element {
    presence: Presence,
    generation: u64,
}

impl Element {
    pub fn presence(&self) -> Presence {
        self.presence
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn is_shown(&self) -> bool {
        self.presence == Presence::Shown
    }

    pub fn is_hidden(&self) -> bool {
        self.presence == Presence::Hidden
    }

    /// Shows (or keeps showing) the capsule; invalidates every pending timer.
    /// Returns the transition and the generation to arm the dwell timer with.
    pub fn present(&mut self) -> (Transition, u64) {
        self.generation += 1;
        let transition = match self.presence {
            Presence::Shown => Transition::Refresh,
            Presence::Hidden | Presence::Leaving => Transition::Enter,
        };
        self.presence = Presence::Shown;
        (transition, self.generation)
    }

    /// The dwell timer armed with `generation` fired. Starts the exit (and
    /// returns the token for [`finish_leave`](Self::finish_leave)) only if no
    /// newer present / dismiss happened since.
    pub fn timer_fired(&mut self, generation: u64) -> Option<u64> {
        if generation == self.generation {
            self.dismiss()
        } else {
            None
        }
    }

    /// Starts the exit now (explicit hide). `None` when not shown.
    pub fn dismiss(&mut self) -> Option<u64> {
        if self.presence != Presence::Shown {
            return None;
        }
        self.generation += 1;
        self.presence = Presence::Leaving;
        Some(self.generation)
    }

    /// The exit animation started with `token` ended: `true` when the
    /// capsule is now hidden (not re-presented meanwhile).
    pub fn finish_leave(&mut self, token: u64) -> bool {
        if token == self.generation && self.presence == Presence::Leaving {
            self.presence = Presence::Hidden;
            true
        } else {
            false
        }
    }

    /// Drops to hidden immediately (no animation); invalidates timers.
    pub fn reset(&mut self) {
        self.generation += 1;
        self.presence = Presence::Hidden;
    }
}

/// The panel is on screen while either capsule is shown or leaving.
pub fn panel_needed(strip: &Element, toast: &Element) -> bool {
    !(strip.is_hidden() && toast.is_hidden())
}

/// How long a toast stays (`0` → the default).
pub fn toast_dwell_ms(toast: &HudToast) -> u64 {
    if toast.duration_ms == 0 {
        HudToast::DEFAULT_DURATION_MS
    } else {
        toast.duration_ms
    }
}

/// With the HUD disabled in the config, routine confirmations stay quiet;
/// warnings and errors still surface.
pub fn toast_allowed(hud_enabled: bool, kind: HudToastKind) -> bool {
    hud_enabled || matches!(kind, HudToastKind::Warning | HudToastKind::Error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_present_enters_then_refreshes() {
        let mut e = Element::default();
        assert!(e.is_hidden());
        let (t, g1) = e.present();
        assert_eq!(t, Transition::Enter);
        let (t, g2) = e.present();
        assert_eq!(t, Transition::Refresh);
        assert!(g2 > g1);
        assert!(e.is_shown());
    }

    #[test]
    fn rapid_switches_ignore_stale_timers() {
        let mut e = Element::default();
        let (_, first) = e.present();
        let (_, second) = e.present();
        assert_eq!(e.timer_fired(first), None, "stale timer must not dismiss");
        assert!(e.is_shown());
        let token = e.timer_fired(second).expect("current timer dismisses");
        assert_eq!(e.presence(), Presence::Leaving);
        assert!(e.finish_leave(token));
        assert!(e.is_hidden());
    }

    #[test]
    fn re_present_during_exit_cancels_the_order_out() {
        let mut e = Element::default();
        let (_, g) = e.present();
        let token = e.timer_fired(g).unwrap();
        let (t, _) = e.present();
        assert_eq!(t, Transition::Enter, "comes back from leaving");
        assert!(!e.finish_leave(token), "old exit completion is stale");
        assert!(e.is_shown());
    }

    #[test]
    fn dismiss_only_from_shown() {
        let mut e = Element::default();
        assert_eq!(e.dismiss(), None);
        e.present();
        let token = e.dismiss().unwrap();
        assert_eq!(e.dismiss(), None, "already leaving");
        assert!(!e.finish_leave(token + 1));
        assert!(e.finish_leave(token));
        assert!(!e.finish_leave(token), "only once");
    }

    #[test]
    fn reset_invalidates_everything() {
        let mut e = Element::default();
        let (_, g) = e.present();
        e.reset();
        assert!(e.is_hidden());
        assert_eq!(e.timer_fired(g), None);
    }

    #[test]
    fn panel_lives_while_any_capsule_does() {
        let (mut strip, mut toast) = (Element::default(), Element::default());
        assert!(!panel_needed(&strip, &toast));
        let (_, g) = toast.present();
        assert!(panel_needed(&strip, &toast));
        strip.present();
        let token = toast.timer_fired(g).unwrap();
        assert!(toast.finish_leave(token));
        assert!(panel_needed(&strip, &toast), "strip still up");
        let token = strip.dismiss().unwrap();
        assert!(panel_needed(&strip, &toast), "strip still leaving");
        strip.finish_leave(token);
        assert!(!panel_needed(&strip, &toast));
    }

    #[test]
    fn motion_specs() {
        let enter = MotionSpec::enter(HudPosition::Bottom, false);
        assert_eq!(enter.duration_ms, ENTER_MS);
        assert_eq!(enter.scale, 0.96);
        assert_eq!(enter.travel, -6.0, "rises from below");
        assert_eq!(MotionSpec::enter(HudPosition::Top, false).travel, 6.0);
        assert_eq!(
            MotionSpec::exit(HudPosition::Bottom, false).duration_ms,
            EXIT_MS
        );
        assert!(!enter.is_fade_only());

        let reduced = MotionSpec::enter(HudPosition::Bottom, true);
        assert!(reduced.is_fade_only());
        assert!(MotionSpec::exit(HudPosition::Top, true).is_fade_only());
    }

    #[test]
    fn highlight_spring_is_crisp_but_slightly_underdamped() {
        let ratio = highlight_damping_ratio();
        assert!(ratio > 0.7 && ratio < 1.0, "ratio {ratio}");
    }

    #[test]
    fn toast_policy() {
        let mut toast = HudToast::new(1, HudToastKind::Applied, "Layout applied");
        assert_eq!(toast_dwell_ms(&toast), 1600);
        toast.duration_ms = 0;
        assert_eq!(toast_dwell_ms(&toast), HudToast::DEFAULT_DURATION_MS);
        toast.duration_ms = 3000;
        assert_eq!(toast_dwell_ms(&toast), 3000);

        assert!(toast_allowed(true, HudToastKind::Applied));
        assert!(!toast_allowed(false, HudToastKind::Applied));
        assert!(!toast_allowed(false, HudToastKind::Info));
        assert!(toast_allowed(false, HudToastKind::Warning));
        assert!(toast_allowed(false, HudToastKind::Error));
    }
}
