//! Global hotkeys (Carbon RegisterEventHotKey), one per layout.

use std::sync::Arc;

use crate::config::Layout;
use crate::state::HotkeyRegistrationReport;

/// Called with the layout index when its hotkey is pressed (main thread).
pub type HotkeyCallback = Arc<dyn Fn(usize) + Send + Sync>;

/// Owns the registered hotkeys; dropping it unregisters them.
#[derive(Default)]
pub struct HotkeyManager {
    paused: bool,
}

impl HotkeyManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces every registration with the layouts' hotkeys. Duplicates
    /// (after the first) and unparsable hotkeys are skipped and reported.
    pub fn register(
        &mut self,
        layouts: &[Layout],
        on_trigger: HotkeyCallback,
    ) -> HotkeyRegistrationReport {
        // STUB: parse with hotkeys_parse::parse_hotkey, RegisterEventHotKey(key_code, carbon_mask)
        let _ = (layouts, on_trigger);
        self.unregister_all();
        HotkeyRegistrationReport::default()
    }

    pub fn unregister_all(&mut self) {
        // STUB: UnregisterEventHotKey
    }

    /// Stops reacting (while the configurator records a hotkey).
    pub fn pause(&mut self) {
        self.paused = true;
    }

    pub fn resume(&mut self) {
        self.paused = false;
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }
}
