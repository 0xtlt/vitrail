//! Design tokens: one spatial scale, one type scale, concentric radii and
//! adaptive (light / dark) semantic colors. Every view reads from here, never
//! from raw numbers, so the whole configurator stays on one rhythm.

use prism::prelude::*;

/// The 4 pt spatial scale (with the 1 / 2 / 6 pt half-steps hairlines and
/// tight controls need). Nothing in the UI is spaced off this scale.
pub const SPACE: [f32; 13] = [
    0.0, 1.0, 2.0, 4.0, 6.0, 8.0, 12.0, 16.0, 20.0, 24.0, 32.0, 40.0, 48.0,
];

pub const S1: f32 = SPACE[1];
pub const S2: f32 = SPACE[2];
pub const S4: f32 = SPACE[3];
pub const S6: f32 = SPACE[4];
pub const S8: f32 = SPACE[5];
pub const S12: f32 = SPACE[6];
pub const S16: f32 = SPACE[7];
pub const S20: f32 = SPACE[8];
pub const S24: f32 = SPACE[9];
pub const S32: f32 = SPACE[10];
pub const S40: f32 = SPACE[11];
pub const S48: f32 = SPACE[12];

/// Layout metrics of the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// The text rail: pane titles, section labels and row titles all start here.
    pub gutter: f32,
    /// Horizontal inset of a row inside its card.
    pub row_px: f32,
    /// Where a card's edge sits (`gutter - row_px`), so row text lands on the rail.
    pub card_edge: f32,
    pub section_gap: f32,
    /// Section label → card.
    pub label_gap: f32,
    pub header_h: f32,
    pub row_h: f32,
    pub row_h_described: f32,
    pub row_h_compact: f32,
    pub sidebar_w: f32,
    pub content_max: f32,
    /// Gap between the window edge and the raised content panel.
    pub panel_inset: f32,
    pub icon: f32,
    pub dot: f32,
}

pub const METRICS: Metrics = Metrics {
    gutter: S32,
    row_px: S16,
    card_edge: S32 - S16,
    section_gap: S24,
    label_gap: S8,
    header_h: 52.0,
    row_h: S48,
    row_h_described: 60.0,
    row_h_compact: 28.0,
    sidebar_w: 220.0,
    content_max: 720.0,
    panel_inset: S8,
    icon: S16,
    dot: S8,
};

/// Concentric radii: inner shapes use a smaller radius than what holds them.
pub const RADIUS_SM: f32 = 4.0;
pub const RADIUS_MD: f32 = 6.0;
pub const RADIUS_LG: f32 = 8.0;

/// Type scale (points).
pub const TEXT_XS: f32 = 11.0;
pub const TEXT_SM: f32 = 12.0;
pub const TEXT_MD: f32 = 13.0;
pub const TEXT_LG: f32 = 14.0;
pub const TEXT_XL: f32 = 20.0;
pub const TEXT_DISPLAY: f32 = 28.0;

/// Control heights.
pub const CONTROL_H: f32 = 28.0;
pub const CONTROL_H_SM: f32 = 22.0;

/// Semantic, adaptive colors (they follow the macOS appearance live).
pub mod color {
    use super::*;

    fn pair(light: u32, dark: u32) -> Color {
        adaptive(rgb(light), rgb(dark))
    }

    fn pair_a(light: (u32, f32), dark: (u32, f32)) -> Color {
        adaptive(rgba(light.0, light.1), rgba(dark.0, dark.1))
    }

    /// The window canvas and the sidebar.
    pub fn bg_deep() -> Color {
        pair(0xECECEF, 0x131417)
    }
    /// The raised content panel.
    pub fn bg_base() -> Color {
        pair(0xF7F7F9, 0x1A1B1F)
    }
    /// Raised settings cards.
    pub fn surface() -> Color {
        pair(0xFFFFFF, 0x22242A)
    }
    /// Recessed control wells (segmented controls, keycap trays, inputs).
    pub fn surface_alt() -> Color {
        pair(0xF0F0F4, 0x2A2C34)
    }
    /// The elevated thumb of a segmented control.
    pub fn thumb() -> Color {
        pair(0xFFFFFF, 0x464955)
    }
    pub fn border_weak() -> Color {
        pair_a((0x000000, 0.07), (0xFFFFFF, 0.06))
    }
    pub fn border_muted() -> Color {
        pair_a((0x000000, 0.12), (0xFFFFFF, 0.11))
    }
    pub fn text_base() -> Color {
        pair(0x1C1C21, 0xECEDF0)
    }
    pub fn text_muted() -> Color {
        pair(0x5E6069, 0xA2A5AE)
    }
    pub fn text_faint() -> Color {
        pair(0x8E9099, 0x6C6F79)
    }
    pub fn accent() -> Color {
        pair(0x3A6DF0, 0x5B8CFF)
    }
    /// Text on an accent fill.
    pub fn on_accent() -> Color {
        Color::WHITE
    }
    pub fn accent_soft() -> Color {
        pair_a((0x3A6DF0, 0.12), (0x5B8CFF, 0.18))
    }
    pub fn success() -> Color {
        pair(0x1A9E6A, 0x34C88A)
    }
    pub fn success_soft() -> Color {
        pair_a((0x1A9E6A, 0.12), (0x34C88A, 0.16))
    }
    pub fn warning() -> Color {
        pair(0xC97C0A, 0xF2A93B)
    }
    pub fn warning_soft() -> Color {
        pair_a((0xD98A12, 0.12), (0xF2A93B, 0.14))
    }
    pub fn danger() -> Color {
        pair(0xD63C31, 0xFF6B5E)
    }
    pub fn danger_soft() -> Color {
        pair_a((0xD63C31, 0.10), (0xFF6B5E, 0.14))
    }
    /// Sidebar navigation fills.
    pub fn nav_active() -> Color {
        pair_a((0x000000, 0.075), (0xFFFFFF, 0.085))
    }
    pub fn nav_hover() -> Color {
        pair_a((0x000000, 0.04), (0xFFFFFF, 0.045))
    }
    /// The dark preview stage behind the layout canvas (dark in both modes).
    pub fn stage() -> Color {
        pair(0x24262C, 0x0E0F12)
    }
    pub fn stage_border() -> Color {
        pair_a((0x000000, 0.18), (0xFFFFFF, 0.07))
    }
    /// Display bezels and screens on the stage.
    pub fn bezel() -> Color {
        rgb(0x0B0C0E)
    }
    pub fn screen() -> Color {
        rgb(0x30333B)
    }
    pub fn stage_text() -> Color {
        rgba(0xFFFFFF, 0.62)
    }
    pub fn stage_text_faint() -> Color {
        rgba(0xFFFFFF, 0.38)
    }
    /// Keycaps: top face, its lighter top edge, and the darker skirt.
    pub fn key_face() -> Color {
        pair(0xFFFFFF, 0x3B3D45)
    }
    pub fn key_face_pressed() -> Color {
        pair(0xF3F3F6, 0x33353C)
    }
    pub fn key_edge() -> Color {
        pair_a((0xFFFFFF, 1.0), (0xFFFFFF, 0.10))
    }
    pub fn key_skirt() -> Color {
        pair(0xC5C6CE, 0x1B1C21)
    }
    pub fn key_text() -> Color {
        pair(0x2A2B31, 0xE6E7EB)
    }
    pub fn shadow() -> Color {
        rgba(0x000000, 0.10)
    }
    pub fn shadow_soft() -> Color {
        rgba(0x000000, 0.05)
    }
    pub fn scrim() -> Color {
        pair_a((0x000000, 0.20), (0x000000, 0.45))
    }
    /// macOS window controls in the miniature previews.
    pub fn light_red() -> Color {
        rgb(0xFF5F57)
    }
    pub fn light_yellow() -> Color {
        rgb(0xFEBC2E)
    }
    pub fn light_green() -> Color {
        rgb(0x28C840)
    }
}

/// The tile color of the `index`-th window of a layout: calm, distinct hues.
pub fn tile_hue(index: usize) -> Color {
    const HUES: [u32; 6] = [0x5B8CFF, 0x34C88A, 0xF2A93B, 0xC77DFF, 0x4CC9F0, 0xFF7A90];
    rgb(HUES[index % HUES.len()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_put_row_text_on_the_rail() {
        assert_eq!(METRICS.card_edge + METRICS.row_px, METRICS.gutter);
        const { assert!(RADIUS_SM < RADIUS_MD && RADIUS_MD < RADIUS_LG) };
    }

    #[test]
    fn spacing_is_on_the_scale() {
        for v in [
            METRICS.gutter,
            METRICS.row_px,
            METRICS.section_gap,
            METRICS.label_gap,
            METRICS.panel_inset,
            METRICS.icon,
            METRICS.dot,
        ] {
            assert!(SPACE.contains(&v), "{v} is off the scale");
        }
    }

    #[test]
    fn colors_adapt_to_dark_mode() {
        assert!(color::bg_deep().dark.is_some());
        assert!(color::surface().dark.is_some());
        assert!(color::text_base().dark.is_some());
        assert_ne!(tile_hue(0), tile_hue(1));
        assert_eq!(tile_hue(0), tile_hue(6));
    }
}
