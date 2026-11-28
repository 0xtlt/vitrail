//! Running and installed apps, name matching (localized names), icons.

use std::path::{Path, PathBuf};

use crate::state::RunningAppInfo;

/// An app found in /Applications, /Applications/Utilities or /System/Applications.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledApp {
    pub path: PathBuf,
    pub bundle_id: Option<String>,
    /// Bundle name (what the config usually stores).
    pub name: String,
    /// Localized display name (what Finder shows).
    pub display_name: String,
    /// Every name the app may be referred to by.
    pub aliases: Vec<String>,
}

/// Regular (Dock) apps currently running, frontmost first.
pub fn running_apps() -> Vec<RunningAppInfo> {
    // STUB: NSWorkspace.sharedWorkspace.runningApplications (activationPolicy == regular)
    Vec::new()
}

/// Installed apps, sorted by display name.
pub fn installed_apps() -> Vec<InstalledApp> {
    // STUB
    Vec::new()
}

/// Whether the config name `wanted` refers to `app` (case, diacritics and
/// whitespace insensitive; matches localized names and aliases).
pub fn matches(wanted: &str, app: &RunningAppInfo) -> bool {
    // STUB: also match InstalledApp aliases for `app.bundle_path`.
    normalize(wanted) == normalize(&app.name)
}

/// Lowercased, single-spaced (all Unicode whitespace) match key.
pub fn normalize(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Launches the app named `name` (without activating it). `false` if not found.
pub fn launch(name: &str) -> bool {
    // STUB: NSWorkspace openApplicationAtURL
    let _ = name;
    false
}

/// Hides every regular app whose name is not in `keep`.
pub fn hide_others(keep: &[String]) {
    // STUB: NSRunningApplication.hide
    let _ = keep;
}

/// The app icon at `bundle_path` as PNG bytes, `size` points square (@2x).
pub fn icon_png(bundle_path: &Path, size: u32) -> Option<Vec<u8>> {
    // STUB: NSWorkspace.iconForFile → NSBitmapImageRep PNG
    let _ = (bundle_path, size);
    None
}
