//! The native macOS engine. Wave 1 ships the public signatures with no-op
//! bodies (marked `STUB`) so the crate compiles; each submodule's owner
//! fills in the body without changing the signature.
//!
//! Threading: everything that touches AppKit / Accessibility runs on the main
//! thread; use [`lifecycle::on_main`] from other threads.

pub mod accessibility;
pub mod apps;
pub mod feedback;
pub mod hotkeys;
pub mod hud;
pub mod lifecycle;
pub mod login_item;
pub mod permission_guide;
pub mod screens;
pub mod single_instance;
pub mod status_bar;
pub mod window_manager;
