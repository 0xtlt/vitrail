//! Sounds and haptics.
//!
//! Sounds are quiet system sounds, only when the user enabled them
//! (`[hud] sounds = true`). Haptics are a subtle Force Touch trackpad tap; on
//! Macs without one the call does nothing.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedbackKind {
    /// A layout was applied.
    Applied,
    /// Applying failed / nothing to apply.
    Failed,
    /// A hotkey was recorded.
    Recorded,
}

/// Every cue Vitrail can give (a superset of [`FeedbackKind`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cue {
    /// A small step (onboarding step, selection).
    Step,
    /// A tile snapped into place.
    Snap,
    Click,
    /// A layout was applied.
    Applied,
    /// The config was saved.
    Saved,
    /// Something finished (onboarding, starter config).
    Complete,
    Warning,
    Error,
}

impl From<FeedbackKind> for Cue {
    fn from(kind: FeedbackKind) -> Self {
        match kind {
            FeedbackKind::Applied => Cue::Applied,
            FeedbackKind::Failed => Cue::Error,
            FeedbackKind::Recorded => Cue::Click,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Haptic {
    Alignment,
    Generic,
}

impl Cue {
    /// System sound name and volume.
    pub fn sound(&self) -> (&'static str, f32) {
        match self {
            Cue::Step | Cue::Snap | Cue::Click => ("Tink", 0.25),
            Cue::Applied | Cue::Saved => ("Pop", 0.25),
            Cue::Complete => ("Glass", 0.30),
            Cue::Warning | Cue::Error => ("Basso", 0.22),
        }
    }

    fn haptic(&self) -> Option<Haptic> {
        match self {
            Cue::Step | Cue::Snap => Some(Haptic::Alignment),
            Cue::Applied | Cue::Saved | Cue::Complete | Cue::Click => Some(Haptic::Generic),
            Cue::Warning | Cue::Error => None,
        }
    }
}

/// Plays the feedback (sound only when `sounds`; haptics always when available).
pub fn play(kind: FeedbackKind, sounds: bool) {
    cue(kind.into(), sounds);
}

/// Plays any [`Cue`]. Main thread (no-op elsewhere).
pub fn cue(cue: Cue, sounds: bool) {
    if !super::lifecycle::is_main_thread() {
        return;
    }
    if let Some(haptic) = cue.haptic() {
        perform_haptic(haptic);
    }
    if sounds {
        play_sound(cue);
    }
}

fn perform_haptic(haptic: Haptic) {
    use objc2_app_kit::{
        NSHapticFeedbackManager, NSHapticFeedbackPattern, NSHapticFeedbackPerformanceTime,
        NSHapticFeedbackPerformer,
    };
    let pattern = match haptic {
        Haptic::Alignment => NSHapticFeedbackPattern::Alignment,
        Haptic::Generic => NSHapticFeedbackPattern::Generic,
    };
    NSHapticFeedbackManager::defaultPerformer()
        .performFeedbackPattern_performanceTime(pattern, NSHapticFeedbackPerformanceTime::Now);
}

#[cfg(not(test))]
fn play_sound(cue: Cue) {
    use objc2_app_kit::NSSound;
    use objc2_foundation::NSString;

    let (name, volume) = cue.sound();
    // `soundNamed:` returns the same shared instance per name: stopping it
    // first lets rapid repeats restart crisply instead of being dropped.
    if let Some(sound) = NSSound::soundNamed(&NSString::from_str(name)) {
        sound.stop();
        sound.setVolume(volume);
        sound.play();
    }
}

#[cfg(test)]
fn play_sound(_cue: Cue) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_are_quiet() {
        for cue in [
            Cue::Step,
            Cue::Snap,
            Cue::Click,
            Cue::Applied,
            Cue::Saved,
            Cue::Complete,
            Cue::Warning,
            Cue::Error,
        ] {
            let (name, volume) = cue.sound();
            assert!(!name.is_empty());
            assert!(volume > 0.0 && volume <= 0.30, "{cue:?} too loud");
        }
        assert_eq!(Cue::from(FeedbackKind::Failed).sound().0, "Basso");
        assert_eq!(Cue::Complete.sound(), ("Glass", 0.30));
    }

    #[test]
    fn play_off_main_thread_is_a_no_op() {
        play(FeedbackKind::Applied, true);
    }
}
