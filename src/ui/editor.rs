//! The configurator's editing model, independent of any view: a draft copy
//! of the config, what is selected, and every edit the panes make. Pure so it
//! is unit-tested without a window.

use crate::config::{Config, DisplaySetup, Layout, LayoutVariant, StarterPreset, WindowRule};
use crate::hotkeys_parse;

/// The editor's snap grid, in percent.
pub const SNAP: f64 = 5.0;
/// Smallest tile edge, in percent.
pub const MIN_TILE: f64 = 5.0;

/// Rounds `value` to the nearest multiple of `step`.
pub fn snap(value: f64, step: f64) -> f64 {
    if step <= 0.0 {
        return value;
    }
    (value / step).round() * step
}

/// Rounds to two decimals (what the config file keeps readable).
pub fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// Keeps a tile inside its screen with at least [`MIN_TILE`] per side.
pub fn clamp_rule(rule: &mut WindowRule) {
    rule.width = rule.width.clamp(MIN_TILE, 100.0);
    rule.height = rule.height.clamp(MIN_TILE, 100.0);
    rule.x = rule.x.clamp(0.0, 100.0 - rule.width);
    rule.y = rule.y.clamp(0.0, 100.0 - rule.height);
    rule.screen = rule.screen.max(1);
}

/// The canonical form of a hotkey (`"Option + 1"` → `"alt+1"`), or `None`
/// when it does not parse.
pub fn normalize_hotkey(hotkey: &str) -> Option<String> {
    hotkeys_parse::parse_hotkey(hotkey).map(|h| h.to_config_string())
}

/// The other layout (index) already bound to `hotkey`, if any.
pub fn hotkey_conflict(config: &Config, hotkey: &str, except: Option<usize>) -> Option<usize> {
    let wanted = normalize_hotkey(hotkey)?;
    config.layouts.iter().enumerate().find_map(|(i, l)| {
        (Some(i) != except && normalize_hotkey(&l.hotkey).as_deref() == Some(wanted.as_str()))
            .then_some(i)
    })
}

/// The first free `alt+1` … `alt+9`, or empty when they are all taken.
pub fn next_free_hotkey(config: &Config) -> String {
    (1..=9)
        .map(|n| format!("alt+{n}"))
        .find(|h| hotkey_conflict(config, h, None).is_none())
        .unwrap_or_default()
}

/// One-click window placements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    LeftHalf,
    RightHalf,
    TopHalf,
    BottomHalf,
    Full,
    LeftThird,
    CenterThird,
    RightThird,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Placement {
    /// In the inspector's order: halves, full, thirds, quarters.
    pub const ALL: [Placement; 12] = [
        Placement::LeftHalf,
        Placement::RightHalf,
        Placement::TopHalf,
        Placement::BottomHalf,
        Placement::Full,
        Placement::LeftThird,
        Placement::CenterThird,
        Placement::RightThird,
        Placement::TopLeft,
        Placement::TopRight,
        Placement::BottomLeft,
        Placement::BottomRight,
    ];

    /// `(x, y, width, height)` in percent.
    pub fn rect(self) -> (f64, f64, f64, f64) {
        match self {
            Placement::LeftHalf => (0.0, 0.0, 50.0, 100.0),
            Placement::RightHalf => (50.0, 0.0, 50.0, 100.0),
            Placement::TopHalf => (0.0, 0.0, 100.0, 50.0),
            Placement::BottomHalf => (0.0, 50.0, 100.0, 50.0),
            Placement::Full => (0.0, 0.0, 100.0, 100.0),
            Placement::LeftThird => (0.0, 0.0, 33.33, 100.0),
            Placement::CenterThird => (33.33, 0.0, 33.34, 100.0),
            Placement::RightThird => (66.67, 0.0, 33.33, 100.0),
            Placement::TopLeft => (0.0, 0.0, 50.0, 50.0),
            Placement::TopRight => (50.0, 0.0, 50.0, 50.0),
            Placement::BottomLeft => (0.0, 50.0, 50.0, 50.0),
            Placement::BottomRight => (50.0, 50.0, 50.0, 50.0),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Placement::LeftHalf => "Left Half",
            Placement::RightHalf => "Right Half",
            Placement::TopHalf => "Top Half",
            Placement::BottomHalf => "Bottom Half",
            Placement::Full => "Full Screen",
            Placement::LeftThird => "Left Third",
            Placement::CenterThird => "Center Third",
            Placement::RightThird => "Right Third",
            Placement::TopLeft => "Top Left Quarter",
            Placement::TopRight => "Top Right Quarter",
            Placement::BottomLeft => "Bottom Left Quarter",
            Placement::BottomRight => "Bottom Right Quarter",
        }
    }
}

/// Percent as the config keeps it (`50`, `33.33`).
fn percent(v: f64) -> String {
    let r = round2(v);
    if r.fract() == 0.0 {
        format!("{}", r as i64)
    } else {
        format!("{r}")
    }
}

/// A tile's size: `50×100%`.
pub fn size_label(rule: &WindowRule) -> String {
    format!("{}×{}%", percent(rule.width), percent(rule.height))
}

/// A geometry badge: `0, 0 · 50×100%`.
pub fn geometry_label(rule: &WindowRule) -> String {
    format!(
        "{}, {} · {}",
        percent(rule.x),
        percent(rule.y),
        size_label(rule)
    )
}

/// The draft config being edited, the saved config it started from, and
/// the selection.
#[derive(Debug, Clone, PartialEq)]
pub struct Editor {
    pub saved: Config,
    pub draft: Config,
    pub layout: usize,
    pub variant: usize,
    pub window: Option<usize>,
}

impl Editor {
    pub fn new(config: Config, setup: &DisplaySetup) -> Self {
        let mut editor = Self {
            saved: config.clone(),
            draft: config,
            layout: 0,
            variant: 0,
            window: None,
        };
        editor.select_layout(0, setup);
        editor
    }

    /// The draft differs from what is on disk.
    pub fn is_dirty(&self) -> bool {
        self.draft != self.saved
    }

    /// A new config arrived from disk (saved, reloaded). Unsaved edits are
    /// kept; otherwise the draft follows the file.
    pub fn rebase(&mut self, saved: Config, setup: &DisplaySetup) {
        let was_dirty = self.is_dirty();
        let follows = !was_dirty || self.draft == saved;
        self.saved = saved;
        if follows {
            self.draft = self.saved.clone();
        }
        self.clamp_selection(setup);
    }

    /// Drops every unsaved edit.
    pub fn discard(&mut self, setup: &DisplaySetup) {
        self.draft = self.saved.clone();
        self.clamp_selection(setup);
    }

    fn clamp_selection(&mut self, setup: &DisplaySetup) {
        if self.layout >= self.draft.layouts.len() {
            self.layout = self.draft.layouts.len().saturating_sub(1);
            self.variant = self
                .current_layout()
                .and_then(|l| l.matching_variant_index(setup))
                .unwrap_or(0);
            self.window = None;
        }
        let variants = self.current_layout().map_or(0, |l| l.variants.len());
        if self.variant >= variants {
            self.variant = variants.saturating_sub(1);
            self.window = None;
        }
        let windows = self.current_variant().map_or(0, |v| v.windows.len());
        if self.window.is_some_and(|w| w >= windows) {
            self.window = None;
        }
    }

    // MARK: Selection

    pub fn current_layout(&self) -> Option<&Layout> {
        self.draft.layouts.get(self.layout)
    }

    pub fn current_variant(&self) -> Option<&LayoutVariant> {
        self.current_layout()?.variants.get(self.variant)
    }

    pub fn current_window(&self) -> Option<&WindowRule> {
        self.current_variant()?.windows.get(self.window?)
    }

    fn layout_mut(&mut self) -> Option<&mut Layout> {
        self.draft.layouts.get_mut(self.layout)
    }

    fn variant_mut(&mut self) -> Option<&mut LayoutVariant> {
        let variant = self.variant;
        self.layout_mut()?.variants.get_mut(variant)
    }

    /// Selects layout `index` on the variant for `setup` (else its first).
    pub fn select_layout(&mut self, index: usize, setup: &DisplaySetup) {
        self.layout = index.min(self.draft.layouts.len().saturating_sub(1));
        self.variant = self
            .current_layout()
            .and_then(|l| l.matching_variant_index(setup))
            .unwrap_or(0);
        self.window = None;
    }

    pub fn select_variant(&mut self, index: usize) {
        let count = self.current_layout().map_or(0, |l| l.variants.len());
        if index < count {
            self.variant = index;
            self.window = None;
        }
    }

    pub fn select_window(&mut self, index: Option<usize>) {
        let count = self.current_variant().map_or(0, |v| v.windows.len());
        self.window = index.filter(|&i| i < count);
    }

    /// Whether the selected layout has a variant dedicated to exactly
    /// `setup` (an "All displays" fallback does not count).
    pub fn has_variant_for(&self, setup: &DisplaySetup) -> bool {
        self.current_layout()
            .is_some_and(|l| l.exact_variant_index(setup).is_some())
    }

    /// Whether the selected layout has an "All displays" variant.
    pub fn has_all_displays_variant(&self) -> bool {
        self.current_layout()
            .is_some_and(|l| l.any_variant_index().is_some())
    }

    // MARK: Layouts

    /// Adds `Layout N` (next free `alt+N`) with an empty variant for `setup`.
    pub fn add_layout(&mut self, setup: &DisplaySetup) -> usize {
        let mut n = self.draft.layouts.len() + 1;
        while self
            .draft
            .layouts
            .iter()
            .any(|l| l.name == format!("Layout {n}"))
        {
            n += 1;
        }
        let hotkey = next_free_hotkey(&self.draft);
        self.draft.layouts.push(Layout {
            name: format!("Layout {n}"),
            hotkey,
            variants: vec![LayoutVariant {
                name: setup.short_name(),
                display_setup: setup.clone(),
                windows: Vec::new(),
            }],
        });
        let index = self.draft.layouts.len() - 1;
        self.select_layout(index, setup);
        index
    }

    pub fn delete_layout(&mut self, index: usize, setup: &DisplaySetup) {
        if index >= self.draft.layouts.len() {
            return;
        }
        self.draft.layouts.remove(index);
        let next = if self.layout > index {
            self.layout - 1
        } else {
            self.layout
        };
        self.select_layout(next, setup);
    }

    pub fn rename_layout(&mut self, name: &str) {
        if let Some(layout) = self.layout_mut() {
            layout.name = name.to_string();
        }
    }

    /// Binds `hotkey` (normalized) to layout `index`. Rejects a hotkey that
    /// does not parse or that another layout uses (`Err` names it).
    pub fn set_hotkey(&mut self, index: usize, hotkey: &str) -> Result<String, HotkeyError> {
        let normalized = normalize_hotkey(hotkey).ok_or(HotkeyError::Invalid)?;
        if let Some(other) = hotkey_conflict(&self.draft, &normalized, Some(index)) {
            return Err(HotkeyError::Duplicate {
                layout: other,
                name: self.draft.layouts[other].name.clone(),
            });
        }
        let layout = self
            .draft
            .layouts
            .get_mut(index)
            .ok_or(HotkeyError::Invalid)?;
        layout.hotkey = normalized.clone();
        Ok(normalized)
    }

    pub fn clear_hotkey(&mut self, index: usize) {
        if let Some(layout) = self.draft.layouts.get_mut(index) {
            layout.hotkey.clear();
        }
    }

    // MARK: Variants

    pub fn rename_variant(&mut self, name: &str) {
        if let Some(variant) = self.variant_mut() {
            variant.name = name.to_string();
        }
    }

    /// Adds an empty variant of the selected layout for `setup`.
    pub fn add_variant_for(&mut self, setup: &DisplaySetup) {
        self.push_variant(setup, Vec::new());
    }

    /// Copies the selected variant's windows into a new variant for
    /// `setup` (screens past its display count go to its last screen; an
    /// "All displays" copy keeps them, the engine falls back to the main
    /// screen when one is missing).
    pub fn copy_variant_to(&mut self, setup: &DisplaySetup) {
        let windows = self.current_windows_for(setup);
        self.push_variant(setup, windows);
    }

    fn current_windows_for(&self, setup: &DisplaySetup) -> Vec<WindowRule> {
        let screens = setup.display_count().max(1) as u32;
        self.current_variant()
            .map(|v| {
                v.windows
                    .iter()
                    .cloned()
                    .map(|mut w| {
                        if !setup.is_any() {
                            w.screen = w.screen.clamp(1, screens);
                        }
                        w
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Adds an "All displays" variant to the selected layout (with the
    /// selected variant's windows when `copy_current`), or selects the one
    /// it already has.
    pub fn add_all_displays_variant(&mut self, copy_current: bool) {
        let any = DisplaySetup::any();
        if let Some(index) = self.current_layout().and_then(|l| l.any_variant_index()) {
            self.select_variant(index);
            return;
        }
        let windows = if copy_current {
            self.current_windows_for(&any)
        } else {
            Vec::new()
        };
        self.push_variant(&any, windows);
    }

    /// Flips the selected variant between its own display setup and
    /// "All displays", never creating a second variant for either:
    ///
    /// * a specific variant becomes "All displays" (or, when the layout
    ///   already has one, that one is selected);
    /// * an "All displays" variant is bound to `current_setup` (or, when
    ///   the layout already has a variant for it, that one is selected).
    ///
    /// A default name (the setup's short name) follows the change.
    pub fn toggle_current_variant_all_displays(&mut self, current_setup: &DisplaySetup) {
        let Some(variant) = self.current_variant() else {
            return;
        };
        if !variant.display_setup.is_any() {
            if let Some(index) = self.current_layout().and_then(|l| l.any_variant_index()) {
                self.select_variant(index);
                return;
            }
            let old_name = variant.display_setup.short_name();
            if let Some(variant) = self.variant_mut() {
                if variant.name == old_name || variant.name.is_empty() {
                    variant.name = DisplaySetup::ANY_NAME.to_string();
                }
                variant.display_setup = DisplaySetup::any();
            }
        } else {
            if let Some(index) = self
                .current_layout()
                .and_then(|l| l.exact_variant_index(current_setup))
            {
                self.select_variant(index);
                return;
            }
            let screens = current_setup.display_count().max(1) as u32;
            if let Some(variant) = self.variant_mut() {
                if variant.name == DisplaySetup::ANY_NAME || variant.name.is_empty() {
                    variant.name = current_setup.short_name();
                }
                variant.display_setup = current_setup.clone();
                for window in &mut variant.windows {
                    window.screen = window.screen.clamp(1, screens);
                }
            }
        }
    }

    fn push_variant(&mut self, setup: &DisplaySetup, windows: Vec<WindowRule>) {
        if self.has_variant_for(setup) {
            return;
        }
        let Some(layout) = self.layout_mut() else {
            return;
        };
        layout.variants.push(LayoutVariant {
            name: setup.short_name(),
            display_setup: setup.clone(),
            windows,
        });
        self.variant = layout.variants.len() - 1;
        self.window = None;
    }

    pub fn delete_variant(&mut self, index: usize) {
        let Some(layout) = self.layout_mut() else {
            return;
        };
        if index < layout.variants.len() && layout.variants.len() > 1 {
            layout.variants.remove(index);
            let count = layout.variants.len();
            self.variant = self.variant.min(count - 1);
            self.window = None;
        }
    }

    // MARK: Windows

    /// Adds a window for `app` (the right half, or the full screen when the
    /// variant is empty) and selects it.
    pub fn add_window(&mut self, app: &str) -> Option<usize> {
        let variant = self.variant_mut()?;
        let (x, y, w, h) = if variant.windows.is_empty() {
            Placement::Full.rect()
        } else {
            Placement::RightHalf.rect()
        };
        variant.windows.push(WindowRule::new(app, x, y, w, h));
        let index = variant.windows.len() - 1;
        self.window = Some(index);
        Some(index)
    }

    /// Replaces the selected variant's windows with `preset`'s tiles,
    /// filled with `apps` (then common ones). Returns how many it placed.
    pub fn fill_with_preset(&mut self, preset: StarterPreset, apps: &[String]) -> usize {
        let Some(variant) = self.variant_mut() else {
            return 0;
        };
        variant.windows = preset.windows(apps);
        let count = variant.windows.len();
        self.window = None;
        count
    }

    pub fn delete_window(&mut self) {
        let Some(index) = self.window else {
            return;
        };
        if let Some(variant) = self.variant_mut()
            && index < variant.windows.len()
        {
            variant.windows.remove(index);
        }
        self.window = None;
    }

    /// Edits the selected window, keeping it inside its screen.
    pub fn update_window(&mut self, f: impl FnOnce(&mut WindowRule)) {
        let Some(index) = self.window else {
            return;
        };
        if let Some(rule) = self
            .variant_mut()
            .and_then(|variant| variant.windows.get_mut(index))
        {
            f(rule);
            clamp_rule(rule);
        }
    }

    /// Edits window `index` of the selected variant (canvas drags).
    pub fn set_window(&mut self, index: usize, rule: WindowRule) {
        if let Some(slot) = self
            .variant_mut()
            .and_then(|variant| variant.windows.get_mut(index))
        {
            *slot = rule;
            clamp_rule(slot);
        }
    }

    pub fn place_window(&mut self, placement: Placement) {
        let (x, y, w, h) = placement.rect();
        self.update_window(|rule| {
            rule.x = x;
            rule.y = y;
            rule.width = w;
            rule.height = h;
        });
    }

    // MARK: Settings

    pub fn update_settings(&mut self, f: impl FnOnce(&mut Config)) {
        f(&mut self.draft);
    }
}

/// Why a hotkey was not taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyError {
    Invalid,
    Duplicate { layout: usize, name: String },
}

impl HotkeyError {
    pub fn message(&self, hotkey: &str) -> String {
        let shown = hotkeys_parse::format_display(hotkey);
        match self {
            HotkeyError::Invalid => {
                format!("{shown} is not a supported shortcut. Use a modifier plus a key.")
            }
            HotkeyError::Duplicate { name, .. } => {
                let name = if name.is_empty() {
                    "another layout"
                } else {
                    name
                };
                format!("{shown} is already used by “{name}”.")
            }
        }
    }
}

// MARK: - Onboarding

/// The steps of the setup tour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TourStep {
    Welcome,
    Access,
    FirstLayout,
    Done,
}

impl TourStep {
    pub const ALL: [TourStep; 4] = [
        TourStep::Welcome,
        TourStep::Access,
        TourStep::FirstLayout,
        TourStep::Done,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&s| s == self).unwrap_or(0)
    }

    pub fn next(self) -> Option<TourStep> {
        Self::ALL.get(self.index() + 1).copied()
    }

    pub fn previous(self) -> Option<TourStep> {
        self.index().checked_sub(1).map(|i| Self::ALL[i])
    }
}

/// The setup tour's state.
#[derive(Debug, Clone, PartialEq)]
pub struct Tour {
    pub step: TourStep,
    /// The starter layout to write; `None` keeps the layouts already there.
    pub preset: Option<StarterPreset>,
    /// The preset shown in the welcome showcase.
    pub showcase: usize,
    /// A starter config was requested from this tour.
    pub wrote_starter: bool,
}

impl Tour {
    /// A tour that never offers to overwrite existing layouts by default.
    pub fn new(has_layouts: bool) -> Self {
        Self {
            step: TourStep::Welcome,
            preset: (!has_layouts).then_some(StarterPreset::SplitHalf),
            showcase: 0,
            wrote_starter: false,
        }
    }

    /// Moves on. Leaving the first-layout step returns the preset to write
    /// (once); the last step returns `Finished`.
    pub fn advance(&mut self) -> TourAdvance {
        match self.step {
            TourStep::FirstLayout => {
                self.step = TourStep::Done;
                match self.preset {
                    Some(preset) if !self.wrote_starter => {
                        self.wrote_starter = true;
                        TourAdvance::WriteStarter(preset)
                    }
                    _ => TourAdvance::Moved,
                }
            }
            step => match step.next() {
                Some(next) => {
                    self.step = next;
                    TourAdvance::Moved
                }
                None => TourAdvance::Finished,
            },
        }
    }

    pub fn back(&mut self) {
        if let Some(previous) = self.step.previous() {
            self.step = previous;
        }
    }
}

/// What [`Tour::advance`] asks the caller to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TourAdvance {
    Moved,
    WriteStarter(StarterPreset),
    Finished,
}

/// The app names a starter preset fills its tiles with: running apps
/// (visible ones first), never Vitrail itself.
pub fn starter_apps(apps: &[crate::state::RunningAppInfo]) -> Vec<String> {
    let mut sorted: Vec<&crate::state::RunningAppInfo> = apps
        .iter()
        .filter(|a| !a.name.trim().is_empty() && !a.name.eq_ignore_ascii_case("vitrail"))
        .collect();
    sorted.sort_by_key(|a| (a.is_hidden, !a.is_active));
    let mut names: Vec<String> = Vec::new();
    for app in sorted {
        if !names.contains(&app.name) {
            names.push(app.name.clone());
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::{EXAMPLE, desk_setup, macbook_setup};
    use crate::state::RunningAppInfo;

    fn editor() -> Editor {
        Editor::new(Config::parse(EXAMPLE, &macbook_setup()), &macbook_setup())
    }

    #[test]
    fn snapping_rounds_to_the_grid() {
        assert_eq!(snap(12.4, SNAP), 10.0);
        assert_eq!(snap(12.6, SNAP), 15.0);
        assert_eq!(snap(-2.0, SNAP), -0.0);
        assert_eq!(snap(33.0, 0.0), 33.0);
        assert_eq!(round2(33.333), 33.33);
    }

    #[test]
    fn clamping_keeps_tiles_on_screen() {
        let mut rule = WindowRule::new("A", 90.0, -5.0, 30.0, 2.0);
        clamp_rule(&mut rule);
        assert_eq!(
            (rule.x, rule.y, rule.width, rule.height),
            (70.0, 0.0, 30.0, 5.0)
        );
        let mut huge = WindowRule::new("B", 0.0, 0.0, 400.0, 100.0);
        huge.screen = 0;
        clamp_rule(&mut huge);
        assert_eq!((huge.width, huge.screen), (100.0, 1));
    }

    #[test]
    fn selects_the_variant_of_the_current_setup() {
        let e = Editor::new(Config::parse(EXAMPLE, &macbook_setup()), &desk_setup());
        assert_eq!(e.current_variant().unwrap().name, "Desk");
        let e = editor();
        assert_eq!(e.current_variant().unwrap().name, "MacBook");
    }

    #[test]
    fn dirty_tracking_follows_edits_and_saves() {
        let mut e = editor();
        assert!(!e.is_dirty());
        e.rename_layout("home");
        assert!(e.is_dirty());
        // A save round-trips: the saved config now equals the draft.
        let saved = e.draft.clone();
        e.rebase(saved, &macbook_setup());
        assert!(!e.is_dirty());
        e.update_settings(|c| c.hide_others = false);
        assert!(e.is_dirty());
        e.discard(&macbook_setup());
        assert!(!e.is_dirty());
        assert!(e.draft.hide_others);
    }

    #[test]
    fn external_reload_keeps_unsaved_edits() {
        let mut e = editor();
        e.rename_layout("draft name");
        let mut on_disk = e.saved.clone();
        on_disk.hide_others = false;
        e.rebase(on_disk.clone(), &macbook_setup());
        assert_eq!(e.saved, on_disk);
        assert_eq!(e.draft.layouts[0].name, "draft name");
        // Without edits the draft follows the file.
        let mut clean = editor();
        clean.rebase(on_disk.clone(), &macbook_setup());
        assert_eq!(clean.draft, on_disk);
    }

    #[test]
    fn layout_crud() {
        let mut e = editor();
        let index = e.add_layout(&macbook_setup());
        assert_eq!(index, 2);
        let added = e.current_layout().unwrap();
        assert_eq!(added.name, "Layout 3");
        assert_eq!(added.hotkey, "alt+3", "alt+1 and alt+2 are taken");
        assert_eq!(added.variants[0].name, "MacBook");
        assert!(e.has_variant_for(&macbook_setup()));

        e.select_layout(0, &macbook_setup());
        e.delete_layout(0, &macbook_setup());
        assert_eq!(e.draft.layouts.len(), 2);
        assert_eq!(e.current_layout().unwrap().name, "work");
        e.delete_layout(1, &macbook_setup());
        e.delete_layout(0, &macbook_setup());
        assert!(e.current_layout().is_none());
        e.delete_layout(5, &macbook_setup());
        assert!(e.draft.layouts.is_empty());
    }

    #[test]
    fn window_crud_and_placement() {
        let mut e = editor();
        assert_eq!(e.current_variant().unwrap().windows.len(), 2);
        let i = e.add_window("Notes").unwrap();
        assert_eq!(i, 2);
        assert_eq!(e.current_window().unwrap().app, "Notes");
        e.place_window(Placement::BottomRight);
        let w = e.current_window().unwrap();
        assert_eq!((w.x, w.y, w.width, w.height), (50.0, 50.0, 50.0, 50.0));
        e.update_window(|w| w.width = 80.0);
        let w = e.current_window().unwrap();
        assert_eq!((w.x, w.width), (20.0, 80.0), "kept on screen");
        e.delete_window();
        assert_eq!(e.current_variant().unwrap().windows.len(), 2);
        assert!(e.window.is_none());
        e.select_window(Some(9));
        assert!(e.window.is_none());
    }

    #[test]
    fn presets_fill_an_empty_variant() {
        let mut e = editor();
        e.add_layout(&macbook_setup());
        assert!(e.current_variant().unwrap().windows.is_empty());
        let apps = vec!["Zed".to_string(), "Zed".to_string(), " ".to_string()];
        assert_eq!(e.fill_with_preset(StarterPreset::ThreeColumns, &apps), 3);
        let w = &e.current_variant().unwrap().windows;
        assert_eq!(w[0], WindowRule::new("Zed", 0.0, 0.0, 33.33, 100.0));
        assert_eq!(w[1].app, "Safari", "then the fallback apps");
        assert_eq!((w[2].x, w[2].width), (66.67, 33.33));
        assert_eq!(e.fill_with_preset(StarterPreset::Focus4060, &[]), 2);
        let w = &e.current_variant().unwrap().windows;
        assert_eq!((w[0].width, w[1].x, w[1].width), (40.0, 40.0, 60.0));
        assert!(e.window.is_none());
        assert!(e.is_dirty());
    }

    #[test]
    fn every_placement_is_on_screen_and_labelled() {
        for p in Placement::ALL {
            let (x, y, w, h) = p.rect();
            assert!(
                x >= 0.0 && y >= 0.0 && x + w <= 100.01 && y + h <= 100.01,
                "{p:?}"
            );
            assert!(!p.label().is_empty());
        }
        assert_eq!(Placement::TopHalf.rect(), (0.0, 0.0, 100.0, 50.0));
        assert_eq!(Placement::BottomHalf.rect(), (0.0, 50.0, 100.0, 50.0));
        let rule = WindowRule::new("A", 33.33, 0.0, 33.34, 100.0);
        assert_eq!(size_label(&rule), "33.34×100%");
    }

    #[test]
    fn variants_for_the_current_setup() {
        let mut e = editor();
        e.select_layout(1, &desk_setup());
        assert!(!e.has_variant_for(&desk_setup()));
        e.copy_variant_to(&desk_setup());
        assert!(e.has_variant_for(&desk_setup()));
        let v = e.current_variant().unwrap();
        assert_eq!(v.name, "Studio Display XDR + 1");
        assert_eq!(v.windows.len(), 2);
        // Adding again does nothing.
        e.add_variant_for(&desk_setup());
        assert_eq!(e.current_layout().unwrap().variants.len(), 2);
        e.rename_variant("Desk");
        assert_eq!(e.current_variant().unwrap().name, "Desk");
        e.delete_variant(1);
        assert_eq!(e.current_layout().unwrap().variants.len(), 1);
        e.delete_variant(0);
        assert_eq!(
            e.current_layout().unwrap().variants.len(),
            1,
            "the last variant stays"
        );
    }

    #[test]
    fn select_layout_falls_back_to_all_displays() {
        use crate::config::tests::ALL_DISPLAYS;
        let config = Config::parse(ALL_DISPLAYS, &macbook_setup());
        let e = Editor::new(config.clone(), &desk_setup());
        assert_eq!(e.current_variant().unwrap().name, "Desk");
        let mut e = Editor::new(config, &macbook_setup());
        assert_eq!(e.current_variant().unwrap().name, "All displays");
        assert!(e.has_all_displays_variant());
        assert!(
            !e.has_variant_for(&macbook_setup()),
            "fallback is not exact"
        );
        // An override for the laptop can still be added next to the fallback.
        e.copy_variant_to(&macbook_setup());
        let layout = e.current_layout().unwrap();
        assert_eq!(layout.variants.len(), 3);
        assert_eq!(layout.matching_variant_index(&macbook_setup()), Some(2));
        assert_eq!(e.current_variant().unwrap().name, "MacBook");
    }

    #[test]
    fn toggling_all_displays_flips_the_setup_and_default_name() {
        let mut e = editor();
        assert_eq!(e.current_variant().unwrap().name, "MacBook");
        e.toggle_current_variant_all_displays(&macbook_setup());
        let v = e.current_variant().unwrap();
        assert!(v.display_setup.is_any());
        assert_eq!(v.name, "All displays");
        assert_eq!(e.current_layout().unwrap().variants.len(), 2);
        // Unplugged from the desk, the fallback now applies there too.
        assert_eq!(
            e.current_layout()
                .unwrap()
                .matching_variant(&macbook_setup())
                .unwrap()
                .name,
            "All displays"
        );

        e.toggle_current_variant_all_displays(&macbook_setup());
        let v = e.current_variant().unwrap();
        assert_eq!(v.display_setup, macbook_setup());
        assert_eq!(v.name, "MacBook");

        // A custom name survives both ways.
        e.rename_variant("Laptop");
        e.toggle_current_variant_all_displays(&macbook_setup());
        assert_eq!(e.current_variant().unwrap().name, "Laptop");
        let studio = DisplaySetup::new(vec![desk_setup().displays[0].clone()]);
        e.toggle_current_variant_all_displays(&studio);
        let v = e.current_variant().unwrap();
        assert_eq!(v.name, "Laptop");
        assert_eq!(v.display_setup, studio);
    }

    #[test]
    fn toggling_never_duplicates_all_displays_or_setup_variants() {
        let mut e = editor();
        // "perso": MacBook (selected) + Desk. MacBook → All displays.
        e.toggle_current_variant_all_displays(&macbook_setup());
        let any = e.variant;
        // From Desk, toggling selects the existing fallback instead.
        let desk = e
            .current_layout()
            .unwrap()
            .exact_variant_index(&desk_setup())
            .unwrap();
        e.select_variant(desk);
        e.toggle_current_variant_all_displays(&desk_setup());
        assert_eq!(e.variant, any);
        let count = |e: &Editor| {
            e.current_layout()
                .unwrap()
                .variants
                .iter()
                .filter(|v| v.display_setup.is_any())
                .count()
        };
        assert_eq!(count(&e), 1);
        // Back on All displays at the desk: Desk exists, so it is selected.
        e.toggle_current_variant_all_displays(&desk_setup());
        assert_eq!(e.variant, desk);
        assert_eq!(count(&e), 1);
        // add_all_displays_variant selects the existing one too.
        e.add_all_displays_variant(true);
        assert_eq!(e.variant, any);
        assert_eq!(count(&e), 1);
        assert_eq!(e.current_layout().unwrap().variants.len(), 2);
    }

    #[test]
    fn adding_an_all_displays_variant_copies_or_starts_empty() {
        let mut e = editor();
        e.select_layout(0, &desk_setup());
        assert_eq!(e.current_variant().unwrap().name, "Desk");
        let windows = e.current_variant().unwrap().windows.clone();
        e.add_all_displays_variant(true);
        let v = e.current_variant().unwrap();
        assert!(v.display_setup.is_any());
        assert_eq!(v.name, "All displays");
        assert_eq!(v.windows, windows, "screens are kept as captured");
        assert_eq!(e.current_layout().unwrap().variants.len(), 3);

        let mut e = editor();
        e.select_layout(1, &macbook_setup());
        e.add_all_displays_variant(false);
        assert!(e.current_variant().unwrap().windows.is_empty());
        assert!(e.has_all_displays_variant());
    }

    #[test]
    fn duplicate_hotkeys_are_rejected() {
        let mut e = editor();
        assert_eq!(
            e.set_hotkey(1, "option+1"),
            Err(HotkeyError::Duplicate {
                layout: 0,
                name: "perso".into()
            })
        );
        assert_eq!(e.set_hotkey(1, "nonsense"), Err(HotkeyError::Invalid));
        assert_eq!(e.set_hotkey(1, "Cmd + Shift + K"), Ok("shift+cmd+k".into()));
        assert_eq!(e.draft.layouts[1].hotkey, "shift+cmd+k");
        // Re-binding a layout's own hotkey is fine.
        assert!(e.set_hotkey(0, "alt+1").is_ok());
        assert_eq!(hotkey_conflict(&e.draft, "alt+1", None), Some(0));
        assert_eq!(hotkey_conflict(&e.draft, "alt+1", Some(0)), None);
        let msg = HotkeyError::Duplicate {
            layout: 0,
            name: "perso".into(),
        }
        .message("alt+1");
        assert_eq!(msg, "⌥1 is already used by “perso”.");
    }

    #[test]
    fn next_free_hotkey_skips_used_ones() {
        let mut config = Config::default();
        assert_eq!(next_free_hotkey(&config), "alt+1");
        config = Config::parse(EXAMPLE, &macbook_setup());
        assert_eq!(next_free_hotkey(&config), "alt+3");
    }

    #[test]
    fn geometry_badges() {
        let rule = WindowRule::new("A", 0.0, 0.0, 50.0, 100.0);
        assert_eq!(geometry_label(&rule), "0, 0 · 50×100%");
        let third = WindowRule::new("A", 33.33, 0.0, 33.34, 100.0);
        assert_eq!(geometry_label(&third), "33.33, 0 · 33.34×100%");
    }

    #[test]
    fn tour_steps_and_starter_write() {
        let mut tour = Tour::new(false);
        assert_eq!(tour.step, TourStep::Welcome);
        tour.back();
        assert_eq!(tour.step, TourStep::Welcome);
        assert_eq!(tour.advance(), TourAdvance::Moved);
        assert_eq!(tour.step, TourStep::Access);
        assert_eq!(tour.advance(), TourAdvance::Moved);
        assert_eq!(tour.step, TourStep::FirstLayout);
        assert_eq!(
            tour.advance(),
            TourAdvance::WriteStarter(StarterPreset::SplitHalf)
        );
        assert_eq!(tour.step, TourStep::Done);
        tour.back();
        assert_eq!(
            tour.advance(),
            TourAdvance::Moved,
            "the starter is written once"
        );
        assert_eq!(tour.advance(), TourAdvance::Finished);
        assert_eq!(TourStep::Done.next(), None);
        assert_eq!(TourStep::Access.previous(), Some(TourStep::Welcome));
    }

    #[test]
    fn replaying_the_tour_keeps_existing_layouts() {
        let mut tour = Tour::new(true);
        assert_eq!(tour.preset, None);
        tour.step = TourStep::FirstLayout;
        assert_eq!(tour.advance(), TourAdvance::Moved);
    }

    #[test]
    fn starter_apps_prefer_visible_apps() {
        let app = |name: &str, active: bool, hidden: bool| RunningAppInfo {
            name: name.into(),
            bundle_id: None,
            bundle_path: None,
            pid: 1,
            is_active: active,
            is_hidden: hidden,
        };
        let apps = vec![
            app("Hidden", false, true),
            app("Vitrail", true, false),
            app("Safari", false, false),
            app("Slack", true, false),
            app("Safari", false, false),
        ];
        assert_eq!(starter_apps(&apps), vec!["Slack", "Safari", "Hidden"]);
    }
}
