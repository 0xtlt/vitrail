//! Writes a [`Config`] back to Vitrail's TOML format.
//!
//! The output matches what every earlier version wrote (same order, same
//! indentation), so saving from the configurator yields minimal diffs. The
//! `[hud]` table is only written when it differs from the defaults.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use crate::config::Config;

/// The config as TOML text.
pub fn serialize(config: &Config) -> String {
    let mut lines: Vec<String> = vec![
        "# Vitrail config".into(),
        String::new(),
        format!("spacing = \"{}\"", config.spacing.to_toml_string()),
        format!("hide_others = {}", config.hide_others),
    ];

    if !config.hud.is_default() {
        let hud = &config.hud;
        lines.push(String::new());
        lines.push("[hud]".into());
        lines.push(format!("enabled = {}", hud.enabled));
        lines.push(format!("style = \"{}\"", hud.style.as_str()));
        lines.push(format!("position = \"{}\"", hud.position.as_str()));
        lines.push(format!("sounds = {}", hud.sounds));
    }

    for layout in &config.layouts {
        lines.push(String::new());
        lines.push("[[layout]]".into());
        lines.push(format!("name = \"{}\"", esc(&layout.name)));
        lines.push(format!("hotkey = \"{}\"", esc(&layout.hotkey)));

        for variant in &layout.variants {
            lines.push(String::new());
            lines.push("  [[layout.variant]]".into());
            lines.push(format!("  name = \"{}\"", esc(&variant.name)));
            lines.push(format!(
                "  display_setup = \"{}\"",
                esc(&variant.display_setup.signature())
            ));

            for window in &variant.windows {
                lines.push(String::new());
                lines.push("    [[layout.variant.window]]".into());
                lines.push(format!("    app = \"{}\"", esc(&window.app)));
                if let Some(title) = window.title.as_deref().filter(|t| !t.is_empty()) {
                    lines.push(format!("    title = \"{}\"", esc(title)));
                }
                if window.screen != 1 {
                    lines.push(format!("    screen = {}", window.screen));
                }
                lines.push(format!("    x = {}", format_number(window.x)));
                lines.push(format!("    y = {}", format_number(window.y)));
                lines.push(format!("    width = {}", format_number(window.width)));
                lines.push(format!("    height = {}", format_number(window.height)));
            }
        }
    }

    lines.push(String::new());
    lines.join("\n")
}

/// Serializes `config` and writes it atomically to `path`, creating the
/// parent directory.
pub fn save(config: &Config, path: &Path) -> io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }
    write_atomic(path, &serialize(config))
}

/// Writes `contents` to a temporary file next to `path`, then renames it over
/// `path`, so readers (and crashes) never see a half-written config.
pub fn write_atomic(path: &Path, contents: &str) -> io::Result<()> {
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let file_name = path.file_name().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "config path has no file name")
    })?;
    let tmp = dir.join(format!(
        ".{}.{}.tmp",
        file_name.to_string_lossy(),
        std::process::id()
    ));

    let result = (|| {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        // Follow a symlinked config (dotfile managers) instead of replacing the link.
        let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        fs::rename(&tmp, target)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Escapes a TOML basic string's contents.
fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Whole numbers without decimals, others with two (`50`, `33.33`).
pub fn format_number(n: f64) -> String {
    if n.is_finite() && n.fract() == 0.0 {
        format!("{}", n as i64)
    } else {
        format!("{n:.2}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::{EXAMPLE, macbook_setup};
    use crate::config::{HudPosition, HudSettings, HudStyle};

    #[test]
    fn serializes_example_in_the_classic_format() {
        let config = Config::parse(EXAMPLE, &macbook_setup());
        let text = serialize(&config);
        let expected_head = "# Vitrail config\n\nspacing = \"1%\"\nhide_others = true\n\n[[layout]]\nname = \"perso\"\nhotkey = \"alt+1\"\n\n  [[layout.variant]]\n  name = \"MacBook\"\n  display_setup = \"name=Built-in Retina Display;kind=builtin;primary=1;scale=2;frame=0,0,1512,982\"\n\n    [[layout.variant.window]]\n    app = \"cmux\"\n    x = 0\n    y = 0\n    width = 50\n    height = 100\n";
        assert!(text.starts_with(expected_head), "{text}");
        assert!(text.contains("    app = \"Google Chrome\"\n    title = \"Work\"\n"));
        assert!(text.contains("    screen = 2\n"));
        assert!(text.ends_with("height = 100\n"));
    }

    #[test]
    fn all_displays_variant_serializes_as_a_star() {
        use crate::config::{DisplaySetup, Layout, LayoutVariant, WindowRule};
        let config = Config {
            layouts: vec![Layout {
                name: "any".into(),
                hotkey: "alt+2".into(),
                variants: vec![LayoutVariant {
                    name: "All displays".into(),
                    display_setup: DisplaySetup::any(),
                    windows: vec![WindowRule::new("Safari", 0.0, 0.0, 100.0, 100.0)],
                }],
            }],
            ..Config::default()
        };
        let text = serialize(&config);
        assert!(
            text.contains(
                "  [[layout.variant]]\n  name = \"All displays\"\n  display_setup = \"*\"\n"
            ),
            "{text}"
        );
        assert_eq!(Config::parse(&text, &macbook_setup()), config);
        assert_eq!(serialize(&Config::parse(&text, &macbook_setup())), text);
    }

    #[test]
    fn hud_block_only_when_not_default() {
        let mut config = Config::default();
        assert_eq!(
            serialize(&config),
            "# Vitrail config\n\nspacing = \"1%\"\nhide_others = true\n"
        );
        config.hud = HudSettings {
            enabled: true,
            style: HudStyle::Icons,
            position: HudPosition::Top,
            sounds: false,
        };
        assert_eq!(
            serialize(&config),
            "# Vitrail config\n\nspacing = \"1%\"\nhide_others = true\n\n[hud]\nenabled = true\nstyle = \"icons\"\nposition = \"top\"\nsounds = false\n"
        );
    }

    #[test]
    fn numbers_and_escapes() {
        assert_eq!(format_number(50.0), "50");
        assert_eq!(format_number(33.333), "33.33");
        assert_eq!(format_number(-2.0), "-2");
        assert_eq!(esc("a\"b\\c\nd"), "a\\\"b\\\\c\\nd");
    }

    #[test]
    fn save_is_atomic_and_creates_dirs() {
        let dir = std::env::temp_dir().join(format!("vitrail-ser-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("a").join("config.toml");
        let config = Config::parse(EXAMPLE, &macbook_setup());
        save(&config, &path).unwrap();
        save(&config, &path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), serialize(&config));
        let leftovers: Vec<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }
}
