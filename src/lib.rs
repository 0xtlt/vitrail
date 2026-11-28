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

use crate::config::Config;
use crate::state::{AppBridge, AppState};

/// Loads the config (never failing, issue #2) and builds the shared bridge.
pub fn bootstrap() -> AppBridge {
    #[cfg(target_os = "macos")]
    let setup = macos::screens::current_display_setup();
    #[cfg(not(target_os = "macos"))]
    let setup = config::DisplaySetup::default();

    let load = Config::load_or_default(&config::default_path(), &setup);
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
        .run(move |cx| ui::root(cx, bridge.clone()));
}
