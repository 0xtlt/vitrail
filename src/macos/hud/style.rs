//! Pure HUD styling: the dark glass palette and per-state emphasis.

use crate::hud_model::HudToastKind;

/// sRGB color, components 0–1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Rgba {
    pub const fn new(r: f64, g: f64, b: f64, a: f64) -> Self {
        Self { r, g, b, a }
    }

    /// `#rrggbb` with alpha.
    pub const fn hex(rgb: u32, a: f64) -> Self {
        Self {
            r: ((rgb >> 16) & 0xff) as f64 / 255.0,
            g: ((rgb >> 8) & 0xff) as f64 / 255.0,
            b: (rgb & 0xff) as f64 / 255.0,
            a,
        }
    }

    pub const fn white(a: f64) -> Self {
        Self::new(1.0, 1.0, 1.0, a)
    }

    pub const fn black(a: f64) -> Self {
        Self::new(0.0, 0.0, 0.0, a)
    }

    pub fn with_alpha(self, a: f64) -> Self {
        Self { a, ..self }
    }
}

/// Obsidian glass surface (#141518).
pub const SURFACE: Rgba = Rgba::hex(0x141518, 0.88);
/// Top sheen of the surface gradient (fades to clear by mid-height).
pub const SHEEN: Rgba = Rgba::white(0.07);
/// One-physical-pixel inner rim.
pub const RIM: Rgba = Rgba::white(0.12);

/// Layered drop shadow: wide ambient + tight contact.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    pub opacity: f32,
    pub radius: f64,
    /// Layer coordinates (y up), so negative drops the shadow downwards.
    pub offset_y: f64,
}

pub const AMBIENT_SHADOW: Shadow = Shadow {
    opacity: 0.42,
    radius: 18.0,
    offset_y: -10.0,
};
pub const CONTACT_SHADOW: Shadow = Shadow {
    opacity: 0.30,
    radius: 2.5,
    offset_y: -1.0,
};

/// Selection capsule behind the highlighted cell.
pub const HIGHLIGHT_FILL: Rgba = Rgba::white(0.13);
pub const HIGHLIGHT_RIM: Rgba = Rgba::white(0.10);

/// Miniature screen recess.
pub const GLYPH_RECESS: Rgba = Rgba::black(0.38);
pub const GLYPH_RIM: Rgba = Rgba::white(0.10);
/// Dashed outline of a layout with no variant for these displays.
pub const GLYPH_DASH: Rgba = Rgba::white(0.32);
pub const GLYPH_DASH_PATTERN: [f64; 2] = [2.0, 1.5];

/// Keycap badge (icon style).
pub const KEYCAP_FILL: Rgba = Rgba::white(0.09);
pub const KEYCAP_RIM: Rgba = Rgba::white(0.12);

/// Fallback app badge (monochrome, initial letter).
pub const BADGE_TOP: Rgba = Rgba::hex(0x4a4c52, 1.0);
pub const BADGE_BOTTOM: Rgba = Rgba::hex(0x2c2d31, 1.0);
pub const BADGE_RIM: Rgba = Rgba::white(0.16);
pub const BADGE_TEXT: Rgba = Rgba::white(0.92);

/// Toast subtitle.
pub const TOAST_TITLE: Rgba = Rgba::white(0.96);
pub const TOAST_MESSAGE: Rgba = Rgba::white(0.58);

/// Semantic status dot of a toast.
pub fn dot_color(kind: HudToastKind) -> Rgba {
    match kind {
        // emerald
        HudToastKind::Applied => Rgba::hex(0x34d399, 1.0),
        // sky / indigo
        HudToastKind::Info => Rgba::hex(0x7aa2ff, 1.0),
        // amber
        HudToastKind::Warning => Rgba::hex(0xfbbf24, 1.0),
        // coral red
        HudToastKind::Error => Rgba::hex(0xff6b6b, 1.0),
    }
}

/// Emphasis of one strip cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellTone {
    /// Name / keycap text.
    pub label: Rgba,
    /// Hotkey legend next to the name.
    pub legend: Rgba,
    /// Mini tile fill.
    pub tile: Rgba,
    /// Icon opacity.
    pub icon_opacity: f32,
    /// Dashed outline instead of a filled recess rim.
    pub dashed: bool,
}

/// The tone of a cell: bright when it is the active layout, muted
/// otherwise, and further dimmed (dashed glyph) when it has no variant for
/// the current displays.
pub fn cell_tone(active: bool, available: bool) -> CellTone {
    let mut tone = if active {
        CellTone {
            label: Rgba::white(1.0),
            legend: Rgba::white(0.62),
            tile: Rgba::white(0.92),
            icon_opacity: 1.0,
            dashed: false,
        }
    } else {
        CellTone {
            label: Rgba::white(0.55),
            legend: Rgba::white(0.36),
            tile: Rgba::white(0.36),
            icon_opacity: 0.72,
            dashed: false,
        }
    };
    if !available {
        tone.label = tone.label.with_alpha(tone.label.a * 0.7);
        tone.legend = tone.legend.with_alpha(tone.legend.a * 0.7);
        tone.icon_opacity *= 0.6;
        tone.dashed = true;
    }
    tone
}

/// The letter shown on a fallback app badge.
pub fn initial(app: &str) -> String {
    app.chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "•".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colors() {
        let c = Rgba::hex(0x141518, 0.88);
        assert!((c.r - 20.0 / 255.0).abs() < 1e-9);
        assert!((c.g - 21.0 / 255.0).abs() < 1e-9);
        assert!((c.b - 24.0 / 255.0).abs() < 1e-9);
        assert_eq!(c.a, 0.88);
        assert_eq!(SURFACE, c);
    }

    #[test]
    fn every_toast_kind_has_a_distinct_dot() {
        let kinds = [
            HudToastKind::Applied,
            HudToastKind::Info,
            HudToastKind::Warning,
            HudToastKind::Error,
        ];
        for (i, a) in kinds.iter().enumerate() {
            assert_eq!(dot_color(*a).a, 1.0);
            for b in &kinds[i + 1..] {
                assert_ne!(dot_color(*a), dot_color(*b));
            }
        }
        // emerald is green-dominant, coral is red-dominant
        let ok = dot_color(HudToastKind::Applied);
        assert!(ok.g > ok.r && ok.g > ok.b);
        let err = dot_color(HudToastKind::Error);
        assert!(err.r > err.g && err.r > err.b);
    }

    #[test]
    fn active_cells_are_brighter() {
        let on = cell_tone(true, true);
        let off = cell_tone(false, true);
        assert_eq!(on.label.a, 1.0);
        assert_eq!(off.label.a, 0.55);
        assert!(on.tile.a > off.tile.a);
        assert!(on.icon_opacity > off.icon_opacity);
        assert!(!on.dashed && !off.dashed);
    }

    #[test]
    fn unavailable_cells_dim_and_dash() {
        let tone = cell_tone(false, false);
        assert!(tone.dashed);
        assert!(tone.label.a < cell_tone(false, true).label.a);
        assert!(cell_tone(true, false).dashed);
    }

    #[test]
    fn initials() {
        assert_eq!(initial("slack"), "S");
        assert_eq!(initial("  1Password"), "1");
        assert_eq!(initial("Été"), "É");
        assert_eq!(initial("—"), "•");
    }
}
