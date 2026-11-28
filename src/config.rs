//! Vitrail's configuration model and its TOML parser.
//!
//! The file lives at `~/.config/vitrail/config.toml`. The parser is a small,
//! forgiving line-based reader for exactly the subset Vitrail writes (and
//! every file earlier versions wrote), so a hand-edited typo never prevents
//! the app from starting: unknown keys are ignored and problems are reported
//! as warnings instead of errors.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::geometry::Rect;
use crate::serializer;

// MARK: - Models

/// Where one app's window goes, in percentages of the screen's usable area.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowRule {
    /// App name as shown in the Dock / menu bar (localized names also match).
    pub app: String,
    /// Optional window-title filter (substring match).
    pub title: Option<String>,
    /// 1 = first screen (left-most), 2 = second, … (see `macos::screens`).
    pub screen: u32,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl WindowRule {
    /// A rule on screen 1 with no title filter.
    pub fn new(app: impl Into<String>, x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            app: app.into(),
            title: None,
            screen: 1,
            x,
            y,
            width,
            height,
        }
    }

    /// The tile as a percentage `Rect`.
    pub fn percent_rect(&self) -> Rect {
        Rect::new(self.x, self.y, self.width, self.height)
    }
}

/// One physical display, as captured in a display setup signature.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DisplayDescriptor {
    pub name: String,
    pub is_builtin: bool,
    pub is_primary: bool,
    pub scale: f64,
    /// Global display bounds (CoreGraphics, top-left origin).
    pub frame: Rect,
}

impl DisplayDescriptor {
    /// `name=…;kind=builtin|external;primary=1|0;scale=…;frame=x,y,w,h`
    pub fn encoded(&self) -> String {
        [
            format!("name={}", escape(&self.name)),
            format!(
                "kind={}",
                if self.is_builtin {
                    "builtin"
                } else {
                    "external"
                }
            ),
            format!("primary={}", if self.is_primary { "1" } else { "0" }),
            format!("scale={}", format_number(self.scale)),
            format!(
                "frame={},{},{},{}",
                format_number(self.frame.x),
                format_number(self.frame.y),
                format_number(self.frame.width),
                format_number(self.frame.height)
            ),
        ]
        .join(";")
    }

    /// Parses [`encoded`](Self::encoded). Unknown fields are ignored; any
    /// missing required field makes the whole descriptor invalid.
    pub fn decode(value: &str) -> Option<Self> {
        let mut name = None;
        let mut kind = None;
        let mut primary = None;
        let mut scale = None;
        let mut frame = None;
        for part in value.split(';') {
            let Some((key, raw)) = part.split_once('=') else {
                continue;
            };
            let value = unescape(raw);
            match key {
                "name" => name = Some(value),
                "kind" => kind = Some(value),
                "primary" => primary = Some(value),
                "scale" => scale = Some(value),
                "frame" => frame = Some(value),
                _ => {}
            }
        }

        let scale: f64 = scale?.parse().ok()?;
        let parts: Vec<f64> = frame?
            .split(',')
            .filter(|p| !p.is_empty())
            .filter_map(|p| p.parse().ok())
            .collect();
        let [x, y, width, height] = parts[..] else {
            return None;
        };

        Some(Self {
            name: name?,
            is_builtin: kind? == "builtin",
            is_primary: primary? == "1",
            scale,
            frame: Rect::new(x, y, width, height),
        })
    }
}

/// Escapes the separators used by display signatures (`%`, `|`, `;`, `=`).
pub fn escape(value: &str) -> String {
    value
        .replace('%', "%25")
        .replace('|', "%7C")
        .replace(';', "%3B")
        .replace('=', "%3D")
}

/// Reverses [`escape`].
pub fn unescape(value: &str) -> String {
    value
        .replace("%3D", "=")
        .replace("%3B", ";")
        .replace("%7C", "|")
        .replace("%25", "%")
}

/// Whole numbers without decimals, others with three (`2`, `-3008`, `1.250`).
pub fn format_number(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value:.3}")
    }
}

/// The set of displays connected at one time, in screen order, or the
/// universal "All displays" setup ([`any`](Self::any)) that matches every
/// display setup.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DisplaySetup {
    pub displays: Vec<DisplayDescriptor>,
    /// Matches any connected displays (written as `display_setup = "*"`).
    #[serde(default)]
    pub any: bool,
}

impl DisplaySetup {
    /// The signature of the universal setup.
    pub const ANY_SIGNATURE: &'static str = "*";
    /// What an "All displays" setup (and its default variant name) is called.
    pub const ANY_NAME: &'static str = "All displays";

    pub fn new(displays: Vec<DisplayDescriptor>) -> Self {
        Self {
            displays,
            any: false,
        }
    }

    /// The universal setup: an arrangement for it applies on every display
    /// setup that has no dedicated arrangement (including unplugged).
    pub fn any() -> Self {
        Self {
            displays: Vec::new(),
            any: true,
        }
    }

    pub fn is_any(&self) -> bool {
        self.any
    }

    /// Every display's [`DisplayDescriptor::encoded`], joined with `|`
    /// ([`ANY_SIGNATURE`](Self::ANY_SIGNATURE) for the universal setup).
    pub fn signature(&self) -> String {
        if self.any {
            return Self::ANY_SIGNATURE.to_string();
        }
        self.displays
            .iter()
            .map(DisplayDescriptor::encoded)
            .collect::<Vec<_>>()
            .join("|")
    }

    pub fn display_count(&self) -> usize {
        self.displays.len()
    }

    /// "MacBook", "Studio Display", "Studio Display + 1", "2 Displays",
    /// "All displays".
    pub fn short_name(&self) -> String {
        if self.any {
            return Self::ANY_NAME.to_string();
        }
        if let [only] = &self.displays[..] {
            return if only.is_builtin {
                "MacBook".to_string()
            } else {
                only.name.clone()
            };
        }
        if let Some(external) = self.displays.iter().find(|d| !d.is_builtin) {
            return format!("{} + {}", external.name, self.displays.len() - 1);
        }
        format!("{} Displays", self.displays.len())
    }

    /// Parses [`signature`](Self::signature): `*` or `any` is the universal
    /// setup; otherwise invalid descriptors are dropped, and a signature with
    /// no valid descriptor is `None`.
    pub fn decode(signature: &str) -> Option<Self> {
        let trimmed = signature.trim();
        if trimmed == Self::ANY_SIGNATURE || trimmed.eq_ignore_ascii_case("any") {
            return Some(Self::any());
        }
        let displays: Vec<_> = signature
            .split('|')
            .filter_map(DisplayDescriptor::decode)
            .collect();
        if displays.is_empty() {
            None
        } else {
            Some(Self::new(displays))
        }
    }

    /// The same setup (what variants are identified by): equal signatures,
    /// and both universal or both specific.
    pub fn matches(&self, other: &DisplaySetup) -> bool {
        self.any == other.any && self.signature() == other.signature()
    }

    /// Whether an arrangement for this setup can apply while `connected`
    /// is plugged in: the universal setup always can.
    pub fn matches_connected(&self, connected: &DisplaySetup) -> bool {
        self.any || self.matches(connected)
    }
}

/// A layout's window arrangement for one display setup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutVariant {
    pub name: String,
    pub display_setup: DisplaySetup,
    pub windows: Vec<WindowRule>,
}

/// A named layout bound to a global hotkey.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub name: String,
    /// `alt+1` style (see `hotkeys_parse`); empty = no hotkey.
    pub hotkey: String,
    pub variants: Vec<LayoutVariant>,
}

impl Layout {
    /// The variant that applies on `setup`: the one captured for exactly
    /// this display setup, else the first "All displays" one.
    pub fn matching_variant(&self, setup: &DisplaySetup) -> Option<&LayoutVariant> {
        self.matching_variant_index(setup)
            .map(|i| &self.variants[i])
    }

    /// Index of [`matching_variant`](Self::matching_variant).
    pub fn matching_variant_index(&self, setup: &DisplaySetup) -> Option<usize> {
        self.exact_variant_index(setup)
            .or_else(|| self.any_variant_index())
    }

    /// The variant captured for exactly `setup` (never an "All displays" one,
    /// unless `setup` itself is universal).
    pub fn exact_variant_index(&self, setup: &DisplaySetup) -> Option<usize> {
        if setup.is_any() {
            return self.any_variant_index();
        }
        self.variants
            .iter()
            .position(|v| !v.display_setup.is_any() && v.display_setup.matches(setup))
    }

    /// The first "All displays" variant.
    pub fn any_variant_index(&self) -> Option<usize> {
        self.variants.iter().position(|v| v.display_setup.is_any())
    }
}

/// Gap between windows: a percentage (`"1%"`) of the screen's smaller side,
/// or pixels (`"10px"` or `"10"`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Spacing {
    pub value: f64,
    pub is_percent: bool,
}

impl Default for Spacing {
    fn default() -> Self {
        Self::percent(1.0)
    }
}

impl Spacing {
    pub const fn percent(value: f64) -> Self {
        Self {
            value,
            is_percent: true,
        }
    }

    pub const fn pixels(value: f64) -> Self {
        Self {
            value,
            is_percent: false,
        }
    }

    /// `"1%"`, `"10px"`; whole numbers without decimals.
    pub fn to_toml_string(&self) -> String {
        let num = if self.value.is_finite() && self.value.fract() == 0.0 {
            format!("{}", self.value as i64)
        } else {
            format!("{}", self.value)
        };
        if self.is_percent {
            format!("{num}%")
        } else {
            format!("{num}px")
        }
    }

    /// Unparsable numbers fall back to 1 % / 10 px like earlier versions.
    pub fn parse(s: &str) -> Self {
        let trimmed = s.trim();
        if let Some(n) = trimmed.strip_suffix('%') {
            Self::percent(n.parse().unwrap_or(1.0))
        } else if let Some(n) = trimmed.strip_suffix("px") {
            Self::pixels(n.parse().unwrap_or(10.0))
        } else {
            Self::pixels(trimmed.parse().unwrap_or(10.0))
        }
    }
}

impl fmt::Display for Spacing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_toml_string())
    }
}

/// What the floating HUD shows for each layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HudStyle {
    /// Layout names with their tile previews.
    #[default]
    Layouts,
    /// App icons only.
    Icons,
}

impl HudStyle {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Layouts => "layouts",
            Self::Icons => "icons",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "layouts" | "layout" => Some(Self::Layouts),
            "icons" | "icon" => Some(Self::Icons),
            _ => None,
        }
    }
}

/// Where the HUD appears on the active screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HudPosition {
    #[default]
    Bottom,
    Top,
}

impl HudPosition {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Bottom => "bottom",
            Self::Top => "top",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "bottom" => Some(Self::Bottom),
            "top" => Some(Self::Top),
            _ => None,
        }
    }
}

/// The optional `[hud]` table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HudSettings {
    pub enabled: bool,
    pub style: HudStyle,
    pub position: HudPosition,
    pub sounds: bool,
}

impl Default for HudSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            style: HudStyle::Layouts,
            position: HudPosition::Bottom,
            sounds: false,
        }
    }
}

impl HudSettings {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// The whole config file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub layouts: Vec<Layout>,
    pub spacing: Spacing,
    pub hide_others: bool,
    pub hud: HudSettings,
}

impl Default for Config {
    /// What Vitrail runs with when there is no config file: 1 % spacing,
    /// other apps hidden, no layouts.
    fn default() -> Self {
        Self {
            layouts: Vec::new(),
            spacing: Spacing::default(),
            hide_others: true,
            hud: HudSettings::default(),
        }
    }
}

/// The result of [`Config::load_or_default`]: always a usable config.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigLoadResult {
    pub config: Config,
    /// Whether the file was there (`false` → `config` is the default).
    pub existed: bool,
    pub path: PathBuf,
    /// A read error, or the parser's warnings (one per line).
    pub parse_warning: Option<String>,
}

/// Ready-made first layouts offered when there is no config yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StarterPreset {
    /// Two apps side by side, 50 / 50.
    SplitHalf,
    /// A narrow 40 % app next to a wide 60 % one.
    Focus4060,
    /// Three equal columns.
    ThreeColumns,
    /// No layouts at all.
    MinimalEmpty,
}

impl StarterPreset {
    pub const ALL: [StarterPreset; 4] = [
        Self::SplitHalf,
        Self::Focus4060,
        Self::ThreeColumns,
        Self::MinimalEmpty,
    ];

    /// Used for empty slots when too few running apps are known.
    pub const FALLBACK_APPS: [&'static str; 3] = ["Safari", "Terminal", "Notes"];

    pub fn title(&self) -> &'static str {
        match self {
            Self::SplitHalf => "Split Half",
            Self::Focus4060 => "Focus 40 / 60",
            Self::ThreeColumns => "Three Columns",
            Self::MinimalEmpty => "Start Empty",
        }
    }

    pub fn summary(&self) -> &'static str {
        match self {
            Self::SplitHalf => "Two apps side by side, half the screen each.",
            Self::Focus4060 => "A narrow sidebar app next to a wide main app.",
            Self::ThreeColumns => "Three apps in equal columns.",
            Self::MinimalEmpty => "No layouts yet; build your own.",
        }
    }

    /// The tiles (`x`, `y`, `width`, `height` in %) this preset places.
    pub fn tiles(&self) -> &'static [(f64, f64, f64, f64)] {
        match self {
            Self::SplitHalf => &[(0.0, 0.0, 50.0, 100.0), (50.0, 0.0, 50.0, 100.0)],
            Self::Focus4060 => &[(0.0, 0.0, 40.0, 100.0), (40.0, 0.0, 60.0, 100.0)],
            Self::ThreeColumns => &[
                (0.0, 0.0, 33.33, 100.0),
                (33.33, 0.0, 33.34, 100.0),
                (66.67, 0.0, 33.33, 100.0),
            ],
            Self::MinimalEmpty => &[],
        }
    }

    fn layout_name(&self) -> &'static str {
        match self {
            Self::SplitHalf => "Split",
            Self::Focus4060 => "Focus",
            Self::ThreeColumns => "Columns",
            Self::MinimalEmpty => "",
        }
    }

    /// This preset's tiles as window rules, filled with `apps` in order
    /// (duplicates and blanks skipped), then
    /// [`FALLBACK_APPS`](Self::FALLBACK_APPS).
    pub fn windows(&self, apps: &[String]) -> Vec<WindowRule> {
        let tiles = self.tiles();
        let mut names: Vec<String> = Vec::with_capacity(tiles.len());
        let candidates = apps
            .iter()
            .map(|s| s.trim().to_string())
            .chain(Self::FALLBACK_APPS.iter().map(|s| s.to_string()));
        for name in candidates {
            if names.len() == tiles.len() {
                break;
            }
            if !name.is_empty() && !names.contains(&name) {
                names.push(name);
            }
        }
        tiles
            .iter()
            .zip(names)
            .map(|(&(x, y, w, h), app)| WindowRule::new(app, x, y, w, h))
            .collect()
    }

    /// A config with this preset's layout (hotkey `alt+1`) for `setup`.
    /// Tiles are filled with `apps` in order (duplicates and blanks skipped),
    /// then [`FALLBACK_APPS`](Self::FALLBACK_APPS).
    pub fn build(&self, setup: &DisplaySetup, apps: &[String]) -> Config {
        if self.tiles().is_empty() {
            return Config::default();
        }
        let windows = self.windows(apps);

        Config {
            layouts: vec![Layout {
                name: self.layout_name().to_string(),
                hotkey: "alt+1".to_string(),
                variants: vec![LayoutVariant {
                    name: setup.short_name(),
                    display_setup: setup.clone(),
                    windows,
                }],
            }],
            ..Config::default()
        }
    }
}

/// `~` / `~/…` → the home directory.
pub fn expand_tilde(path: &str) -> PathBuf {
    if path == "~" {
        return home_dir();
    }
    match path.strip_prefix("~/") {
        Some(rest) => home_dir().join(rest),
        None => PathBuf::from(path),
    }
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// `~/.config/vitrail/config.toml`
pub fn default_path() -> PathBuf {
    expand_tilde(Config::DEFAULT_PATH)
}

/// Written by [`Config::ensure_file_exists`]: parses to [`Config::default`].
pub const STARTER_FILE: &str = r#"# Vitrail config
# x, y, width, height are percentages of the usable screen area.
# display_setup is generated by the configurator when you capture a setup;
# display_setup = "*" applies a variant on any display setup without its own.
# Open the configurator from the menu bar icon to build layouts visually.

spacing = "1%"
hide_others = true

# [hud]
# enabled = true
# style = "layouts"    # or "icons"
# position = "bottom"  # or "top"
# sounds = false

# [[layout]]
# name = "work"
# hotkey = "alt+1"
#
#   [[layout.variant]]
#   name = "MacBook"
#   display_setup = "..."
#
#     [[layout.variant.window]]
#     app = "Safari"
#     x = 0
#     y = 0
#     width = 50
#     height = 100
"#;

impl Config {
    pub const DEFAULT_PATH: &'static str = "~/.config/vitrail/config.toml";

    /// Parses config text. Never fails: see [`parse_with_warnings`](Self::parse_with_warnings).
    pub fn parse(content: &str, current_setup: &DisplaySetup) -> Config {
        Self::parse_with_warnings(content, current_setup).0
    }

    /// Parses config text, returning what could not be understood.
    ///
    /// `current_setup` is the display setup legacy `[[layout.window]]` rules
    /// (and variants without a valid `display_setup`) are assigned to.
    pub fn parse_with_warnings(
        content: &str,
        current_setup: &DisplaySetup,
    ) -> (Config, Vec<String>) {
        let mut parser = Parser::new(current_setup);
        for (index, line) in content.lines().enumerate() {
            parser.line(index + 1, line);
        }
        parser.finish()
    }

    /// Loads the config, never failing (issue #2: a missing file must not
    /// stop the app from launching).
    ///
    /// * No file → [`Config::default`], `existed: false`, no warning.
    /// * Unreadable file → [`Config::default`], `existed: true`, a warning.
    /// * Readable file → its config; parser problems become the warning.
    pub fn load_or_default(path: &Path, current_setup: &DisplaySetup) -> ConfigLoadResult {
        let path = path.to_path_buf();
        match fs::read_to_string(&path) {
            Ok(content) => {
                let (config, warnings) = Self::parse_with_warnings(&content, current_setup);
                ConfigLoadResult {
                    config,
                    existed: true,
                    path,
                    parse_warning: (!warnings.is_empty()).then(|| warnings.join("\n")),
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => ConfigLoadResult {
                config: Config::default(),
                existed: false,
                path,
                parse_warning: None,
            },
            Err(err) => ConfigLoadResult {
                config: Config::default(),
                existed: path.exists(),
                parse_warning: Some(format!("Could not read {}: {err}", path.display())),
                path,
            },
        }
    }

    /// Writes `preset` built for `setup` to `path` (creating its directory),
    /// replacing any existing file.
    pub fn write_starter_config(
        path: &Path,
        setup: &DisplaySetup,
        preset: StarterPreset,
    ) -> io::Result<Config> {
        Self::write_starter_config_with_apps(path, setup, preset, &[])
    }

    /// [`write_starter_config`](Self::write_starter_config) filling tiles with `apps` first.
    pub fn write_starter_config_with_apps(
        path: &Path,
        setup: &DisplaySetup,
        preset: StarterPreset,
        apps: &[String],
    ) -> io::Result<Config> {
        let config = preset.build(setup, apps);
        serializer::save(&config, path)?;
        Ok(config)
    }

    /// Creates `path` (and `~/.config/vitrail/`) with [`STARTER_FILE`] if it
    /// does not exist yet, e.g. before opening it in an editor. An existing
    /// file is left untouched.
    pub fn ensure_file_exists(path: &Path) -> io::Result<PathBuf> {
        if path.exists() {
            return Ok(path.to_path_buf());
        }
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            fs::create_dir_all(dir)?;
        }
        serializer::write_atomic(path, STARTER_FILE)?;
        Ok(path.to_path_buf())
    }

    pub fn layout_named(&self, name: &str) -> Option<&Layout> {
        self.layouts.iter().find(|l| l.name == name)
    }
}

// MARK: - Parser

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Root,
    Hud,
    Layout,
    LayoutWindow,
    Variant,
    VariantWindow,
    /// A table Vitrail does not know: its keys are ignored.
    Unknown,
}

#[derive(Default)]
struct PendingWindow {
    app: Option<String>,
    title: Option<String>,
    screen: Option<String>,
    x: Option<String>,
    y: Option<String>,
    width: Option<String>,
    height: Option<String>,
    /// Belongs to the open variant (else to the layout's legacy list).
    in_variant: bool,
    line: usize,
}

impl PendingWindow {
    fn set(&mut self, key: &str, value: String) -> bool {
        let slot = match key {
            "app" => &mut self.app,
            "title" => &mut self.title,
            "screen" => &mut self.screen,
            "x" => &mut self.x,
            "y" => &mut self.y,
            "width" => &mut self.width,
            "height" => &mut self.height,
            _ => return false,
        };
        *slot = Some(value);
        true
    }

    fn is_empty(&self) -> bool {
        self.app.is_none()
            && self.title.is_none()
            && self.screen.is_none()
            && self.x.is_none()
            && self.y.is_none()
            && self.width.is_none()
            && self.height.is_none()
    }
}

struct PendingVariant {
    name: String,
    display_setup: DisplaySetup,
    windows: Vec<WindowRule>,
}

struct PendingLayout {
    name: String,
    hotkey: String,
    variants: Vec<LayoutVariant>,
    legacy_windows: Vec<WindowRule>,
}

struct Parser<'a> {
    current_setup: &'a DisplaySetup,
    config: Config,
    section: Section,
    layout: Option<PendingLayout>,
    variant: Option<PendingVariant>,
    window: PendingWindow,
    warnings: Vec<String>,
}

impl<'a> Parser<'a> {
    fn new(current_setup: &'a DisplaySetup) -> Self {
        Self {
            current_setup,
            config: Config::default(),
            section: Section::Root,
            layout: None,
            variant: None,
            window: PendingWindow::default(),
            warnings: Vec::new(),
        }
    }

    fn warn(&mut self, line: usize, message: impl fmt::Display) {
        self.warnings.push(format!("line {line}: {message}"));
    }

    fn line(&mut self, number: usize, raw: &str) {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            return;
        }

        if line.starts_with('[') {
            self.header(number, line);
            return;
        }

        let Some((key, value)) = line.split_once('=') else {
            self.warn(number, format!("ignored `{line}` (expected `key = value`)"));
            return;
        };
        let key = key.trim().trim_matches('"');
        let value = parse_value(value);
        self.assign(number, key, value);
    }

    fn header(&mut self, number: usize, line: &str) {
        let header = strip_comment(line);
        let header: String = header.chars().filter(|c| !c.is_whitespace()).collect();
        match header.as_str() {
            "[[layout]]" => {
                self.flush_layout();
                self.layout = Some(PendingLayout {
                    name: String::new(),
                    hotkey: String::new(),
                    variants: Vec::new(),
                    legacy_windows: Vec::new(),
                });
                self.section = Section::Layout;
            }
            "[[layout.window]]" | "[[layout.windows]]" if self.layout.is_some() => {
                self.flush_variant();
                self.window = PendingWindow {
                    in_variant: false,
                    line: number,
                    ..Default::default()
                };
                self.section = Section::LayoutWindow;
            }
            "[[layout.variant]]" | "[[layout.variants]]" if self.layout.is_some() => {
                self.flush_variant();
                self.variant = Some(PendingVariant {
                    name: String::new(),
                    display_setup: self.current_setup.clone(),
                    windows: Vec::new(),
                });
                self.section = Section::Variant;
            }
            "[[layout.variant.window]]"
            | "[[layout.variants.windows]]"
            | "[[layout.variant.windows]]"
                if self.variant.is_some() =>
            {
                self.flush_window();
                self.window = PendingWindow {
                    in_variant: true,
                    line: number,
                    ..Default::default()
                };
                self.section = Section::VariantWindow;
            }
            "[hud]" => {
                self.flush_layout();
                self.section = Section::Hud;
            }
            _ => {
                if header.starts_with("[[layout.") {
                    self.warn(
                        number,
                        format!("`{header}` outside of its parent table, ignored"),
                    );
                } else {
                    self.warn(number, format!("unknown table `{header}`, ignored"));
                }
                self.flush_layout();
                self.section = Section::Unknown;
            }
        }
    }

    fn assign(&mut self, number: usize, key: &str, value: String) {
        match self.section {
            Section::Root => match key {
                "spacing" => self.config.spacing = Spacing::parse(&value),
                "hide_others" => self.config.hide_others = value == "true",
                _ => self.warn(number, format!("unknown setting `{key}`")),
            },
            Section::Hud => self.assign_hud(number, key, &value),
            Section::Layout => match key {
                "name" => self.layout.as_mut().expect("layout section").name = value,
                "hotkey" => self.layout.as_mut().expect("layout section").hotkey = value,
                // Earlier versions accepted window keys right under [[layout]].
                _ => {
                    if self.window.is_empty() {
                        self.window = PendingWindow {
                            in_variant: false,
                            line: number,
                            ..Default::default()
                        };
                    }
                    if !self.window.set(key, value) {
                        self.warn(number, format!("unknown layout key `{key}`"));
                    }
                }
            },
            Section::Variant => match key {
                "name" => self.variant.as_mut().expect("variant section").name = value,
                "display_setup" => match DisplaySetup::decode(&value) {
                    Some(setup) => {
                        self.variant
                            .as_mut()
                            .expect("variant section")
                            .display_setup = setup
                    }
                    None => self.warn(
                        number,
                        "invalid display_setup, using the current display setup",
                    ),
                },
                _ => {
                    if self.window.is_empty() {
                        self.window = PendingWindow {
                            in_variant: true,
                            line: number,
                            ..Default::default()
                        };
                    }
                    if !self.window.set(key, value) {
                        self.warn(number, format!("unknown variant key `{key}`"));
                    }
                }
            },
            Section::LayoutWindow | Section::VariantWindow => {
                if !self.window.set(key, value) {
                    self.warn(number, format!("unknown window key `{key}`"));
                }
            }
            Section::Unknown => {}
        }
    }

    fn assign_hud(&mut self, number: usize, key: &str, value: &str) {
        let hud = &mut self.config.hud;
        match key {
            "enabled" => hud.enabled = value == "true",
            "sounds" => hud.sounds = value == "true",
            "style" => match HudStyle::parse(value) {
                Some(style) => hud.style = style,
                None => self.warn(
                    number,
                    format!("unknown hud style `{value}` (layouts, icons)"),
                ),
            },
            "position" => match HudPosition::parse(value) {
                Some(position) => hud.position = position,
                None => self.warn(
                    number,
                    format!("unknown hud position `{value}` (bottom, top)"),
                ),
            },
            _ => self.warn(number, format!("unknown hud key `{key}`")),
        }
    }

    fn flush_window(&mut self) {
        let pending = std::mem::take(&mut self.window);
        if pending.is_empty() {
            return;
        }
        let Some(app) = pending.app.clone() else {
            self.warn(pending.line, "window without `app`, ignored");
            return;
        };
        let number = |v: &Option<String>, default: f64| {
            v.as_deref().and_then(|s| s.parse().ok()).unwrap_or(default)
        };
        let rule = WindowRule {
            app,
            title: pending.title.clone(),
            screen: pending
                .screen
                .as_deref()
                .and_then(|s| s.parse().ok())
                .unwrap_or(1),
            x: number(&pending.x, 0.0),
            y: number(&pending.y, 0.0),
            width: number(&pending.width, 100.0),
            height: number(&pending.height, 100.0),
        };
        match (
            pending.in_variant,
            self.variant.as_mut(),
            self.layout.as_mut(),
        ) {
            (true, Some(variant), _) => variant.windows.push(rule),
            (_, _, Some(layout)) => layout.legacy_windows.push(rule),
            _ => {}
        }
    }

    fn flush_variant(&mut self) {
        self.flush_window();
        let Some(variant) = self.variant.take() else {
            return;
        };
        let Some(layout) = self.layout.as_mut() else {
            return;
        };
        let name = if variant.name.is_empty() {
            variant.display_setup.short_name()
        } else {
            variant.name
        };
        layout.variants.push(LayoutVariant {
            name,
            display_setup: variant.display_setup,
            windows: variant.windows,
        });
    }

    fn flush_layout(&mut self) {
        self.flush_variant();
        let Some(mut layout) = self.layout.take() else {
            return;
        };
        if !layout.legacy_windows.is_empty() {
            // Pre-variant files: the windows belong to whatever is connected now.
            layout.variants.push(LayoutVariant {
                name: self.current_setup.short_name(),
                display_setup: self.current_setup.clone(),
                windows: std::mem::take(&mut layout.legacy_windows),
            });
        }
        self.config.layouts.push(Layout {
            name: layout.name,
            hotkey: layout.hotkey,
            variants: layout.variants,
        });
    }

    fn finish(mut self) -> (Config, Vec<String>) {
        self.flush_layout();
        (self.config, self.warnings)
    }
}

/// `"…"` (with TOML escapes), `'…'` (literal) or a bare value, comment stripped.
fn parse_value(raw: &str) -> String {
    let raw = raw.trim();
    let mut chars = raw.chars();
    match chars.next() {
        Some('"') => {
            let mut out = String::new();
            while let Some(c) = chars.next() {
                match c {
                    '"' => return out,
                    '\\' => match chars.next() {
                        Some('n') => out.push('\n'),
                        Some('t') => out.push('\t'),
                        Some('r') => out.push('\r'),
                        Some('"') => out.push('"'),
                        Some('\\') => out.push('\\'),
                        Some('u') => {
                            let hex: String = chars.by_ref().take(4).collect();
                            if let Some(c) =
                                u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32)
                            {
                                out.push(c);
                            }
                        }
                        Some(other) => {
                            out.push('\\');
                            out.push(other);
                        }
                        None => out.push('\\'),
                    },
                    c => out.push(c),
                }
            }
            // Unterminated: keep what is there, like earlier versions.
            out
        }
        Some('\'') => {
            let rest = &raw[1..];
            match rest.find('\'') {
                Some(end) => rest[..end].to_string(),
                None => rest.to_string(),
            }
        }
        _ => strip_comment(raw).trim().to_string(),
    }
}

fn strip_comment(s: &str) -> &str {
    match s.find('#') {
        Some(i) => &s[..i],
        None => s,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn macbook() -> DisplayDescriptor {
        DisplayDescriptor {
            name: "Built-in Retina Display".into(),
            is_builtin: true,
            is_primary: true,
            scale: 2.0,
            frame: Rect::new(0.0, 0.0, 1512.0, 982.0),
        }
    }

    pub fn macbook_setup() -> DisplaySetup {
        DisplaySetup::new(vec![macbook()])
    }

    pub fn desk_setup() -> DisplaySetup {
        DisplaySetup::new(vec![
            DisplayDescriptor {
                name: "Studio Display XDR".into(),
                is_builtin: false,
                is_primary: true,
                scale: 2.0,
                frame: Rect::new(-3008.0, 0.0, 3008.0, 1692.0),
            },
            DisplayDescriptor {
                is_primary: false,
                ..macbook()
            },
        ])
    }

    pub const EXAMPLE: &str = include_str!("../config.example.toml");

    /// A layout with a Desk-only arrangement and an "All displays" fallback.
    pub const ALL_DISPLAYS: &str = r#"
[[layout]]
name = "code"
hotkey = "alt+3"

  [[layout.variant]]
  name = "Desk"
  display_setup = "name=Studio Display XDR;kind=external;primary=1;scale=2;frame=-3008,0,3008,1692|name=Built-in Retina Display;kind=builtin;primary=0;scale=2;frame=0,0,1512,982"

    [[layout.variant.window]]
    app = "Xcode"
    x = 0
    y = 0
    width = 70
    height = 100

  [[layout.variant]]
  display_setup = "*"

    [[layout.variant.window]]
    app = "Xcode"
    x = 0
    y = 0
    width = 100
    height = 100
"#;

    #[test]
    fn all_displays_signature_decodes_and_names() {
        for raw in ["*", " * ", "any", "ANY", " Any "] {
            assert_eq!(
                DisplaySetup::decode(raw),
                Some(DisplaySetup::any()),
                "{raw}"
            );
        }
        let any = DisplaySetup::any();
        assert!(any.is_any());
        assert_eq!(any.signature(), DisplaySetup::ANY_SIGNATURE);
        assert_eq!(any.short_name(), "All displays");
        assert!(!DisplaySetup::default().is_any());
        assert!(!macbook_setup().is_any());
        // Specific signatures are unchanged.
        assert_eq!(
            DisplaySetup::decode(&desk_setup().signature()),
            Some(desk_setup())
        );
        assert!(any.matches(&DisplaySetup::any()));
        assert!(!any.matches(&macbook_setup()));
        assert!(!DisplaySetup::default().matches(&any));
        assert!(any.matches_connected(&macbook_setup()));
        assert!(any.matches_connected(&desk_setup()));
        assert!(macbook_setup().matches_connected(&macbook_setup()));
        assert!(!macbook_setup().matches_connected(&desk_setup()));
    }

    #[test]
    fn all_displays_variants_parse_with_a_default_name() {
        let (config, warnings) = Config::parse_with_warnings(ALL_DISPLAYS, &macbook_setup());
        assert!(warnings.is_empty(), "{warnings:?}");
        let layout = &config.layouts[0];
        assert_eq!(layout.variants.len(), 2);
        assert_eq!(layout.variants[1].name, "All displays");
        assert!(layout.variants[1].display_setup.is_any());
        let any_text = ALL_DISPLAYS.replace("\"*\"", "\"any\"");
        let again = Config::parse(&any_text, &macbook_setup());
        assert_eq!(again, config);
    }

    #[test]
    fn exact_setup_wins_and_unplugging_falls_back_to_all_displays() {
        let config = Config::parse(ALL_DISPLAYS, &macbook_setup());
        let layout = &config.layouts[0];
        assert_eq!(layout.matching_variant_index(&desk_setup()), Some(0));
        assert_eq!(layout.matching_variant(&desk_setup()).unwrap().name, "Desk");
        assert_eq!(layout.matching_variant_index(&macbook_setup()), Some(1));
        assert_eq!(
            layout.matching_variant(&macbook_setup()).unwrap().name,
            "All displays"
        );
        assert_eq!(layout.exact_variant_index(&macbook_setup()), None);
        assert_eq!(layout.any_variant_index(), Some(1));

        // The fallback listed first still loses to the exact match.
        let mut reversed = layout.clone();
        reversed.variants.reverse();
        assert_eq!(reversed.matching_variant_index(&desk_setup()), Some(1));
        assert_eq!(reversed.matching_variant_index(&macbook_setup()), Some(0));

        // Without a fallback nothing applies on an unknown setup.
        let mut desk_only = layout.clone();
        desk_only.variants.truncate(1);
        assert_eq!(desk_only.matching_variant(&macbook_setup()), None);
    }

    #[test]
    fn all_displays_round_trips() {
        let config = Config::parse(ALL_DISPLAYS, &macbook_setup());
        let text = serializer::serialize(&config);
        assert!(
            text.contains("  name = \"All displays\"\n  display_setup = \"*\"\n"),
            "{text}"
        );
        assert_eq!(Config::parse(&text, &desk_setup()), config);
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vitrail-test-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    // Issue #2: a missing config must never stop the app.
    #[test]
    fn missing_file_returns_default_config() {
        let dir = temp_dir("missing");
        let path = dir.join("nope").join("config.toml");
        let result = Config::load_or_default(&path, &macbook_setup());
        assert!(!result.existed);
        assert_eq!(result.path, path);
        assert_eq!(result.parse_warning, None);
        assert_eq!(result.config, Config::default());
        assert_eq!(result.config.spacing, Spacing::percent(1.0));
        assert!(result.config.hide_others);
        assert!(result.config.layouts.is_empty());
        assert_eq!(result.config.hud, HudSettings::default());
        assert!(!path.exists(), "loading must not create the file");
    }

    #[test]
    fn unreadable_file_is_a_warning_not_a_crash() {
        let dir = temp_dir("unreadable");
        // A directory where the file should be: reading fails, not NotFound.
        let path = dir.join("config.toml");
        fs::create_dir_all(&path).unwrap();
        let result = Config::load_or_default(&path, &macbook_setup());
        assert!(result.existed);
        assert_eq!(result.config, Config::default());
        assert!(result.parse_warning.unwrap().contains("Could not read"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn garbage_file_loads_with_warnings() {
        let dir = temp_dir("garbage");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        fs::write(&path, "spacing = \"2%\"\nthis is not toml\n[[layout]]\nname = \"a\"\n[[layout.window]]\nx = 3\n").unwrap();
        let result = Config::load_or_default(&path, &macbook_setup());
        assert!(result.existed);
        assert_eq!(result.config.spacing, Spacing::percent(2.0));
        assert_eq!(result.config.layouts.len(), 1);
        assert!(result.config.layouts[0].variants.is_empty());
        let warning = result.parse_warning.unwrap();
        assert!(warning.contains("line 2"), "{warning}");
        assert!(warning.contains("without `app`"), "{warning}");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn ensure_file_exists_creates_parent_and_valid_file() {
        let dir = temp_dir("ensure");
        let path = dir.join(".config").join("vitrail").join("config.toml");
        let created = Config::ensure_file_exists(&path).unwrap();
        assert_eq!(created, path);
        let result = Config::load_or_default(&path, &macbook_setup());
        assert!(result.existed);
        assert_eq!(result.parse_warning, None);
        assert_eq!(result.config, Config::default());

        // An existing file is never overwritten.
        fs::write(&path, "spacing = \"5px\"\n").unwrap();
        Config::ensure_file_exists(&path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "spacing = \"5px\"\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn parses_example_config() {
        let (config, warnings) = Config::parse_with_warnings(EXAMPLE, &macbook_setup());
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(config.spacing, Spacing::percent(1.0));
        assert!(config.hide_others);
        assert_eq!(config.hud, HudSettings::default());
        assert_eq!(config.layouts.len(), 2);

        let perso = &config.layouts[0];
        assert_eq!(perso.name, "perso");
        assert_eq!(perso.hotkey, "alt+1");
        assert_eq!(perso.variants.len(), 2);
        assert_eq!(perso.variants[0].name, "MacBook");
        assert_eq!(perso.variants[0].display_setup, macbook_setup());
        assert_eq!(
            perso.variants[0].windows,
            vec![
                WindowRule::new("cmux", 0.0, 0.0, 50.0, 100.0),
                WindowRule::new("Google Chrome", 50.0, 0.0, 50.0, 100.0),
            ]
        );
        let desk = &perso.variants[1];
        assert_eq!(desk.name, "Desk");
        assert_eq!(desk.display_setup, desk_setup());
        assert_eq!(desk.windows[0].screen, 1);
        assert_eq!(desk.windows[1].screen, 2);
        assert_eq!(desk.windows[1].app, "Google Chrome");

        let work = &config.layouts[1];
        assert_eq!(work.variants[0].windows[1].title.as_deref(), Some("Work"));

        assert_eq!(perso.matching_variant(&desk_setup()).unwrap().name, "Desk");
        assert_eq!(perso.matching_variant_index(&macbook_setup()), Some(0));
        assert!(work.matching_variant(&desk_setup()).is_none());
    }

    #[test]
    fn example_config_round_trips() {
        let setup = macbook_setup();
        let config = Config::parse(EXAMPLE, &setup);
        let text = serializer::serialize(&config);
        let reparsed = Config::parse(&text, &setup);
        assert_eq!(reparsed, config);
        assert_eq!(serializer::serialize(&reparsed), text);
        // Default HUD settings are not written, keeping old files unchanged.
        assert!(!text.contains("[hud]"));
    }

    #[test]
    fn legacy_windows_become_a_variant_for_the_current_setup() {
        let legacy = r#"
spacing = "10px"
hide_others = false

[[layout]]
name = "code"
hotkey = "cmd+shift+c"

[[layout.window]]
app = "Xcode"
width = 70

[[layout.window]]
app = "Simulator"
screen = 2
x = 70
y = 0
width = 30
height = 50
"#;
        let setup = desk_setup();
        let (config, warnings) = Config::parse_with_warnings(legacy, &setup);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(config.spacing, Spacing::pixels(10.0));
        assert!(!config.hide_others);
        let layout = &config.layouts[0];
        assert_eq!(layout.variants.len(), 1);
        let variant = &layout.variants[0];
        assert_eq!(variant.name, "Studio Display XDR + 1");
        assert_eq!(variant.display_setup, setup);
        assert_eq!(
            variant.windows[0],
            WindowRule::new("Xcode", 0.0, 0.0, 70.0, 100.0)
        );
        assert_eq!(variant.windows[1].screen, 2);
        assert_eq!(variant.windows[1].height, 50.0);
        assert!(layout.matching_variant(&setup).is_some());

        // Saving upgrades the file to the variant format.
        let text = serializer::serialize(&config);
        assert!(text.contains("[[layout.variant]]"));
        assert!(!text.contains("[[layout.window]]"));
        assert_eq!(Config::parse(&text, &macbook_setup()), config);
    }

    #[test]
    fn variant_without_setup_uses_current_setup_and_its_name() {
        let text = "[[layout]]\nname = \"x\"\n[[layout.variant]]\n[[layout.variant.window]]\napp = \"A\"\n";
        let config = Config::parse(text, &macbook_setup());
        let variant = &config.layouts[0].variants[0];
        assert_eq!(variant.name, "MacBook");
        assert_eq!(variant.display_setup, macbook_setup());
        assert_eq!(variant.windows.len(), 1);
    }

    #[test]
    fn spacing_variants() {
        assert_eq!(Spacing::parse("1%"), Spacing::percent(1.0));
        assert_eq!(Spacing::parse(" 2.5% "), Spacing::percent(2.5));
        assert_eq!(Spacing::parse("10px"), Spacing::pixels(10.0));
        assert_eq!(Spacing::parse("12"), Spacing::pixels(12.0));
        assert_eq!(Spacing::parse("abc%"), Spacing::percent(1.0));
        assert_eq!(Spacing::parse("junk"), Spacing::pixels(10.0));
        assert_eq!(Spacing::percent(1.0).to_toml_string(), "1%");
        assert_eq!(Spacing::percent(1.5).to_toml_string(), "1.5%");
        assert_eq!(Spacing::pixels(10.0).to_toml_string(), "10px");
        let config = Config::parse("spacing = \"8\"\n", &DisplaySetup::default());
        assert_eq!(config.spacing, Spacing::pixels(8.0));
    }

    #[test]
    fn hud_table_parses_and_round_trips() {
        let text = "spacing = \"1%\"\n[hud]\nenabled = false\nstyle = \"icons\"\nposition = \"top\" # comment\nsounds = true\n\n[[layout]]\nname = \"a\"\nhotkey = \"alt+1\"\n";
        let (config, warnings) = Config::parse_with_warnings(text, &macbook_setup());
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(
            config.hud,
            HudSettings {
                enabled: false,
                style: HudStyle::Icons,
                position: HudPosition::Top,
                sounds: true
            }
        );
        assert_eq!(config.layouts.len(), 1);
        assert_eq!(config.layouts[0].name, "a");
        let out = serializer::serialize(&config);
        assert!(out.contains("[hud]"));
        assert_eq!(Config::parse(&out, &macbook_setup()), config);
    }

    #[test]
    fn hud_after_layouts_closes_the_layout() {
        let text = "[[layout]]\nname = \"a\"\n[hud]\nname = \"oops\"\nsounds = true\n";
        let (config, warnings) = Config::parse_with_warnings(text, &macbook_setup());
        assert_eq!(config.layouts[0].name, "a");
        assert!(config.hud.sounds);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
    }

    #[test]
    fn display_descriptor_escaping_round_trips() {
        assert_eq!(escape("a%b|c;d=e"), "a%25b%7Cc%3Bd%3De");
        assert_eq!(unescape("a%25b%7Cc%3Bd%3De"), "a%b|c;d=e");
        // `%` is escaped first, so an escaped-looking name survives.
        assert_eq!(unescape(&escape("100%3D")), "100%3D");

        let tricky = DisplayDescriptor {
            name: "LG = 4K; |50%| \"Pro\"".into(),
            is_builtin: false,
            is_primary: false,
            scale: 1.5,
            frame: Rect::new(-1920.5, -200.0, 1920.0, 1080.0),
        };
        let encoded = tricky.encoded();
        assert_eq!(
            encoded,
            "name=LG %3D 4K%3B %7C50%25%7C \"Pro\";kind=external;primary=0;scale=1.500;frame=-1920.500,-200,1920,1080"
        );
        assert_eq!(DisplayDescriptor::decode(&encoded), Some(tricky.clone()));

        let setup = DisplaySetup::new(vec![tricky, macbook()]);
        assert_eq!(
            DisplaySetup::decode(&setup.signature()),
            Some(setup.clone())
        );
        assert_eq!(setup.short_name(), "LG = 4K; |50%| \"Pro\" + 1");

        // The serializer's TOML escaping keeps quotes in names intact.
        let config = Config {
            layouts: vec![Layout {
                name: "q\"uote\\".into(),
                hotkey: "alt+1".into(),
                variants: vec![LayoutVariant {
                    name: "v".into(),
                    display_setup: setup.clone(),
                    windows: vec![],
                }],
            }],
            ..Config::default()
        };
        assert_eq!(
            Config::parse(&serializer::serialize(&config), &macbook_setup()),
            config
        );
    }

    #[test]
    fn display_signature_matches_swift_format() {
        assert_eq!(
            macbook_setup().signature(),
            "name=Built-in Retina Display;kind=builtin;primary=1;scale=2;frame=0,0,1512,982"
        );
        assert_eq!(
            desk_setup().signature(),
            "name=Studio Display XDR;kind=external;primary=1;scale=2;frame=-3008,0,3008,1692|name=Built-in Retina Display;kind=builtin;primary=0;scale=2;frame=0,0,1512,982"
        );
    }

    #[test]
    fn invalid_descriptors_are_rejected() {
        assert_eq!(DisplayDescriptor::decode(""), None);
        assert_eq!(
            DisplayDescriptor::decode("name=x;kind=builtin;primary=1;scale=2"),
            None
        );
        assert_eq!(
            DisplayDescriptor::decode("name=x;kind=builtin;primary=1;scale=two;frame=0,0,1,1"),
            None
        );
        assert_eq!(
            DisplayDescriptor::decode("name=x;kind=builtin;primary=1;scale=2;frame=0,0,1"),
            None
        );
        assert_eq!(DisplaySetup::decode("garbage|more"), None);
        // One bad display in a signature is dropped, the rest kept.
        let sig = format!("{}|broken", macbook().encoded());
        assert_eq!(DisplaySetup::decode(&sig), Some(macbook_setup()));
    }

    #[test]
    fn short_names() {
        assert_eq!(macbook_setup().short_name(), "MacBook");
        assert_eq!(desk_setup().short_name(), "Studio Display XDR + 1");
        let single_external = DisplaySetup::new(vec![desk_setup().displays[0].clone()]);
        assert_eq!(single_external.short_name(), "Studio Display XDR");
        let two_builtin = DisplaySetup::new(vec![macbook(), macbook()]);
        assert_eq!(two_builtin.short_name(), "2 Displays");
    }

    #[test]
    fn starter_presets_build_valid_layouts() {
        let setup = macbook_setup();
        let apps = vec![
            "Slack".to_string(),
            "".to_string(),
            "Slack".to_string(),
            "Zed".to_string(),
        ];

        let split = StarterPreset::SplitHalf.build(&setup, &apps);
        let windows = &split.layouts[0].variants[0].windows;
        assert_eq!(split.layouts[0].hotkey, "alt+1");
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0], WindowRule::new("Slack", 0.0, 0.0, 50.0, 100.0));
        assert_eq!(windows[1], WindowRule::new("Zed", 50.0, 0.0, 50.0, 100.0));
        assert_eq!(
            split.layouts[0].matching_variant(&setup).unwrap().name,
            "MacBook"
        );

        let focus = StarterPreset::Focus4060.build(&setup, &[]);
        let windows = &focus.layouts[0].variants[0].windows;
        assert_eq!(windows[0].app, "Safari");
        assert_eq!(
            (windows[0].width, windows[1].x, windows[1].width),
            (40.0, 40.0, 60.0)
        );

        let columns = StarterPreset::ThreeColumns.build(&setup, &apps);
        let windows = &columns.layouts[0].variants[0].windows;
        let names: Vec<_> = windows.iter().map(|w| w.app.as_str()).collect();
        assert_eq!(names, ["Slack", "Zed", "Safari"]);
        let total: f64 = windows.iter().map(|w| w.width).sum();
        assert!((total - 100.0).abs() < 1e-9);

        assert_eq!(
            StarterPreset::MinimalEmpty.build(&setup, &apps),
            Config::default()
        );
    }

    #[test]
    fn starter_config_writes_to_disk() {
        let dir = temp_dir("starter");
        let setup = desk_setup();
        for preset in StarterPreset::ALL {
            let path = dir.join(format!("{preset:?}")).join("config.toml");
            let written = Config::write_starter_config(&path, &setup, preset).unwrap();
            let loaded = Config::load_or_default(&path, &macbook_setup());
            assert!(loaded.existed);
            assert_eq!(loaded.parse_warning, None, "{preset:?}");
            assert_eq!(loaded.config, written, "{preset:?}");
        }
        let path = dir.join("apps.toml");
        let written = Config::write_starter_config_with_apps(
            &path,
            &setup,
            StarterPreset::SplitHalf,
            &["Mail".into()],
        )
        .unwrap();
        assert_eq!(written.layouts[0].variants[0].windows[0].app, "Mail");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn values_with_comments_and_quotes() {
        assert_eq!(parse_value(" \"a # b\" # c"), "a # b");
        assert_eq!(parse_value(" 50 # half"), "50");
        assert_eq!(parse_value(" 'C:\\x' "), "C:\\x");
        assert_eq!(parse_value(" \"tab\\there\\u00e9\" "), "tab\there\u{e9}");
        assert_eq!(parse_value(" \"unterminated"), "unterminated");
    }

    #[test]
    fn tilde_expansion() {
        let home = home_dir();
        assert_eq!(expand_tilde("~/.config/x"), home.join(".config/x"));
        assert_eq!(expand_tilde("/abs"), PathBuf::from("/abs"));
        assert_eq!(default_path(), home.join(".config/vitrail/config.toml"));
    }
}
