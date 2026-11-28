//! Pure HUD geometry: capsule and cell frames, miniature tiles, toast sizing
//! and where the panel sits on screen.
//!
//! Frames inside a capsule use a top-left origin (x right, y down), like the
//! layout tiles. [`flip`] converts them to the bottom-left origin of the
//! (unflipped) Core Animation layers; [`scene`] works in AppKit screen
//! coordinates (bottom-left origin). Text is measured through [`Measure`] so
//! everything here runs without a window server.

use crate::config::{HudPosition, HudStyle};
use crate::geometry::Rect;
use crate::hud_model::{HudLayoutEntry, HudTileRect};

// MARK: Metrics (points)

/// Height of the layout strip capsule.
pub const CAPSULE_HEIGHT: f64 = 44.0;
/// Transparent room around the capsules so the soft shadow never clips.
pub const PANEL_PAD_X: f64 = 32.0;
pub const PANEL_PAD_Y: f64 = 48.0;
/// Distance between the strip capsule and the visible frame's edge.
pub const EDGE_INSET: f64 = 60.0;
/// Smallest gap kept between a capsule and the sides of the screen (the
/// horizontal shadow room).
pub const SCREEN_MARGIN: f64 = PANEL_PAD_X;

/// Capsule edge → cell (all four sides), so cells are `44 - 2 × 5 = 34` tall.
pub const CAPSULE_INSET: f64 = 5.0;
pub const CELL_HEIGHT: f64 = CAPSULE_HEIGHT - 2.0 * CAPSULE_INSET;
pub const CELL_PAD_X: f64 = 11.0;
pub const CELL_SPACING: f64 = 2.0;

/// One screen of a miniature layout glyph.
pub const GLYPH_WIDTH: f64 = 26.0;
pub const GLYPH_HEIGHT: f64 = 18.0;
pub const GLYPH_RADIUS: f64 = 4.0;
/// Gap between the glyphs of a multi-screen layout.
pub const GLYPH_GAP: f64 = 3.0;
pub const MAX_GLYPH_SCREENS: usize = 3;
/// Glyph edge → first tile.
pub const GLYPH_INSET: f64 = 2.0;
/// Gap between adjacent mini tiles.
pub const TILE_GAP: f64 = 1.0;
pub const TILE_MIN: f64 = 1.5;
pub const TILE_RADIUS: f64 = 1.5;

pub const GLYPH_TO_TEXT: f64 = 8.0;
pub const NAME_TO_KEYS: f64 = 6.0;
pub const NAME_MAX_WIDTH: f64 = 120.0;
pub const NAME_COMPACT_MAX_WIDTH: f64 = 64.0;

/// App icons (icon style).
pub const ICON_SIZE: f64 = 18.0;
pub const ICON_RADIUS: f64 = 5.0;
/// Horizontal advance between overlapping icons (4 pt overlap).
pub const ICON_STEP: f64 = 14.0;
pub const MAX_ICONS: usize = 4;
pub const MAX_ICONS_COMPACT: usize = 2;
pub const ICON_TO_OVERFLOW: f64 = 4.0;

/// Hotkey keycap badge (icon style).
pub const KEYCAP_HEIGHT: f64 = 18.0;
pub const KEYCAP_PAD_X: f64 = 5.0;
pub const KEYCAP_MIN_WIDTH: f64 = 18.0;
pub const KEYCAP_RADIUS: f64 = 5.0;
pub const KEYCAP_TO_ICONS: f64 = 7.0;

/// Toast capsule.
pub const TOAST_HEIGHT: f64 = 40.0;
pub const TOAST_PAD_X: f64 = 16.0;
pub const TOAST_DOT: f64 = 8.0;
pub const DOT_TO_TITLE: f64 = 9.0;
pub const TITLE_TO_MESSAGE: f64 = 7.0;
pub const TOAST_MAX_WIDTH: f64 = 460.0;
pub const TOAST_MIN_MESSAGE: f64 = 40.0;
/// Gap between the strip capsule and a toast stacked next to it.
pub const STACK_GAP: f64 = 10.0;

/// Text shown when the config has no layouts.
pub const EMPTY_TEXT: &str = "No layouts configured";

// MARK: Text measurement

/// Which font a piece of HUD text uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextRole {
    /// Layout name (11 pt medium).
    Name,
    /// Hotkey legend `⌥1` (11 pt medium, tabular digits).
    Keys,
    /// Keycap badge text in icon style (10.5 pt semibold, tabular digits).
    Keycap,
    /// `+2` after the icons.
    Overflow,
    /// Initial letter inside a fallback app badge.
    Initial,
    /// Toast title (12.5 pt semibold).
    ToastTitle,
    /// Toast subtitle (11.5 pt regular).
    ToastMessage,
}

pub trait Measure {
    /// Rendered width of `text` in `role`'s font, in points.
    fn text_width(&self, role: TextRole, text: &str) -> f64;
    /// Height of one line in `role`'s font.
    fn line_height(&self, role: TextRole) -> f64;
}

/// A text run placed in its container (top-left origin).
#[derive(Debug, Clone, PartialEq)]
pub struct TextSlot {
    pub role: TextRole,
    pub text: String,
    pub frame: Rect,
    /// The natural width did not fit and the text is truncated.
    pub truncated: bool,
}

fn text_slot(
    m: &impl Measure,
    role: TextRole,
    text: &str,
    x: f64,
    center_y: f64,
    max_width: f64,
) -> TextSlot {
    let natural = m.text_width(role, text).ceil();
    let width = natural.min(max_width.max(0.0));
    let height = m.line_height(role).ceil();
    TextSlot {
        role,
        text: text.to_string(),
        frame: Rect::new(x, snap(center_y - height / 2.0), width, height),
        truncated: natural > width,
    }
}

/// Rounds to the half-point grid (one physical pixel on Retina).
pub fn snap(v: f64) -> f64 {
    (v * 2.0).round() / 2.0
}

/// Converts a top-left-origin frame inside a container of height
/// `container_height` into the bottom-left origin used by layers.
pub fn flip(r: Rect, container_height: f64) -> Rect {
    Rect::new(r.x, container_height - r.y - r.height, r.width, r.height)
}

// MARK: Strip

/// How much each cell shows; [`strip_layout`] steps down until it fits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Density {
    Full,
    Compact,
    Minimal,
}

/// One layout cell of the strip, in capsule coordinates (top-left origin).
#[derive(Debug, Clone, PartialEq)]
pub struct CellLayout {
    /// Index in `HudSnapshot::layouts` (`None` for the empty-state cell).
    pub entry: Option<usize>,
    /// The cell (and the highlight capsule's frame when it is selected).
    pub frame: Rect,
    /// One glyph per screen, with that screen's 1-based index.
    pub glyphs: Vec<(u32, Rect)>,
    pub name: Option<TextSlot>,
    pub keys: Option<TextSlot>,
    /// Icon style: the hotkey badge and its centered label.
    pub keycap: Option<(Rect, TextSlot)>,
    /// Icon style: one frame per shown app, left to right.
    pub icons: Vec<(String, Rect)>,
    /// `+N` when more apps than shown.
    pub overflow: Option<TextSlot>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StripLayout {
    pub width: f64,
    pub height: f64,
    pub density: Density,
    pub cells: Vec<CellLayout>,
}

impl StripLayout {
    /// The cell showing `snapshot.layouts[index]`.
    pub fn cell_for(&self, index: usize) -> Option<&CellLayout> {
        self.cells.iter().find(|c| c.entry == Some(index))
    }
}

/// The hotkey legend: keycap tokens joined (`⌥1`, `⌃⌥←`).
pub fn hotkey_legend(entry: &HudLayoutEntry) -> String {
    entry.hotkey_tokens.concat()
}

/// Distinct screens of `tiles`, ascending, at most [`MAX_GLYPH_SCREENS`];
/// a layout without tiles still gets one (empty) glyph.
pub fn glyph_screens(tiles: &[HudTileRect]) -> Vec<u32> {
    let mut screens: Vec<u32> = tiles.iter().map(|t| t.screen).collect();
    screens.sort_unstable();
    screens.dedup();
    screens.truncate(MAX_GLYPH_SCREENS);
    if screens.is_empty() {
        screens.push(1);
    }
    screens
}

/// Width of the glyph group for `screens` screens.
pub fn glyph_group_width(screens: usize) -> f64 {
    let n = screens.max(1) as f64;
    n * GLYPH_WIDTH + (n - 1.0) * GLYPH_GAP
}

/// The miniature tiles of `screen` inside `glyph` (same coordinate space as
/// `glyph`, top-left origin), inset so neighbours keep a hairline gap.
pub fn mini_tiles(tiles: &[HudTileRect], screen: u32, glyph: Rect) -> Vec<Rect> {
    let inner = Rect::new(
        glyph.x + GLYPH_INSET,
        glyph.y + GLYPH_INSET,
        glyph.width - 2.0 * GLYPH_INSET,
        glyph.height - 2.0 * GLYPH_INSET,
    );
    let half_gap = TILE_GAP / 2.0;
    tiles
        .iter()
        .filter(|t| t.screen == screen)
        .map(|t| {
            let (x, y, w, h) = t.scaled(inner.width, inner.height);
            // Clamp into the screen, then pull each edge in by half a gap.
            let x0 = x.clamp(0.0, inner.width) + half_gap;
            let y0 = y.clamp(0.0, inner.height) + half_gap;
            let x1 = (x + w).clamp(0.0, inner.width) - half_gap;
            let y1 = (y + h).clamp(0.0, inner.height) - half_gap;
            let (x0, x1) = (snap(inner.x + x0), snap(inner.x + x1));
            let (y0, y1) = (snap(inner.y + y0), snap(inner.y + y1));
            Rect::new(x0, y0, (x1 - x0).max(TILE_MIN), (y1 - y0).max(TILE_MIN))
        })
        .collect()
}

fn layouts_cell(entry: &HudLayoutEntry, density: Density, x: f64, m: &impl Measure) -> CellLayout {
    let mid = CAPSULE_INSET + CELL_HEIGHT / 2.0;
    let screens = glyph_screens(&entry.tiles);
    let mut cursor = x + CELL_PAD_X;
    let glyph_y = snap(mid - GLYPH_HEIGHT / 2.0);
    let glyphs: Vec<(u32, Rect)> = screens
        .iter()
        .enumerate()
        .map(|(i, &screen)| {
            let gx = cursor + i as f64 * (GLYPH_WIDTH + GLYPH_GAP);
            (screen, Rect::new(gx, glyph_y, GLYPH_WIDTH, GLYPH_HEIGHT))
        })
        .collect();
    cursor += glyph_group_width(screens.len());

    let name = match density {
        Density::Full | Density::Compact if !entry.name.is_empty() => {
            let max = if density == Density::Full {
                NAME_MAX_WIDTH
            } else {
                NAME_COMPACT_MAX_WIDTH
            };
            let slot = text_slot(
                m,
                TextRole::Name,
                &entry.name,
                cursor + GLYPH_TO_TEXT,
                mid,
                max,
            );
            cursor = slot.frame.max_x();
            Some(slot)
        }
        _ => None,
    };

    let legend = hotkey_legend(entry);
    let keys = (!legend.is_empty()).then(|| {
        let gap = if name.is_some() {
            NAME_TO_KEYS
        } else {
            GLYPH_TO_TEXT
        };
        let slot = text_slot(m, TextRole::Keys, &legend, cursor + gap, mid, f64::MAX);
        cursor = slot.frame.max_x();
        slot
    });

    CellLayout {
        entry: Some(entry.index),
        frame: Rect::new(x, CAPSULE_INSET, cursor + CELL_PAD_X - x, CELL_HEIGHT),
        glyphs,
        name,
        keys,
        keycap: None,
        icons: Vec::new(),
        overflow: None,
    }
}

fn icons_cell(entry: &HudLayoutEntry, density: Density, x: f64, m: &impl Measure) -> CellLayout {
    let mid = CAPSULE_INSET + CELL_HEIGHT / 2.0;
    let mut cursor = x + CELL_PAD_X;

    let legend = hotkey_legend(entry);
    let keycap = (!legend.is_empty()).then(|| {
        let text_w = m.text_width(TextRole::Keycap, &legend).ceil();
        let w = (text_w + 2.0 * KEYCAP_PAD_X).max(KEYCAP_MIN_WIDTH);
        let badge = Rect::new(cursor, snap(mid - KEYCAP_HEIGHT / 2.0), w, KEYCAP_HEIGHT);
        let mut label = text_slot(m, TextRole::Keycap, &legend, 0.0, mid, f64::MAX);
        label.frame.x = snap(badge.x + (w - label.frame.width) / 2.0);
        cursor = badge.max_x();
        (badge, label)
    });

    let max_icons = match density {
        Density::Full => MAX_ICONS,
        Density::Compact => MAX_ICONS_COMPACT,
        Density::Minimal => 0,
    };
    let mut glyphs = Vec::new();
    let mut icons = Vec::new();
    let mut overflow = None;
    if entry.apps.is_empty() || max_icons == 0 && keycap.is_none() {
        // Nothing to show as icons: fall back to the layout glyph.
        let start = if keycap.is_some() {
            cursor + KEYCAP_TO_ICONS
        } else {
            cursor
        };
        let screens = glyph_screens(&entry.tiles);
        let glyph_y = snap(mid - GLYPH_HEIGHT / 2.0);
        for (i, &screen) in screens.iter().enumerate() {
            let gx = start + i as f64 * (GLYPH_WIDTH + GLYPH_GAP);
            glyphs.push((screen, Rect::new(gx, glyph_y, GLYPH_WIDTH, GLYPH_HEIGHT)));
        }
        cursor = start + glyph_group_width(screens.len());
    } else if max_icons > 0 {
        let start = if keycap.is_some() {
            cursor + KEYCAP_TO_ICONS
        } else {
            cursor
        };
        let shown = entry.apps.len().min(max_icons);
        let icon_y = snap(mid - ICON_SIZE / 2.0);
        for (i, app) in entry.apps.iter().take(shown).enumerate() {
            let ix = start + i as f64 * ICON_STEP;
            icons.push((app.clone(), Rect::new(ix, icon_y, ICON_SIZE, ICON_SIZE)));
        }
        cursor = start + (shown - 1) as f64 * ICON_STEP + ICON_SIZE;
        let hidden = entry.apps.len() - shown;
        if hidden > 0 {
            let slot = text_slot(
                m,
                TextRole::Overflow,
                &format!("+{hidden}"),
                cursor + ICON_TO_OVERFLOW,
                mid,
                f64::MAX,
            );
            cursor = slot.frame.max_x();
            overflow = Some(slot);
        }
    }

    CellLayout {
        entry: Some(entry.index),
        frame: Rect::new(x, CAPSULE_INSET, cursor + CELL_PAD_X - x, CELL_HEIGHT),
        glyphs,
        name: None,
        keys: None,
        keycap,
        icons,
        overflow,
    }
}

fn empty_cell(m: &impl Measure) -> CellLayout {
    let mid = CAPSULE_INSET + CELL_HEIGHT / 2.0;
    let x = CAPSULE_INSET;
    let name = text_slot(m, TextRole::Name, EMPTY_TEXT, x + CELL_PAD_X, mid, f64::MAX);
    CellLayout {
        entry: None,
        frame: Rect::new(
            x,
            CAPSULE_INSET,
            name.frame.max_x() + CELL_PAD_X - x,
            CELL_HEIGHT,
        ),
        glyphs: Vec::new(),
        name: Some(name),
        keys: None,
        keycap: None,
        icons: Vec::new(),
        overflow: None,
    }
}

fn strip_at(
    entries: &[HudLayoutEntry],
    style: HudStyle,
    density: Density,
    m: &impl Measure,
) -> StripLayout {
    let mut cells = Vec::with_capacity(entries.len().max(1));
    if entries.is_empty() {
        cells.push(empty_cell(m));
    } else {
        let mut x = CAPSULE_INSET;
        for entry in entries {
            let cell = match style {
                HudStyle::Layouts => layouts_cell(entry, density, x, m),
                HudStyle::Icons => icons_cell(entry, density, x, m),
            };
            x = cell.frame.max_x() + CELL_SPACING;
            cells.push(cell);
        }
    }
    let content = cells.last().map_or(0.0, |c| c.frame.max_x());
    StripLayout {
        width: (content + CAPSULE_INSET).max(CAPSULE_HEIGHT),
        height: CAPSULE_HEIGHT,
        density,
        cells,
    }
}

/// Lays out the strip, dropping detail (shorter names, fewer icons, then
/// glyph + hotkey only) until it is at most `max_width` wide.
pub fn strip_layout(
    entries: &[HudLayoutEntry],
    style: HudStyle,
    max_width: f64,
    m: &impl Measure,
) -> StripLayout {
    let mut strip = strip_at(entries, style, Density::Full, m);
    for density in [Density::Compact, Density::Minimal] {
        if strip.width <= max_width {
            break;
        }
        strip = strip_at(entries, style, density, m);
    }
    strip
}

/// Widest capsule that fits on a screen whose visible frame is `visible`.
pub fn max_capsule_width(visible: Rect) -> f64 {
    (visible.width - 2.0 * SCREEN_MARGIN).max(CAPSULE_HEIGHT)
}

// MARK: Toast

#[derive(Debug, Clone, PartialEq)]
pub struct ToastLayout {
    pub width: f64,
    pub height: f64,
    /// The status dot (top-left origin, toast coordinates).
    pub dot: Rect,
    pub title: TextSlot,
    pub message: Option<TextSlot>,
}

/// A single-line pill: `● Title  message`. The message shrinks first, then
/// the title, so the pill never exceeds `max_width`.
pub fn toast_layout(
    title: &str,
    message: Option<&str>,
    max_width: f64,
    m: &impl Measure,
) -> ToastLayout {
    let mid = TOAST_HEIGHT / 2.0;
    let max_width = max_width.min(TOAST_MAX_WIDTH);
    let fixed = 2.0 * TOAST_PAD_X + TOAST_DOT + DOT_TO_TITLE;
    let title_w = m.text_width(TextRole::ToastTitle, title).ceil();
    let message = message.filter(|s| !s.trim().is_empty());
    let message_w = message.map(|s| m.text_width(TextRole::ToastMessage, s).ceil());

    let room = (max_width - fixed).max(0.0);
    let (title_max, message_max) = match message_w {
        None => (room, 0.0),
        Some(mw) => {
            let after_title = room - title_w - TITLE_TO_MESSAGE;
            if after_title >= mw {
                (title_w, mw)
            } else if after_title >= TOAST_MIN_MESSAGE {
                (title_w, after_title)
            } else {
                // Keep a little of the message, give the rest to the title.
                let msg = TOAST_MIN_MESSAGE.min(mw);
                ((room - msg - TITLE_TO_MESSAGE).max(0.0), msg)
            }
        }
    };

    let dot_x = TOAST_PAD_X;
    let dot = Rect::new(dot_x, mid - TOAST_DOT / 2.0, TOAST_DOT, TOAST_DOT);
    let title = text_slot(
        m,
        TextRole::ToastTitle,
        title,
        dot.max_x() + DOT_TO_TITLE,
        mid,
        title_max,
    );
    let message = message.map(|s| {
        text_slot(
            m,
            TextRole::ToastMessage,
            s,
            title.frame.max_x() + TITLE_TO_MESSAGE,
            mid,
            message_max,
        )
    });
    let end = message
        .as_ref()
        .map_or(title.frame.max_x(), |s| s.frame.max_x());
    ToastLayout {
        width: (end + TOAST_PAD_X).max(TOAST_HEIGHT * 2.0),
        height: TOAST_HEIGHT,
        dot,
        title,
        message,
    }
}

// MARK: Panel placement

/// Where the panel and its capsules go. `panel` is in AppKit screen
/// coordinates; `strip` and `toast` are panel-local, bottom-left origin.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub panel: Rect,
    pub strip: Option<Rect>,
    pub toast: Option<Rect>,
}

/// Fixed panel height: both capsule slots plus the shadow padding, so a
/// toast arriving or leaving never moves the strip.
pub const PANEL_HEIGHT: f64 = 2.0 * PANEL_PAD_Y + CAPSULE_HEIGHT + STACK_GAP + TOAST_HEIGHT;

/// Places the panel across `visible` (an `NSScreen.visibleFrame`) with the
/// capsules horizontally centered and the strip slot [`EDGE_INSET`] clear of the bottom or top
/// edge. A toast alone takes the strip's slot; next to the strip it stacks on
/// the side away from the edge.
pub fn scene(
    visible: Rect,
    position: HudPosition,
    strip: Option<(f64, f64)>,
    toast: Option<(f64, f64)>,
) -> Scene {
    // The panel spans the visible width and never resizes while it is up,
    // so capsules can come, go and glide without the window moving under
    // them. It is transparent and click-through, so the extra area is free.
    let width = visible.width.max(0.0).round();
    let height = PANEL_HEIGHT;
    let x = (visible.x + (visible.width - width) / 2.0).round();

    // Panel-local bottom of the strip slot.
    let (y, slot_y) = match position {
        HudPosition::Bottom => (visible.y + EDGE_INSET - PANEL_PAD_Y, PANEL_PAD_Y),
        HudPosition::Top => (
            visible.max_y() - EDGE_INSET + PANEL_PAD_Y - height,
            height - PANEL_PAD_Y - CAPSULE_HEIGHT,
        ),
    };
    let centered = |w: f64| ((width - w) / 2.0).round();

    let strip_frame = strip.map(|(w, h)| Rect::new(centered(w), slot_y, w, h));
    let toast_frame = toast.map(|(w, h)| {
        let ty = match (strip.is_some(), position) {
            (false, _) => slot_y + (CAPSULE_HEIGHT - h) / 2.0,
            (true, HudPosition::Bottom) => slot_y + CAPSULE_HEIGHT + STACK_GAP,
            (true, HudPosition::Top) => slot_y - STACK_GAP - h,
        };
        Rect::new(centered(w), ty, w, h)
    });
    Scene {
        panel: Rect::new(x, y.round(), width, height),
        strip: strip_frame,
        toast: toast_frame,
    }
}

/// Index of the screen whose frame contains `point` (the mouse), else 0.
pub fn screen_under(frames: &[Rect], point: (f64, f64)) -> usize {
    let (px, py) = point;
    frames
        .iter()
        .position(|f| px >= f.min_x() && px < f.max_x() && py >= f.min_y() && py < f.max_y())
        .unwrap_or(0)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::config::WindowRule;

    /// 6 pt per character, 14 pt lines.
    pub(crate) struct FixedMeasure;

    impl Measure for FixedMeasure {
        fn text_width(&self, _role: TextRole, text: &str) -> f64 {
            text.chars().count() as f64 * 6.0
        }
        fn line_height(&self, _role: TextRole) -> f64 {
            14.0
        }
    }

    fn tile(screen: u32, x: f64, y: f64, w: f64, h: f64) -> HudTileRect {
        let mut t = HudTileRect::from_rule(&WindowRule::new("App", x, y, w, h));
        t.screen = screen;
        t
    }

    pub(crate) fn entry(
        index: usize,
        name: &str,
        apps: &[&str],
        tiles: Vec<HudTileRect>,
    ) -> HudLayoutEntry {
        HudLayoutEntry {
            index,
            name: name.into(),
            hotkey: format!("alt+{}", index + 1),
            hotkey_tokens: vec!["⌥".into(), (index + 1).to_string()],
            variant_name: Some("Desk".into()),
            available: !tiles.is_empty(),
            tiles,
            apps: apps.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn halves() -> Vec<HudTileRect> {
        vec![
            tile(1, 0.0, 0.0, 50.0, 100.0),
            tile(1, 50.0, 0.0, 50.0, 100.0),
        ]
    }

    #[test]
    fn layouts_cell_metrics() {
        let entries = vec![entry(0, "Code", &["A", "B"], halves())];
        let strip = strip_layout(&entries, HudStyle::Layouts, 1000.0, &FixedMeasure);
        assert_eq!(strip.density, Density::Full);
        assert_eq!(strip.height, CAPSULE_HEIGHT);
        let cell = &strip.cells[0];
        // pad 11 + glyph 26 + gap 8 + "Code" 24 + gap 6 + "⌥1" 12 + pad 11 = 98
        assert_eq!(cell.frame, Rect::new(5.0, 5.0, 98.0, 34.0));
        assert_eq!(cell.glyphs, vec![(1, Rect::new(16.0, 13.0, 26.0, 18.0))]);
        let name = cell.name.as_ref().unwrap();
        assert_eq!(name.frame, Rect::new(50.0, 15.0, 24.0, 14.0));
        assert_eq!(cell.keys.as_ref().unwrap().text, "⌥1");
        // 5 + 98 + 5
        assert_eq!(strip.width, 108.0);
    }

    #[test]
    fn cells_are_spaced_and_centered_vertically() {
        let entries = vec![
            entry(0, "One", &["A"], halves()),
            entry(1, "Two", &["A"], halves()),
        ];
        let strip = strip_layout(&entries, HudStyle::Layouts, 1000.0, &FixedMeasure);
        let (a, b) = (&strip.cells[0], &strip.cells[1]);
        assert_eq!(b.frame.x, a.frame.max_x() + CELL_SPACING);
        assert_eq!(strip.width, b.frame.max_x() + CAPSULE_INSET);
        for cell in &strip.cells {
            assert_eq!(cell.frame.y + cell.frame.height / 2.0, CAPSULE_HEIGHT / 2.0);
        }
        assert_eq!(strip.cell_for(1), Some(b));
        assert_eq!(strip.cell_for(7), None);
    }

    #[test]
    fn long_names_truncate_then_strip_steps_down() {
        let long = "A very long layout name that never ends";
        let entries: Vec<_> = (0..6).map(|i| entry(i, long, &["A"], halves())).collect();
        let full = strip_layout(&entries, HudStyle::Layouts, 10_000.0, &FixedMeasure);
        let name = full.cells[0].name.as_ref().unwrap();
        assert_eq!(name.frame.width, NAME_MAX_WIDTH);
        assert!(name.truncated);

        let compact = strip_layout(&entries, HudStyle::Layouts, full.width - 1.0, &FixedMeasure);
        assert_eq!(compact.density, Density::Compact);
        assert_eq!(
            compact.cells[0].name.as_ref().unwrap().frame.width,
            NAME_COMPACT_MAX_WIDTH
        );

        let minimal = strip_layout(&entries, HudStyle::Layouts, 300.0, &FixedMeasure);
        assert_eq!(minimal.density, Density::Minimal);
        assert!(
            minimal
                .cells
                .iter()
                .all(|c| c.name.is_none() && c.keys.is_some())
        );
        assert!(minimal.width < compact.width && compact.width < full.width);
    }

    #[test]
    fn multi_screen_glyphs() {
        let tiles = vec![
            tile(2, 0.0, 0.0, 100.0, 100.0),
            tile(1, 0.0, 0.0, 100.0, 100.0),
            tile(2, 0.0, 0.0, 50.0, 50.0),
            tile(4, 0.0, 0.0, 50.0, 50.0),
            tile(3, 0.0, 0.0, 50.0, 50.0),
        ];
        assert_eq!(glyph_screens(&tiles), vec![1, 2, 3]);
        assert_eq!(glyph_screens(&[]), vec![1]);
        assert_eq!(glyph_group_width(1), 26.0);
        assert_eq!(glyph_group_width(3), 26.0 * 3.0 + 6.0);
        let strip = strip_layout(
            &[entry(0, "", &[], tiles)],
            HudStyle::Layouts,
            1000.0,
            &FixedMeasure,
        );
        let glyphs = &strip.cells[0].glyphs;
        assert_eq!(glyphs.len(), 3);
        assert_eq!(glyphs[1].1.x - glyphs[0].1.max_x(), GLYPH_GAP);
        assert!(strip.cells[0].name.is_none(), "empty name → no label");
    }

    #[test]
    fn mini_tiles_fill_the_glyph_with_hairline_gaps() {
        let glyph = Rect::new(10.0, 20.0, GLYPH_WIDTH, GLYPH_HEIGHT);
        let tiles = halves();
        let minis = mini_tiles(&tiles, 1, glyph);
        assert_eq!(minis.len(), 2);
        // inner box: (12, 22) 22 × 14 → halves of 11, inset by 0.5.
        assert_eq!(minis[0], Rect::new(12.5, 22.5, 10.0, 13.0));
        assert_eq!(minis[1], Rect::new(23.5, 22.5, 10.0, 13.0));
        assert_eq!(minis[1].x - minis[0].max_x(), TILE_GAP);
        assert!(mini_tiles(&tiles, 2, glyph).is_empty(), "other screen");
    }

    #[test]
    fn mini_tiles_clamp_and_keep_a_minimum_size() {
        let glyph = Rect::new(0.0, 0.0, GLYPH_WIDTH, GLYPH_HEIGHT);
        let tiles = vec![
            tile(1, 90.0, -20.0, 40.0, 30.0),
            tile(1, 10.0, 10.0, 0.5, 0.5),
        ];
        let minis = mini_tiles(&tiles, 1, glyph);
        let inner_max_x = GLYPH_WIDTH - GLYPH_INSET;
        assert!(minis[0].max_x() <= inner_max_x);
        assert!(minis[0].y >= GLYPH_INSET);
        assert_eq!(minis[1].width, TILE_MIN);
        assert_eq!(minis[1].height, TILE_MIN);
    }

    #[test]
    fn icons_cell_overlaps_and_overflows() {
        let apps = ["A", "B", "C", "D", "E", "F"];
        let entries = vec![entry(0, "Code", &apps, halves())];
        let strip = strip_layout(&entries, HudStyle::Icons, 1000.0, &FixedMeasure);
        let cell = &strip.cells[0];
        let (badge, label) = cell.keycap.as_ref().unwrap();
        // "⌥1" = 12 + 2 × 5 = 22 wide
        assert_eq!(*badge, Rect::new(16.0, 13.0, 22.0, 18.0));
        assert_eq!(label.frame.x, 21.0);
        assert_eq!(cell.icons.len(), MAX_ICONS);
        assert_eq!(cell.icons[0].1.x, badge.max_x() + KEYCAP_TO_ICONS);
        assert_eq!(cell.icons[1].1.x - cell.icons[0].1.x, ICON_STEP);
        assert_eq!(cell.icons[0].1.y, 13.0);
        assert_eq!(cell.overflow.as_ref().unwrap().text, "+2");
        assert!(cell.name.is_none());

        let compact = strip_layout(&entries, HudStyle::Icons, strip.width - 1.0, &FixedMeasure);
        assert_eq!(compact.cells[0].icons.len(), MAX_ICONS_COMPACT);
        assert_eq!(compact.cells[0].overflow.as_ref().unwrap().text, "+4");
    }

    #[test]
    fn icons_cell_without_apps_shows_the_glyph() {
        let mut unavailable = entry(0, "Work", &[], Vec::new());
        unavailable.available = false;
        let strip = strip_layout(&[unavailable], HudStyle::Icons, 1000.0, &FixedMeasure);
        let cell = &strip.cells[0];
        assert!(cell.icons.is_empty());
        assert_eq!(cell.glyphs.len(), 1);
        assert!(cell.keycap.is_some());
    }

    #[test]
    fn empty_config_shows_a_message() {
        let strip = strip_layout(&[], HudStyle::Layouts, 1000.0, &FixedMeasure);
        assert_eq!(strip.cells.len(), 1);
        assert_eq!(strip.cells[0].entry, None);
        assert_eq!(strip.cells[0].name.as_ref().unwrap().text, EMPTY_TEXT);
    }

    #[test]
    fn toast_sizing() {
        let t = toast_layout("Layout applied", None, 1000.0, &FixedMeasure);
        // 16 + 8 + 9 + 84 + 16
        assert_eq!(t.width, 133.0);
        assert_eq!(t.height, TOAST_HEIGHT);
        assert_eq!(t.dot, Rect::new(16.0, 16.0, 8.0, 8.0));
        assert_eq!(t.title.frame, Rect::new(33.0, 13.0, 84.0, 14.0));
        assert!(t.message.is_none());

        let t = toast_layout("Saved", Some("config.toml"), 1000.0, &FixedMeasure);
        let msg = t.message.as_ref().unwrap();
        assert_eq!(msg.frame.x, t.title.frame.max_x() + TITLE_TO_MESSAGE);
        assert_eq!(t.width, msg.frame.max_x() + TOAST_PAD_X);

        let blank = toast_layout("Saved", Some("  "), 1000.0, &FixedMeasure);
        assert!(blank.message.is_none());
    }

    #[test]
    fn long_toasts_shrink_message_first() {
        let title = "Accessibility required";
        let message = "x".repeat(200);
        let t = toast_layout(title, Some(&message), 1000.0, &FixedMeasure);
        assert_eq!(t.width, TOAST_MAX_WIDTH);
        assert!(!t.title.truncated);
        assert!(t.message.as_ref().unwrap().truncated);

        let narrow = toast_layout(&"y".repeat(100), Some(&message), 200.0, &FixedMeasure);
        assert!(narrow.width <= 200.0);
        assert!(narrow.title.truncated);
        assert_eq!(
            narrow.message.as_ref().unwrap().frame.width,
            TOAST_MIN_MESSAGE
        );
    }

    const VISIBLE: Rect = Rect::new(0.0, 80.0, 1440.0, 795.0);

    #[test]
    fn bottom_scene() {
        let s = scene(VISIBLE, HudPosition::Bottom, Some((300.0, 44.0)), None);
        assert_eq!(
            s.panel,
            Rect::new(0.0, 80.0 + 60.0 - 48.0, 1440.0, PANEL_HEIGHT)
        );
        let strip = s.strip.unwrap();
        assert_eq!(strip, Rect::new(570.0, 48.0, 300.0, 44.0));
        // capsule bottom is exactly 60 pt above the visible frame
        assert_eq!(s.panel.y + strip.y, VISIBLE.y + EDGE_INSET);
        assert_eq!(s.panel.x + strip.x + 150.0, 720.0, "centered");
    }

    #[test]
    fn top_scene() {
        let s = scene(VISIBLE, HudPosition::Top, Some((300.0, 44.0)), None);
        let strip = s.strip.unwrap();
        let capsule_top = s.panel.y + strip.max_y();
        assert_eq!(capsule_top, VISIBLE.max_y() - EDGE_INSET);
        assert_eq!(
            s.panel.max_y() - capsule_top,
            PANEL_PAD_Y,
            "shadow room above"
        );
    }

    #[test]
    fn toasts_take_the_slot_or_stack_away_from_the_edge() {
        let alone = scene(VISIBLE, HudPosition::Bottom, None, Some((120.0, 40.0)));
        assert_eq!(
            alone.toast.unwrap().y,
            48.0 + 2.0,
            "centered in the strip slot"
        );
        assert_eq!(alone.toast.unwrap().x, 660.0);

        let both = scene(
            VISIBLE,
            HudPosition::Bottom,
            Some((300.0, 44.0)),
            Some((120.0, 40.0)),
        );
        let (strip, toast) = (both.strip.unwrap(), both.toast.unwrap());
        assert_eq!(toast.y, strip.max_y() + STACK_GAP);
        assert_eq!(both.panel, alone.panel, "the panel never moves while up");
        assert!(toast.max_y() + PANEL_PAD_Y <= both.panel.height);

        let top = scene(
            VISIBLE,
            HudPosition::Top,
            Some((300.0, 44.0)),
            Some((120.0, 40.0)),
        );
        let (strip, toast) = (top.strip.unwrap(), top.toast.unwrap());
        assert_eq!(toast.max_y(), strip.y - STACK_GAP);
        assert!(toast.y >= PANEL_PAD_Y);
    }

    #[test]
    fn panel_spans_the_screen_with_shadow_room() {
        let offset = Rect::new(1440.0, 0.0, 2560.0, 1415.0);
        let s = scene(offset, HudPosition::Bottom, Some((500.0, 44.0)), None);
        assert_eq!((s.panel.x, s.panel.width), (1440.0, 2560.0));
        assert_eq!(s.strip.unwrap().x, 1030.0);
        assert_eq!(max_capsule_width(VISIBLE), 1440.0 - 2.0 * PANEL_PAD_X);
        let widest = scene(
            VISIBLE,
            HudPosition::Bottom,
            Some((max_capsule_width(VISIBLE), 44.0)),
            None,
        );
        assert_eq!(widest.strip.unwrap().x, PANEL_PAD_X);
    }

    #[test]
    fn picks_the_screen_under_the_mouse() {
        let frames = [
            Rect::new(0.0, 0.0, 1440.0, 900.0),
            Rect::new(1440.0, 0.0, 2560.0, 1440.0),
        ];
        assert_eq!(screen_under(&frames, (2000.0, 100.0)), 1);
        assert_eq!(screen_under(&frames, (10.0, 10.0)), 0);
        assert_eq!(screen_under(&frames, (-500.0, 10.0)), 0, "fallback");
    }

    #[test]
    fn flips_into_layer_coordinates() {
        let r = Rect::new(5.0, 5.0, 100.0, 34.0);
        assert_eq!(flip(r, 44.0), Rect::new(5.0, 5.0, 100.0, 34.0));
        assert_eq!(flip(Rect::new(0.0, 0.0, 10.0, 10.0), 44.0).y, 34.0);
    }
}
