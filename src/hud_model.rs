//! What the floating HUD shows, as plain data.
//!
//! The native HUD panel (`macos::hud`) and the Prism UI (`ui`) both render a
//! [`HudSnapshot`]; neither builds its own view of the config.

use serde::{Deserialize, Serialize};

use crate::config::{Config, DisplaySetup, HudSettings, Layout, WindowRule};
use crate::hotkeys_parse;

/// One window tile in a layout preview, in percent of the screen (0–100).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HudTileRect {
    pub app: String,
    pub title: Option<String>,
    /// 1-based screen index.
    pub screen: u32,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl HudTileRect {
    pub fn from_rule(rule: &WindowRule) -> Self {
        Self {
            app: rule.app.clone(),
            title: rule.title.clone(),
            screen: rule.screen,
            x: rule.x,
            y: rule.y,
            width: rule.width,
            height: rule.height,
        }
    }

    /// The tile scaled into a `w` × `h` preview box (top-left origin):
    /// `(x, y, width, height)` in the box's units.
    pub fn scaled(&self, w: f64, h: f64) -> (f64, f64, f64, f64) {
        (
            self.x / 100.0 * w,
            self.y / 100.0 * h,
            self.width / 100.0 * w,
            self.height / 100.0 * h,
        )
    }
}

/// One layout row / card in the HUD.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HudLayoutEntry {
    /// Index in [`Config::layouts`].
    pub index: usize,
    pub name: String,
    /// Raw config hotkey (`alt+1`), empty when unset.
    pub hotkey: String,
    /// Keycap labels (`["⌥", "1"]`).
    pub hotkey_tokens: Vec<String>,
    /// Name of the variant for the current display setup.
    pub variant_name: Option<String>,
    /// Whether the layout has a variant for the current display setup
    /// (otherwise applying it does nothing; show it dimmed).
    pub available: bool,
    /// Tiles of the matching variant (empty when unavailable).
    pub tiles: Vec<HudTileRect>,
    /// Distinct app names of `tiles`, in order (for icon style).
    pub apps: Vec<String>,
}

impl HudLayoutEntry {
    pub fn from_layout(index: usize, layout: &Layout, setup: &DisplaySetup) -> Self {
        let variant = layout.matching_variant(setup);
        let tiles: Vec<HudTileRect> = variant
            .map(|v| v.windows.iter().map(HudTileRect::from_rule).collect())
            .unwrap_or_default();
        let mut apps: Vec<String> = Vec::new();
        for tile in &tiles {
            if !apps.contains(&tile.app) {
                apps.push(tile.app.clone());
            }
        }
        Self {
            index,
            name: layout.name.clone(),
            hotkey: layout.hotkey.clone(),
            hotkey_tokens: hotkeys_parse::key_tokens(&layout.hotkey),
            variant_name: variant.map(|v| v.name.clone()),
            available: variant.is_some(),
            tiles,
            apps,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HudToastKind {
    /// A layout was applied.
    Applied,
    Info,
    Warning,
    Error,
}

/// A short message shown in the HUD, then dismissed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HudToast {
    /// Increases with every toast, so renderers can tell a repeat from a new one.
    pub id: u64,
    pub kind: HudToastKind,
    pub title: String,
    pub message: Option<String>,
    /// How long to keep it on screen.
    pub duration_ms: u64,
}

impl HudToast {
    pub const DEFAULT_DURATION_MS: u64 = 1600;

    pub fn new(id: u64, kind: HudToastKind, title: impl Into<String>) -> Self {
        Self {
            id,
            kind,
            title: title.into(),
            message: None,
            duration_ms: Self::DEFAULT_DURATION_MS,
        }
    }

    pub fn with_message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }
}

/// Everything the HUD needs to draw one frame.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct HudSnapshot {
    pub visible: bool,
    pub settings: HudSettings,
    /// `DisplaySetup::short_name` of the connected displays.
    pub display_setup_name: String,
    pub layouts: Vec<HudLayoutEntry>,
    /// Index in `layouts` of the layout just applied / selected.
    pub highlighted: Option<usize>,
    pub toast: Option<HudToast>,
}

impl HudSnapshot {
    /// The (hidden) HUD for `config` on `setup`.
    pub fn from_config(config: &Config, setup: &DisplaySetup) -> Self {
        Self {
            visible: false,
            settings: config.hud,
            display_setup_name: setup.short_name(),
            layouts: config
                .layouts
                .iter()
                .enumerate()
                .map(|(i, l)| HudLayoutEntry::from_layout(i, l, setup))
                .collect(),
            highlighted: None,
            toast: None,
        }
    }

    pub fn highlighted_entry(&self) -> Option<&HudLayoutEntry> {
        self.highlighted.and_then(|i| self.layouts.get(i))
    }

    pub fn available_count(&self) -> usize {
        self.layouts.iter().filter(|l| l.available).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::{EXAMPLE, desk_setup, macbook_setup};

    #[test]
    fn snapshot_from_example() {
        let config = Config::parse(EXAMPLE, &macbook_setup());
        let hud = HudSnapshot::from_config(&config, &desk_setup());
        assert!(!hud.visible);
        assert_eq!(hud.display_setup_name, "Studio Display XDR + 1");
        assert_eq!(hud.layouts.len(), 2);
        let perso = &hud.layouts[0];
        assert!(perso.available);
        assert_eq!(perso.variant_name.as_deref(), Some("Desk"));
        assert_eq!(perso.hotkey_tokens, vec!["⌥", "1"]);
        assert_eq!(perso.apps, vec!["Slack", "Google Chrome"]);
        assert_eq!(perso.tiles[1].screen, 2);
        let work = &hud.layouts[1];
        assert!(!work.available);
        assert!(work.tiles.is_empty());
        assert_eq!(hud.available_count(), 1);
    }

    #[test]
    fn all_displays_fallback_is_available_when_unplugged() {
        use crate::config::tests::ALL_DISPLAYS;
        let config = Config::parse(ALL_DISPLAYS, &macbook_setup());
        let desk = HudSnapshot::from_config(&config, &desk_setup());
        assert_eq!(desk.layouts[0].variant_name.as_deref(), Some("Desk"));
        assert_eq!(desk.layouts[0].tiles[0].width, 70.0);
        let laptop = HudSnapshot::from_config(&config, &macbook_setup());
        let entry = &laptop.layouts[0];
        assert!(entry.available);
        assert_eq!(entry.variant_name.as_deref(), Some("All displays"));
        assert_eq!(entry.tiles[0].width, 100.0);
        assert_eq!(laptop.available_count(), 1);
    }

    #[test]
    fn tiles_scale_into_preview() {
        let tile = HudTileRect::from_rule(&WindowRule::new("A", 50.0, 0.0, 50.0, 100.0));
        assert_eq!(tile.scaled(200.0, 100.0), (100.0, 0.0, 100.0, 100.0));
    }

    #[test]
    fn toast_builder() {
        let toast =
            HudToast::new(3, HudToastKind::Warning, "Missing").with_message("Slack is not running");
        assert_eq!(toast.duration_ms, HudToast::DEFAULT_DURATION_MS);
        assert_eq!(toast.message.as_deref(), Some("Slack is not running"));
    }
}
