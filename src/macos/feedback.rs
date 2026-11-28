//! Sounds and haptics.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedbackKind {
    /// A layout was applied.
    Applied,
    /// Applying failed / nothing to apply.
    Failed,
    /// A hotkey was recorded.
    Recorded,
}

/// Plays the feedback (sound only when `sounds`; haptics always when available).
pub fn play(kind: FeedbackKind, sounds: bool) {
    // STUB: NSSound(named:) "Pop"/"Basso"/"Tink" + NSHapticFeedbackManager
    let _ = (kind, sounds);
}
