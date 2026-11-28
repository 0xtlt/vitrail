//! Vitrail: a lightweight macOS window layout manager.
//!
//! * Domain (pure, tested): [`config`], [`serializer`], [`hotkeys_parse`],
//!   [`geometry`], [`hud_model`], [`updater`].
//! * Contract between the parts: [`state`] ([`state::AppBridge`]).
//! * Native engine: [`macos`]. UI: [`ui`] (Prism).

pub mod config;
pub mod geometry;
pub mod hotkeys_parse;
pub mod hud_model;
pub mod serializer;
pub mod state;
pub mod updater;

#[cfg(target_os = "macos")]
pub mod macos;
pub mod ui;

use std::ffi::OsString;
use std::path::PathBuf;

use crate::config::Config;
use crate::state::{AppBridge, AppState};

/// The config file to use: the first command-line argument that isn't a
/// flag (`vitrail /path/to/config.toml`), else `VITRAIL_CONFIG`, else
/// `~/.config/vitrail/config.toml`.
///
/// Flags are skipped: `--background` (launch at login) and the `-psn_…`
/// process serial number Finder / LaunchServices may pass.
pub fn config_path_from(
    args: impl IntoIterator<Item = OsString>,
    env: Option<OsString>,
) -> PathBuf {
    let from_args = args.into_iter().skip(1).find(|arg| {
        let arg = arg.to_string_lossy();
        !arg.is_empty() && !arg.starts_with('-')
    });
    from_args
        .or(env.filter(|v| !v.is_empty()))
        .map(|p| config::expand_tilde(&p.to_string_lossy()))
        .unwrap_or_else(config::default_path)
}

/// [`config_path_from`] with this process's arguments and environment.
pub fn config_path() -> PathBuf {
    config_path_from(std::env::args_os(), std::env::var_os("VITRAIL_CONFIG"))
}

/// Loads the config (never failing, issue #2) and builds the shared bridge.
pub fn bootstrap() -> AppBridge {
    #[cfg(target_os = "macos")]
    let setup = macos::screens::current_display_setup();
    #[cfg(not(target_os = "macos"))]
    let setup = config::DisplaySetup::default();

    let path = config_path();
    let load = Config::load_or_default(&path, &setup);
    if load.existed {
        eprintln!("[vitrail] config: {}", path.display());
    } else {
        eprintln!(
            "[vitrail] no config at {}; opening the setup tour",
            path.display()
        );
    }
    if let Some(warning) = &load.parse_warning {
        eprintln!("[vitrail] config warning:\n{warning}");
    }
    AppBridge::new(AppState::from_load(load, setup))
}

/// The app (`main.rs` calls it).
pub fn run() {
    #[cfg(target_os = "macos")]
    let _lock = match macos::single_instance::acquire(&macos::single_instance::default_lock_path())
    {
        Ok(lock) => Some(lock),
        Err(macos::single_instance::AcquireError::AlreadyRunning) => {
            macos::single_instance::notify_running_instance();
            return;
        }
        // Never refuse to start over a lock-file problem.
        Err(macos::single_instance::AcquireError::Io(err)) => {
            eprintln!("[vitrail] single-instance lock unavailable: {err}");
            None
        }
    };

    let bridge = bootstrap();
    #[cfg(target_os = "macos")]
    macos::lifecycle::start(&bridge);

    let (width, height) = ui::WINDOW_SIZE;
    prism::Application::new()
        .title("Vitrail")
        .size(width, height)
        .window_chrome(prism::WindowChrome::Custom {
            traffic_lights: Some(prism::Point::new(16.0, 18.0)),
        })
        .run(move |cx| ui::root(cx, bridge.clone()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn config_path_prefers_the_first_positional_argument() {
        let path = config_path_from(
            args(&["vitrail", "/tmp/a.toml"]),
            Some("/tmp/b.toml".into()),
        );
        assert_eq!(path, PathBuf::from("/tmp/a.toml"));
    }

    #[test]
    fn config_path_skips_launch_services_and_background_flags() {
        let path = config_path_from(
            args(&["vitrail", "-psn_0_12345", "--background", "/tmp/c.toml"]),
            None,
        );
        assert_eq!(path, PathBuf::from("/tmp/c.toml"));
        let path = config_path_from(args(&["vitrail", "-psn_0_12345", "--background"]), None);
        assert_eq!(path, config::default_path());
    }

    #[test]
    fn config_path_falls_back_to_env_then_default() {
        let path = config_path_from(args(&["vitrail"]), Some("/tmp/env.toml".into()));
        assert_eq!(path, PathBuf::from("/tmp/env.toml"));
        assert_eq!(
            config_path_from(args(&["vitrail"]), Some(OsString::new())),
            config::default_path()
        );
        assert_eq!(
            config_path_from(args(&["vitrail"]), None),
            config::default_path()
        );
    }

    #[test]
    fn config_path_expands_tilde() {
        let path = config_path_from(args(&["vitrail", "~/vitrail.toml"]), None);
        assert!(!path.to_string_lossy().starts_with('~'));
        assert!(path.ends_with("vitrail.toml"));
    }
}
