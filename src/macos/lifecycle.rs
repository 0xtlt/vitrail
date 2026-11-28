//! App lifecycle: activation policy, main-thread dispatch, system observers,
//! and wiring the engine to the bridge.

use crate::config::DisplaySetup;
use crate::state::{AppBridge, RunningAppInfo};

/// Runs `f` on the main thread (asynchronously).
pub fn on_main(f: impl FnOnce() + Send + 'static) {
    dispatch2::DispatchQueue::main().exec_async(f);
}

/// Whether the caller is on the main thread.
pub fn is_main_thread() -> bool {
    unsafe extern "C" {
        fn pthread_main_np() -> libc::c_int;
    }
    unsafe { pthread_main_np() != 0 }
}

/// Menu-bar app: no Dock icon (`NSApplicationActivationPolicyAccessory`).
pub fn set_accessory_policy() {
    // STUB
}

/// Shows the Dock icon while the configurator is open (`Regular`), or hides it.
pub fn set_dock_icon_visible(visible: bool) {
    // STUB
    let _ = visible;
}

/// Calls `f` when displays are added, removed or rearranged (main thread).
pub fn observe_screen_changes(f: impl Fn(DisplaySetup) + Send + Sync + 'static) {
    // STUB: NSApplicationDidChangeScreenParametersNotification
    let _ = f;
}

/// Calls `f` when apps launch or quit (main thread).
pub fn observe_running_apps(f: impl Fn(Vec<RunningAppInfo>) + Send + Sync + 'static) {
    // STUB: NSWorkspace didLaunch/didTerminate notifications
    let _ = f;
}

/// Starts the engine: installs the bridge's command handler, status bar,
/// hotkeys, HUD and observers. Called once from `crate::run` (main thread).
pub fn start(bridge: &AppBridge) {
    // STUB
    let _ = bridge;
}

/// Quits the app.
pub fn quit() {
    // STUB: NSApp.terminate
    std::process::exit(0);
}
