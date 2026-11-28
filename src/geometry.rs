//! Platform-neutral geometry: `Rect` and the percent → pixel tile math.
//!
//! Everything here is pure so it can be unit-tested without a display.

use serde::{Deserialize, Serialize};

use crate::config::Spacing;

/// An axis-aligned box (`x`, `y` is the origin corner).
///
/// The coordinate space depends on the caller: display descriptors use
/// CoreGraphics global display coordinates (top-left origin of the primary
/// display), AppKit visible frames use bottom-left origin.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn min_x(&self) -> f64 {
        self.x
    }

    pub fn min_y(&self) -> f64 {
        self.y
    }

    pub fn max_x(&self) -> f64 {
        self.x + self.width
    }

    pub fn max_y(&self) -> f64 {
        self.y + self.height
    }

    pub fn is_empty(&self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }
}

/// Converts a [`Spacing`] to pixels for a screen whose usable area is `visible`.
///
/// Percentages are relative to the smaller side of the usable area.
pub fn spacing_pixels(spacing: Spacing, visible: Rect) -> f64 {
    if spacing.is_percent {
        visible.width.min(visible.height) * spacing.value / 100.0
    } else {
        spacing.value
    }
}

/// Converts a percentage tile (`x`, `y`, `width`, `height` in 0–100) to an
/// Accessibility-API frame (top-left origin relative to the primary screen).
///
/// * `visible` — the target screen's AppKit visible frame (bottom-left origin).
/// * `primary_height` — the primary screen's full frame height (AppKit).
/// * `gap` — spacing in pixels ([`spacing_pixels`]). Screen edges get a full
///   gap, edges shared with a neighbour tile get half, so neighbours end up
///   exactly `gap` apart.
pub fn tile_frame(
    visible: Rect,
    primary_height: f64,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    gap: f64,
) -> Rect {
    let raw_x = visible.x + visible.width * x / 100.0;
    let raw_ns_y = visible.y + visible.height - visible.height * y / 100.0;
    let raw_w = visible.width * width / 100.0;
    let raw_h = visible.height * height / 100.0;
    let ax_y = primary_height - raw_ns_y;

    let left = if x < 1.0 { gap } else { gap / 2.0 };
    let top = if y < 1.0 { gap } else { gap / 2.0 };
    let right = if x + width > 99.0 { gap } else { gap / 2.0 };
    let bottom = if y + height > 99.0 { gap } else { gap / 2.0 };

    Rect {
        x: raw_x + left,
        y: ax_y + top,
        width: raw_w - left - right,
        height: raw_h - top - bottom,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spacing_percent_uses_smaller_side() {
        let visible = Rect::new(0.0, 0.0, 1000.0, 500.0);
        assert_eq!(spacing_pixels(Spacing::percent(2.0), visible), 10.0);
        assert_eq!(spacing_pixels(Spacing::pixels(7.0), visible), 7.0);
    }

    #[test]
    fn full_screen_tile_gets_full_gap_on_every_edge() {
        // Single screen 1000×800, menu bar 25pt: visible frame starts at y=0, height 775.
        let visible = Rect::new(0.0, 0.0, 1000.0, 775.0);
        let frame = tile_frame(visible, 800.0, 0.0, 0.0, 100.0, 100.0, 10.0);
        assert_eq!(frame, Rect::new(10.0, 35.0, 980.0, 755.0));
    }

    #[test]
    fn neighbour_tiles_are_one_gap_apart() {
        let visible = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let left = tile_frame(visible, 800.0, 0.0, 0.0, 50.0, 100.0, 10.0);
        let right = tile_frame(visible, 800.0, 50.0, 0.0, 50.0, 100.0, 10.0);
        assert_eq!(right.min_x() - left.max_x(), 10.0);
        assert_eq!(left.min_x(), 10.0);
        assert_eq!(right.max_x(), 990.0);
    }
}
