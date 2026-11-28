//! The floating HUD panel (non-activating NSPanel above all windows).

use crate::hud_model::{HudSnapshot, HudToast};
use crate::state::AppBridge;

pub struct HudController {
    bridge: AppBridge,
}

impl HudController {
    /// Creates the (hidden) panel. Main thread.
    pub fn new(bridge: AppBridge) -> Self {
        // STUB: build the NSPanel, subscribe to bridge events
        Self { bridge }
    }

    pub fn bridge(&self) -> &AppBridge {
        &self.bridge
    }

    /// Shows / redraws the panel for `snapshot` (honours `snapshot.settings`).
    pub fn show(&mut self, snapshot: &HudSnapshot) {
        // STUB
        let _ = snapshot;
    }

    /// Redraws if visible.
    pub fn update(&mut self, snapshot: &HudSnapshot) {
        // STUB
        let _ = snapshot;
    }

    pub fn hide(&mut self) {
        // STUB
    }

    /// Shows a toast, auto-dismissed after `toast.duration_ms`.
    pub fn toast(&mut self, toast: &HudToast) {
        // STUB
        let _ = toast;
    }

    pub fn is_visible(&self) -> bool {
        false
    }
}
