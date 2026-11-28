//! Connected displays, in Vitrail's screen order (left to right, then top to
//! bottom), and the current [`DisplaySetup`].

use crate::config::{DisplayDescriptor, DisplaySetup, Spacing};
use crate::geometry::{self, Rect};

/// One connected display.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenInfo {
    /// 1-based, as used by `WindowRule::screen`.
    pub index: u32,
    pub display_id: u32,
    pub name: String,
    pub is_builtin: bool,
    /// The screen with the menu bar.
    pub is_primary: bool,
    pub scale: f64,
    /// CGDisplayBounds (global, top-left origin).
    pub bounds: Rect,
    /// NSScreen.frame (bottom-left origin).
    pub frame: Rect,
    /// NSScreen.visibleFrame (bottom-left origin, minus menu bar and Dock).
    pub visible_frame: Rect,
}

impl ScreenInfo {
    pub fn descriptor(&self) -> DisplayDescriptor {
        DisplayDescriptor {
            name: self.name.clone(),
            is_builtin: self.is_builtin,
            is_primary: self.is_primary,
            scale: self.scale,
            frame: self.bounds,
        }
    }
}

/// Connected displays in screen order.
pub fn screens() -> Vec<ScreenInfo> {
    // STUB: NSScreen.screens sorted by (bounds.min_x, bounds.min_y, display id)
    Vec::new()
}

/// The current display setup (what layout variants are matched against).
pub fn current_display_setup() -> DisplaySetup {
    DisplaySetup::new(screens().iter().map(ScreenInfo::descriptor).collect())
}

/// Screen `index` (1-based); out of range → the primary screen.
pub fn screen_at(index: u32) -> Option<ScreenInfo> {
    let all = screens();
    all.iter()
        .find(|s| s.index == index)
        .or_else(|| all.iter().find(|s| s.is_primary))
        .or(all.first())
        .cloned()
}

/// The Accessibility frame for a percentage tile on screen `screen_index`.
pub fn tile_frame(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    screen_index: u32,
    spacing: Spacing,
) -> Option<Rect> {
    let target = screen_at(screen_index)?;
    let primary_height = screens()
        .iter()
        .find(|s| s.is_primary)
        .map(|s| s.frame.height)
        .unwrap_or(target.frame.height);
    let gap = geometry::spacing_pixels(spacing, target.visible_frame);
    Some(geometry::tile_frame(
        target.visible_frame,
        primary_height,
        x,
        y,
        width,
        height,
        gap,
    ))
}
