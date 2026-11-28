//! The menu bar item and its menu (layouts, configurator, reload, quit…).

use crate::state::{AppBridge, AppState};

pub struct StatusBar {
    bridge: AppBridge,
}

impl StatusBar {
    /// Adds the status item; menu actions become `PlatformCommand`s. Main thread.
    pub fn install(bridge: AppBridge) -> Self {
        // STUB: NSStatusBar.systemStatusBar statusItemWithLength
        Self { bridge }
    }

    pub fn bridge(&self) -> &AppBridge {
        &self.bridge
    }

    /// Rebuilds the menu from `state` (layouts, warnings, update item).
    pub fn rebuild(&mut self, state: &AppState) {
        // STUB
        let _ = state;
    }
}
