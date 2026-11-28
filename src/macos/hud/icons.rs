//! App icons for the icon-style HUD, as `NSImage`s, cached by app name.
//!
//! Lookup order: the bundle path the engine already knows (running apps),
//! then AppKit's running applications, then the standard app folders.
//! Misses are retried each time the HUD opens (the app may have been
//! installed or launched since).

use std::collections::HashMap;
use std::path::Path;

use objc2::rc::Retained;
use objc2_app_kit::{NSImage, NSWorkspace};
use objc2_foundation::NSString;

use crate::state::RunningAppInfo;

const APP_DIRS: [&str; 4] = [
    "/Applications",
    "/System/Applications",
    "/Applications/Utilities",
    "/System/Applications/Utilities",
];

/// Whitespace- and case-insensitive match key.
fn key(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

#[derive(Default)]
pub struct IconCache {
    map: HashMap<String, Option<Retained<NSImage>>>,
}

impl IconCache {
    /// Forgets the apps that had no icon, so they are looked up again.
    pub fn forget_misses(&mut self) {
        self.map.retain(|_, v| v.is_some());
    }

    pub fn icon(&mut self, app: &str, running: &[RunningAppInfo]) -> Option<Retained<NSImage>> {
        let k = key(app);
        if let Some(hit) = self.map.get(&k) {
            return hit.clone();
        }
        let found = resolve(app, &k, running);
        self.map.insert(k, found.clone());
        found
    }
}

fn icon_for_path(path: &Path) -> Option<Retained<NSImage>> {
    path.exists().then(|| {
        NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(&path.to_string_lossy()))
    })
}

fn resolve(app: &str, k: &str, running: &[RunningAppInfo]) -> Option<Retained<NSImage>> {
    if let Some(path) = running
        .iter()
        .find(|r| key(&r.name) == k)
        .and_then(|r| r.bundle_path.as_deref())
        && let Some(icon) = icon_for_path(path)
    {
        return Some(icon);
    }

    let workspace = NSWorkspace::sharedWorkspace();
    for running in workspace.runningApplications().iter() {
        let matches = running
            .localizedName()
            .is_some_and(|n| key(&n.to_string()) == k);
        if matches && let Some(icon) = running.icon() {
            return Some(icon);
        }
    }

    APP_DIRS
        .iter()
        .find_map(|dir| icon_for_path(&Path::new(dir).join(format!("{app}.app"))))
}

#[cfg(test)]
mod tests {
    use super::key;

    #[test]
    fn keys_ignore_case_and_spacing() {
        assert_eq!(key("  Google   Chrome "), "google chrome");
        assert_eq!(key("Slack"), key("slack"));
    }
}
