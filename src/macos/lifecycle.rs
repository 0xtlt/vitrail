//! App lifecycle: activation policy, main-thread dispatch, system observers,
//! and wiring the engine to the bridge.
//!
//! Every [`PlatformCommand`] is handled asynchronously on the main thread by
//! the engine (status bar, hotkeys, HUD, configurator window), which lives
//! in a main-thread `thread_local`. Listeners never touch the engine
//! synchronously; they schedule work on the main queue instead, so nothing
//! re-enters it.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSPanel, NSWindow,
    NSWindowDelegate, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSNotification, NSNotificationCenter, NSNotificationName, NSObject, NSOperationQueue,
    NSSize, NSString, NSURL,
};

use super::feedback::{self, Cue};
use super::hotkeys::{self, HotkeyManager};
use super::hud::HudController;
use super::status_bar::StatusBar;
use super::{
    accessibility, apps, login_item, permission_guide, screens, single_instance, window_manager,
};
use crate::config::{Config, DisplaySetup};
use crate::hud_model::{HudToast, HudToastKind};
use crate::state::{
    AppBridge, AppState, PermissionState, PlatformCommand, PlatformEvent, RunningAppInfo,
};
use crate::{serializer, updater};

/// Runs `f` on the main thread (asynchronously).
pub fn on_main(f: impl FnOnce() + Send + 'static) {
    dispatch2::DispatchQueue::main().exec_async(f);
}

/// Runs `f` on the main thread after `delay`.
pub fn on_main_after(delay: Duration, f: impl FnOnce() + Send + 'static) {
    match dispatch2::DispatchTime::try_from(delay) {
        Ok(when) => {
            if dispatch2::DispatchQueue::main().after(when, f).is_err() {
                eprintln!("[vitrail] could not schedule delayed work");
            }
        }
        Err(()) => on_main(f),
    }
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
    set_dock_icon_visible(false);
}

/// Shows the Dock icon while the configurator is open (`Regular`), or hides it.
pub fn set_dock_icon_visible(visible: bool) {
    let Some(mtm) = MainThreadMarker::new() else {
        on_main(move || set_dock_icon_visible(visible));
        return;
    };
    let policy = if visible {
        NSApplicationActivationPolicy::Regular
    } else {
        NSApplicationActivationPolicy::Accessory
    };
    let app = NSApplication::sharedApplication(mtm);
    if app.activationPolicy() != policy {
        app.setActivationPolicy(policy);
    }
}

// MARK: - Observers

thread_local! {
    /// Notification observer tokens (kept for the process lifetime).
    static OBSERVERS: RefCell<Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>> =
        const { RefCell::new(Vec::new()) };
}

fn observe(center: &NSNotificationCenter, names: &[&NSNotificationName], f: impl Fn() + 'static) {
    let f = std::rc::Rc::new(f);
    for name in names {
        let f = f.clone();
        let block = RcBlock::new(move |_note: NonNull<NSNotification>| f());
        // SAFETY: the block only runs on the main queue; the center retains it.
        let token = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(name),
                None,
                Some(&NSOperationQueue::mainQueue()),
                &block,
            )
        };
        OBSERVERS.with(|o| o.borrow_mut().push(token));
    }
}

/// Calls `f` when displays are added, removed or rearranged (main thread).
pub fn observe_screen_changes(f: impl Fn(DisplaySetup) + Send + Sync + 'static) {
    if !is_main_thread() {
        on_main(move || observe_screen_changes(f));
        return;
    }
    let last = RefCell::new(None::<String>);
    // SAFETY: AppKit's notification name constant.
    let name = unsafe { objc2_app_kit::NSApplicationDidChangeScreenParametersNotification };
    observe(&NSNotificationCenter::defaultCenter(), &[name], move || {
        let setup = screens::current_display_setup();
        let signature = setup.signature();
        // The notification often fires several times per change.
        if last.borrow().as_deref() != Some(signature.as_str()) {
            *last.borrow_mut() = Some(signature);
            f(setup);
        }
    });
}

/// Calls `f` when apps launch or quit (main thread).
pub fn observe_running_apps(f: impl Fn(Vec<RunningAppInfo>) + Send + Sync + 'static) {
    if !is_main_thread() {
        on_main(move || observe_running_apps(f));
        return;
    }
    // SAFETY: AppKit's notification name constants.
    let names = unsafe {
        [
            objc2_app_kit::NSWorkspaceDidLaunchApplicationNotification,
            objc2_app_kit::NSWorkspaceDidTerminateApplicationNotification,
            objc2_app_kit::NSWorkspaceDidActivateApplicationNotification,
            objc2_app_kit::NSWorkspaceDidHideApplicationNotification,
            objc2_app_kit::NSWorkspaceDidUnhideApplicationNotification,
        ]
    };
    let last = RefCell::new(None::<Vec<RunningAppInfo>>);
    observe(
        &NSWorkspace::sharedWorkspace().notificationCenter(),
        &names,
        move || {
            let apps = apps::running_apps();
            if last.borrow().as_ref() != Some(&apps) {
                *last.borrow_mut() = Some(apps.clone());
                f(apps);
            }
        },
    );
}

// MARK: - Window delegate proxy

struct ProxyIvars {
    /// Prism's own window delegate: everything but closing goes to it.
    original: Option<Retained<AnyObject>>,
}

define_class!(
    /// Stands in for Prism's window delegate so closing the configurator
    /// hides it (Vitrail keeps running in the menu bar) instead of quitting.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "VitrailWindowDelegateProxy"]
    #[ivars = ProxyIvars]
    struct WindowProxy;

    unsafe impl NSObjectProtocol for WindowProxy {}

    unsafe impl NSWindowDelegate for WindowProxy {
        #[unsafe(method(windowShouldClose:))]
        fn window_should_close(&self, window: &NSWindow) -> bool {
            // Prism may ask first (unsaved changes); it closes the window
            // itself afterwards, which lands in `windowWillClose:`.
            let allowed = match &self.ivars().original {
                Some(original) if responds(original, objc2::sel!(windowShouldClose:)) => {
                    let ok: Bool = unsafe { msg_send![&**original, windowShouldClose: window] };
                    ok.as_bool()
                }
                _ => true,
            };
            if allowed {
                hide_configurator(window);
            }
            false
        }

        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &NSNotification) {
            // Prism terminates the app here; a menu-bar app stays alive.
            set_dock_icon_visible(false);
        }
    }

    impl WindowProxy {
        #[unsafe(method(respondsToSelector:))]
        fn responds_to_selector(&self, selector: Sel) -> bool {
            let own: Bool = unsafe { msg_send![super(self), respondsToSelector: selector] };
            own.as_bool()
                || self
                    .ivars()
                    .original
                    .as_ref()
                    .is_some_and(|o| responds(o, selector))
        }

        #[unsafe(method(forwardingTargetForSelector:))]
        fn forwarding_target_for_selector(&self, selector: Sel) -> *mut AnyObject {
            match &self.ivars().original {
                Some(original) if responds(original, selector) => {
                    Retained::as_ptr(original).cast_mut()
                }
                _ => unsafe { msg_send![super(self), forwardingTargetForSelector: selector] },
            }
        }
    }
);

fn responds(object: &AnyObject, selector: Sel) -> bool {
    let yes: Bool = unsafe { msg_send![object, respondsToSelector: selector] };
    yes.as_bool()
}

impl WindowProxy {
    fn new(mtm: MainThreadMarker, original: Option<Retained<AnyObject>>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ProxyIvars { original });
        unsafe { msg_send![super(this), init] }
    }
}

// MARK: - App delegate (Dock reopen)

struct AppDelegateIvars {
    bridge: AppBridge,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "VitrailAppDelegate"]
    #[ivars = AppDelegateIvars]
    struct AppDelegate;

    unsafe impl NSObjectProtocol for AppDelegate {}

    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn should_handle_reopen(&self, _app: &NSApplication, _visible: bool) -> bool {
            self.ivars().bridge.send(PlatformCommand::ShowConfigurator);
            false
        }

        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn should_terminate_after_last_window(&self, _app: &NSApplication) -> bool {
            false
        }
    }
);

impl AppDelegate {
    fn new(mtm: MainThreadMarker, bridge: AppBridge) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(AppDelegateIvars { bridge });
        unsafe { msg_send![super(this), init] }
    }
}

// MARK: - Engine

struct Engine {
    mtm: MainThreadMarker,
    bridge: AppBridge,
    status_bar: StatusBar,
    hotkeys: HotkeyManager,
    hud: HudController,
    window: Option<Retained<NSWindow>>,
    window_proxy: Option<Retained<WindowProxy>>,
    _app_delegate: Retained<AppDelegate>,
    /// Bumped on every HUD show; a pending auto-hide only fires if unchanged.
    hud_generation: u64,
    /// Shown with `ShowHud`: no auto-hide.
    hud_pinned: bool,
}

thread_local! {
    static ENGINE: RefCell<Option<Engine>> = const { RefCell::new(None) };
    static POLLING_ACCESSIBILITY: Cell<bool> = const { Cell::new(false) };
}

/// Runs `f` with the engine; `None` if not started or busy.
fn with_engine<R>(f: impl FnOnce(&mut Engine) -> R) -> Option<R> {
    ENGINE.with(|cell| {
        let mut guard = cell.try_borrow_mut().ok()?;
        guard.as_mut().map(f)
    })
}

fn engine_busy() -> bool {
    ENGINE.with(|cell| cell.try_borrow_mut().is_err())
}

/// Starts the engine: installs the bridge's command handler, status bar,
/// hotkeys, HUD and observers. Called once from `crate::run` (main thread).
pub fn start(bridge: &AppBridge) {
    let Some(mtm) = MainThreadMarker::new() else {
        eprintln!("[vitrail] lifecycle::start must run on the main thread");
        return;
    };
    if ENGINE.with(|e| e.borrow().is_some()) {
        return;
    }

    // Live system state first, so the first menu / HUD are right.
    let setup = screens::current_display_setup();
    if bridge.with_state(|s| s.status.current_setup != setup) {
        bridge.emit(PlatformEvent::DisplaysChanged(setup));
    }
    bridge.emit(PlatformEvent::PermissionChanged(
        accessibility::permission_state(),
    ));
    bridge.emit(PlatformEvent::LaunchAtLoginChanged(login_item::is_enabled()));
    bridge.emit(PlatformEvent::RunningAppsChanged(apps::running_apps()));

    let app_delegate = AppDelegate::new(mtm, bridge.clone());
    NSApplication::sharedApplication(mtm)
        .setDelegate(Some(ProtocolObject::from_ref(&*app_delegate)));

    let mut engine = Engine {
        mtm,
        bridge: bridge.clone(),
        status_bar: StatusBar::install(bridge.clone()),
        hotkeys: HotkeyManager::new(),
        hud: HudController::new(bridge.clone()),
        window: None,
        window_proxy: None,
        _app_delegate: app_delegate,
        hud_generation: 0,
        hud_pinned: false,
    };
    let config = bridge.with_state(|s| s.config.clone());
    register_hotkeys(&mut engine, &config);
    ENGINE.with(|e| *e.borrow_mut() = Some(engine));

    // Menu and HUD follow every state change (coalesced, main thread).
    bridge.subscribe(|event, _state| {
        if needs_refresh(event) {
            schedule_refresh();
        }
    });

    let handler_bridge = bridge.clone();
    bridge.set_command_handler(move |command| {
        let bridge = handler_bridge.clone();
        on_main(move || run_command(&bridge, command));
    });

    let screens_bridge = bridge.clone();
    observe_screen_changes(move |setup| {
        if screens_bridge.with_state(|s| s.status.current_setup != setup) {
            screens_bridge.emit(PlatformEvent::DisplaysChanged(setup));
        }
    });
    let apps_bridge = bridge.clone();
    observe_running_apps(move |apps| {
        if apps_bridge.with_state(|s| s.running_apps != apps) {
            apps_bridge.emit(PlatformEvent::RunningAppsChanged(apps));
        }
    });
    // Coming back to Vitrail (e.g. from System Settings): re-check access.
    let active_bridge = bridge.clone();
    // SAFETY: AppKit's notification name constant.
    let did_become_active = unsafe { objc2_app_kit::NSApplicationDidBecomeActiveNotification };
    observe(
        &NSNotificationCenter::defaultCenter(),
        &[did_become_active],
        move || refresh_permission(&active_bridge),
    );
    let reopen_bridge = bridge.clone();
    single_instance::observe_reopen_notification(move || {
        reopen_bridge.send(PlatformCommand::ShowConfigurator)
    });

    let update_bridge = bridge.clone();
    updater::check_for_update(move |release| {
        on_main(move || update_bridge.emit(PlatformEvent::UpdateAvailable(release)));
    });

    // Prism creates its window inside `run()`: take it over once the run
    // loop is going.
    let window_bridge = bridge.clone();
    on_main(move || install_window_proxy(window_bridge, 0));
}

/// Quits the app.
pub fn quit() {
    match MainThreadMarker::new() {
        Some(mtm) => {
            hotkeys::stop_recording();
            permission_guide::close();
            with_engine(|e| e.hotkeys.unregister_all());
            NSApplication::sharedApplication(mtm).terminate(None);
        }
        None => on_main(quit),
    }
}

// MARK: - Refresh

fn needs_refresh(event: &PlatformEvent) -> bool {
    matches!(
        event,
        PlatformEvent::ConfigLoaded(_)
            | PlatformEvent::ConfigSaved { .. }
            | PlatformEvent::DisplaysChanged(_)
            | PlatformEvent::PermissionChanged(_)
            | PlatformEvent::HotkeysRegistered(_)
            | PlatformEvent::LayoutApplied(_)
            | PlatformEvent::LaunchAtLoginChanged(_)
            | PlatformEvent::UpdateAvailable(_)
    )
}

static REFRESH_PENDING: AtomicBool = AtomicBool::new(false);

fn schedule_refresh() {
    if REFRESH_PENDING.swap(true, Ordering::SeqCst) {
        return;
    }
    on_main(|| {
        if engine_busy() {
            REFRESH_PENDING.store(false, Ordering::SeqCst);
            schedule_refresh();
            return;
        }
        REFRESH_PENDING.store(false, Ordering::SeqCst);
        with_engine(|engine| {
            let state = engine.bridge.snapshot();
            engine.status_bar.rebuild(&state);
            if engine.hud.is_visible() {
                engine.hud.update(&state.hud);
            }
        });
    });
}

// MARK: - Commands

fn run_command(bridge: &AppBridge, command: PlatformCommand) {
    if matches!(command, PlatformCommand::Quit) {
        quit();
        return;
    }
    if engine_busy() {
        // Re-entered from a nested run loop: try again on the next turn.
        let bridge = bridge.clone();
        on_main(move || run_command(&bridge, command));
        return;
    }
    let handled = with_engine(|engine| handle(engine, command));
    if handled.is_none() {
        eprintln!("[vitrail] engine not started; command dropped");
    }
}

fn handle(engine: &mut Engine, command: PlatformCommand) {
    let bridge = engine.bridge.clone();
    match command {
        PlatformCommand::ApplyLayout { index } => apply_layout(engine, index, false),
        PlatformCommand::ReloadConfig => reload_config(engine),
        PlatformCommand::SaveConfig(config) => save_config(engine, config),
        PlatformCommand::WriteStarterConfig { preset, apps } => {
            let (path, setup) = bridge
                .with_state(|s| (s.status.config_path.clone(), s.status.current_setup.clone()));
            match Config::write_starter_config_with_apps(&path, &setup, preset, &apps) {
                Ok(config) => {
                    bridge.emit(PlatformEvent::ConfigSaved {
                        config: config.clone(),
                        path,
                    });
                    register_hotkeys(engine, &config);
                    feedback::cue(Cue::Complete, config.hud.sounds);
                    toast(engine, HudToastKind::Applied, "You're all set", None);
                }
                Err(err) => report_error(engine, "Could not write the config", &err.to_string()),
            }
        }
        PlatformCommand::OpenConfigFile => {
            let path = bridge.with_state(|s| s.status.config_path.clone());
            match Config::ensure_file_exists(&path) {
                Ok(path) => open_in_editor(&path),
                Err(err) => report_error(engine, "Could not create the config", &err.to_string()),
            }
        }
        PlatformCommand::RevealConfigFile => {
            let path = bridge.with_state(|s| s.status.config_path.clone());
            match Config::ensure_file_exists(&path) {
                Ok(path) => {
                    let url = file_url(&path);
                    NSWorkspace::sharedWorkspace()
                        .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
                }
                Err(err) => report_error(engine, "Could not create the config", &err.to_string()),
            }
        }
        PlatformCommand::RequestAccessibility => {
            if accessibility::request_access(true) {
                bridge.emit(PlatformEvent::PermissionChanged(PermissionState::Granted));
            } else {
                bridge.emit(PlatformEvent::PermissionChanged(PermissionState::Denied));
                poll_accessibility(&bridge);
            }
        }
        PlatformCommand::OpenAccessibilitySettings => {
            accessibility::open_settings();
            if !accessibility::is_trusted() {
                // Floats over System Settings: drag Vitrail into the list
                // (or the `+` steps on macOS 27.3+).
                permission_guide::show();
            }
            refresh_permission(&bridge);
            poll_accessibility(&bridge);
        }
        PlatformCommand::SetLaunchAtLogin(enabled) => {
            if let Err(err) = login_item::set_enabled(enabled) {
                bridge.emit(PlatformEvent::Error(err.clone()));
                toast(engine, HudToastKind::Warning, "Launch at login", Some(err));
            }
            bridge.emit(PlatformEvent::LaunchAtLoginChanged(login_item::is_enabled()));
        }
        PlatformCommand::PauseHotkeys => {
            engine.hotkeys.pause();
            bridge.emit(PlatformEvent::HotkeysPaused(true));
        }
        PlatformCommand::ResumeHotkeys => {
            engine.hotkeys.resume();
            bridge.emit(PlatformEvent::HotkeysPaused(false));
        }
        PlatformCommand::RefreshRunningApps => {
            bridge.emit(PlatformEvent::RunningAppsChanged(apps::running_apps()));
        }
        PlatformCommand::RefreshDisplays => {
            bridge.emit(PlatformEvent::DisplaysChanged(
                screens::current_display_setup(),
            ));
        }
        PlatformCommand::CheckForUpdates => {
            let bridge = bridge.clone();
            updater::check_for_update(move |release| {
                on_main(move || {
                    let up_to_date = release.is_none();
                    bridge.emit(PlatformEvent::UpdateAvailable(release));
                    if up_to_date {
                        bridge.toast(
                            HudToastKind::Info,
                            "Vitrail is up to date",
                            Some(format!("v{}", updater::CURRENT_VERSION)),
                        );
                    }
                });
            });
        }
        PlatformCommand::BrewUpgrade => {
            if let Err(err) = updater::brew_upgrade() {
                report_error(engine, "Could not run brew upgrade", &err.to_string());
            }
        }
        PlatformCommand::OpenUrl(url) => open_url(&url),
        PlatformCommand::ShowConfigurator => show_configurator(engine),
        PlatformCommand::RunSetupTour => {
            show_configurator(engine);
            bridge.emit(PlatformEvent::SetupTourRequested);
        }
        PlatformCommand::ShowHud { highlight } => {
            let mut snapshot = bridge.with_state(|s| s.hud.clone());
            if highlight.is_some() {
                snapshot.highlighted = highlight.filter(|&i| i < snapshot.layouts.len());
            }
            engine.hud_pinned = true;
            show_hud(engine, snapshot);
        }
        PlatformCommand::HideHud => {
            engine.hud_pinned = false;
            hide_hud(engine);
        }
        PlatformCommand::StartHotkeyRecording => {
            engine.hotkeys.pause();
            bridge.emit(PlatformEvent::HotkeysPaused(true));
            let recorder_bridge = bridge.clone();
            hotkeys::start_recording(move |hotkey| {
                let sounds = recorder_bridge.with_state(|s| s.config.hud.sounds);
                if hotkey.is_some() {
                    feedback::play(feedback::FeedbackKind::Recorded, sounds);
                }
                recorder_bridge.emit(PlatformEvent::HotkeyRecorded(hotkey));
                recorder_bridge.send(PlatformCommand::ResumeHotkeys);
            });
        }
        PlatformCommand::StopHotkeyRecording => {
            hotkeys::stop_recording();
            engine.hotkeys.resume();
            bridge.emit(PlatformEvent::HotkeysPaused(false));
        }
        PlatformCommand::Quit => quit(),
    }
}

fn register_hotkeys(engine: &mut Engine, config: &Config) {
    let bridge = engine.bridge.clone();
    let callback: hotkeys::HotkeyCallback =
        Arc::new(move |index| bridge.send(PlatformCommand::ApplyLayout { index }));
    let report = engine.hotkeys.register(&config.layouts, callback);
    for hotkey in &report.invalid {
        eprintln!("[vitrail] hotkey not registered: {hotkey}");
    }
    engine.bridge.emit(PlatformEvent::HotkeysRegistered(report));
}

fn reload_config(engine: &mut Engine) {
    let bridge = engine.bridge.clone();
    let path = bridge.with_state(|s| s.status.config_path.clone());
    let setup = screens::current_display_setup();
    if bridge.with_state(|s| s.status.current_setup != setup) {
        bridge.emit(PlatformEvent::DisplaysChanged(setup.clone()));
    }
    let load = Config::load_or_default(&path, &setup);
    let config = load.config.clone();
    let warning = load.parse_warning.clone();
    bridge.emit(PlatformEvent::ConfigLoaded(load));
    register_hotkeys(engine, &config);
    match warning {
        Some(warning) => {
            let first = warning.lines().next().unwrap_or_default().to_string();
            toast(
                engine,
                HudToastKind::Warning,
                "Config reloaded with warnings",
                Some(first),
            );
        }
        None => {
            let count = config.layouts.len();
            let message = format!("{count} layout{}", if count == 1 { "" } else { "s" });
            toast(engine, HudToastKind::Info, "Config reloaded", Some(message));
        }
    }
}

fn save_config(engine: &mut Engine, config: Config) {
    let bridge = engine.bridge.clone();
    let path = bridge.with_state(|s| s.status.config_path.clone());
    match serializer::save(&config, &path) {
        Ok(()) => {
            bridge.emit(PlatformEvent::ConfigSaved {
                config: config.clone(),
                path,
            });
            register_hotkeys(engine, &config);
            feedback::cue(Cue::Saved, config.hud.sounds);
            toast(engine, HudToastKind::Info, "Saved", None);
        }
        Err(err) => report_error(engine, "Could not save the config", &err.to_string()),
    }
}

// MARK: - Applying layouts

fn apply_layout(engine: &mut Engine, index: usize, follow_up: bool) {
    let bridge = engine.bridge.clone();
    let state: AppState = bridge.snapshot();
    let sounds = state.config.hud.sounds;
    let Some(layout) = state.config.layouts.get(index).cloned() else {
        return;
    };

    if !accessibility::is_trusted() {
        bridge.emit(PlatformEvent::PermissionChanged(PermissionState::Denied));
        feedback::cue(Cue::Warning, sounds);
        toast(
            engine,
            HudToastKind::Warning,
            "Vitrail needs access to move windows",
            Some(format!(
                "Enable Vitrail in Privacy & Security → {}",
                accessibility::privacy_list_name()
            )),
        );
        accessibility::request_access(true);
        poll_accessibility(&bridge);
        return;
    }

    let setup = screens::current_display_setup();
    if setup != state.status.current_setup {
        bridge.emit(PlatformEvent::DisplaysChanged(setup.clone()));
    }
    let report = window_manager::apply_layout(
        index,
        &layout,
        &setup,
        state.config.spacing,
        state.config.hide_others,
    );
    if state.config.hide_others
        && report.variant_name.is_some()
        && !layout.matching_variant(&setup).is_some_and(|v| {
            v.windows
                .iter()
                .any(|w| apps::normalize(&w.app) == "vitrail")
        })
        && let Some(window) = engine.window.as_ref().filter(|w| w.isVisible())
    {
        hide_configurator(window);
    }
    bridge.emit(PlatformEvent::LayoutApplied(report.clone()));

    // Apps that were just launched get their windows placed once they're up.
    if !follow_up && !report.launched.is_empty() {
        on_main_after(Duration::from_millis(1500), move || {
            with_engine(|engine| apply_layout(engine, index, true));
        });
    }

    let (kind, title, message) = if report.variant_name.is_none() {
        (
            HudToastKind::Warning,
            format!("{} isn't set up for these displays", layout.name),
            Some(setup.short_name()),
        )
    } else if !report.missing.is_empty() {
        (
            HudToastKind::Warning,
            layout.name.clone(),
            Some(format!("Not found: {}", report.missing.join(", "))),
        )
    } else if !report.errors.is_empty() {
        (
            HudToastKind::Warning,
            layout.name.clone(),
            report.errors.first().cloned(),
        )
    } else if !report.launched.is_empty() && !follow_up {
        (
            HudToastKind::Info,
            layout.name.clone(),
            Some(format!("Opening {}…", report.launched.join(", "))),
        )
    } else {
        (
            HudToastKind::Applied,
            layout.name.clone(),
            report.variant_name.clone(),
        )
    };
    let ok = kind == HudToastKind::Applied || kind == HudToastKind::Info;
    feedback::cue(if ok { Cue::Applied } else { Cue::Warning }, sounds);

    if state.config.hud.enabled {
        let snapshot = bridge.with_state(|s| s.hud.clone());
        flash_hud(engine, snapshot);
    }
    toast(engine, kind, title, message);
}

// MARK: - HUD

fn show_hud(engine: &mut Engine, mut snapshot: crate::hud_model::HudSnapshot) {
    engine.hud_generation += 1;
    snapshot.visible = true;
    engine.hud.show(&snapshot);
    if !engine.bridge.with_state(|s| s.hud.visible) {
        engine
            .bridge
            .emit(PlatformEvent::HudVisibilityChanged(true));
    }
}

fn hide_hud(engine: &mut Engine) {
    engine.hud.hide();
    if engine.bridge.with_state(|s| s.hud.visible) {
        engine
            .bridge
            .emit(PlatformEvent::HudVisibilityChanged(false));
    }
}

/// Shows the HUD briefly (unless it is pinned open).
fn flash_hud(engine: &mut Engine, snapshot: crate::hud_model::HudSnapshot) {
    if engine.hud_pinned {
        engine.hud.update(&snapshot);
        return;
    }
    show_hud(engine, snapshot);
    let generation = engine.hud_generation;
    on_main_after(Duration::from_millis(1400), move || {
        with_engine(|engine| {
            if engine.hud_generation == generation && !engine.hud_pinned {
                hide_hud(engine);
            }
        });
    });
}

/// Emits a toast and shows it in the HUD (always for problems; for
/// confirmations only when the HUD is enabled).
fn toast(
    engine: &mut Engine,
    kind: HudToastKind,
    title: impl Into<String>,
    message: Option<String>,
) {
    let mut toast: HudToast = engine.bridge.update(|s| s.make_toast(kind, title));
    toast.message = message;
    engine.bridge.emit(PlatformEvent::Toast(toast.clone()));
    let hud_enabled = engine.bridge.with_state(|s| s.config.hud.enabled);
    if hud_enabled || matches!(kind, HudToastKind::Warning | HudToastKind::Error) {
        engine.hud.toast(&toast);
    }
}

fn report_error(engine: &mut Engine, title: &str, detail: &str) {
    eprintln!("[vitrail] {title}: {detail}");
    engine
        .bridge
        .emit(PlatformEvent::Error(format!("{title}: {detail}")));
    let sounds = engine.bridge.with_state(|s| s.config.hud.sounds);
    feedback::cue(Cue::Error, sounds);
    toast(engine, HudToastKind::Error, title, Some(detail.to_string()));
}

// MARK: - Accessibility polling

fn refresh_permission(bridge: &AppBridge) {
    let now = accessibility::permission_state();
    if now == PermissionState::Granted && permission_guide::is_open() {
        // Let the poll celebrate it (sound, toast, window back to front).
        poll_accessibility(bridge);
        return;
    }
    if bridge.with_state(|s| s.status.accessibility != now) {
        bridge.emit(PlatformEvent::PermissionChanged(now));
    }
}

/// Checks every 750 ms (for up to 10 minutes) until the user grants access,
/// then reports it.
fn poll_accessibility(bridge: &AppBridge) {
    if POLLING_ACCESSIBILITY.with(|p| p.replace(true)) {
        return;
    }
    poll_tick(bridge.clone(), 0);
}

fn poll_tick(bridge: AppBridge, tick: u32) {
    const MAX_TICKS: u32 = 800;
    if accessibility::is_trusted() {
        POLLING_ACCESSIBILITY.with(|p| p.set(false));
        // The guide may have closed itself already (it checks more often).
        let from_guide = permission_guide::take_granted_while_open() || permission_guide::is_open();
        permission_guide::close();
        if bridge.with_state(|s| s.status.accessibility != PermissionState::Granted) {
            let sounds = bridge.with_state(|s| s.config.hud.sounds);
            feedback::cue(Cue::Complete, sounds);
            if from_guide {
                bring_configurator_back();
            }
            bridge.emit(PlatformEvent::PermissionChanged(PermissionState::Granted));
            let title = "Accessibility access granted";
            let message = Some("Vitrail can now arrange your windows".to_string());
            let shown =
                with_engine(|engine| toast(engine, HudToastKind::Applied, title, message.clone()));
            if shown.is_none() {
                bridge.toast(HudToastKind::Applied, title, message);
            }
        }
        return;
    }
    if tick >= MAX_TICKS {
        POLLING_ACCESSIBILITY.with(|p| p.set(false));
        return;
    }
    on_main_after(Duration::from_millis(750), move || {
        poll_tick(bridge, tick + 1)
    });
}

// MARK: - Configurator window

fn find_prism_window(mtm: MainThreadMarker) -> Option<Retained<NSWindow>> {
    let windows = NSApplication::sharedApplication(mtm).windows();
    let candidates: Vec<Retained<NSWindow>> = windows
        .iter()
        .filter(|w| !w.isKindOfClass(NSPanel::class()) && w.canBecomeMainWindow())
        .collect();
    candidates
        .iter()
        .find(|w| w.title().to_string() == "Vitrail")
        .or(candidates.first())
        .cloned()
}

fn launched_in_background() -> bool {
    std::env::args().any(|a| a == "--background")
        || std::env::var_os("VITRAIL_BACKGROUND").is_some_and(|v| v == "1")
}

fn install_window_proxy(bridge: AppBridge, attempt: u32) {
    if engine_busy() {
        on_main(move || install_window_proxy(bridge, attempt));
        return;
    }
    let installed = with_engine(|engine| {
        if engine.window_proxy.is_some() {
            return true;
        }
        let Some(window) = find_prism_window(engine.mtm) else {
            return false;
        };
        let original: Option<Retained<AnyObject>> = window
            .delegate()
            .map(|d| unsafe { Retained::cast_unchecked(d) });
        let proxy = WindowProxy::new(engine.mtm, original);
        window.setDelegate(Some(ProtocolObject::from_ref(&*proxy)));
        let (min_w, min_h) = crate::ui::WINDOW_MIN_SIZE;
        window.setMinSize(NSSize::new(f64::from(min_w), f64::from(min_h)));
        engine.window = Some(window.clone());
        engine.window_proxy = Some(proxy);

        // First launch or missing permission: keep the configurator (and
        // its onboarding) up. A background launch with everything set up
        // starts quietly in the menu bar.
        let ready = bridge.with_state(|s| {
            s.status.config_existed && s.status.accessibility == PermissionState::Granted
        });
        if ready && launched_in_background() {
            hide_configurator(&window);
        } else if window.isVisible() {
            bridge.emit(PlatformEvent::ConfiguratorShown);
        }
        true
    });
    if installed == Some(false) && attempt < 50 {
        on_main_after(Duration::from_millis(100), move || {
            install_window_proxy(bridge, attempt + 1)
        });
    }
}

/// After access is granted from System Settings: brings the configurator
/// (with its setup tour) back to front, if it was open.
fn bring_configurator_back() {
    with_engine(|engine| {
        let visible = engine.window.as_ref().is_some_and(|w| w.isVisible());
        if visible {
            show_configurator(engine);
        }
    });
}

fn hide_configurator(window: &NSWindow) {
    window.orderOut(None);
    set_dock_icon_visible(false);
}

fn show_configurator(engine: &mut Engine) {
    if engine.window.is_none() {
        engine.window = find_prism_window(engine.mtm);
    }
    let Some(window) = engine.window.clone() else {
        return;
    };
    set_dock_icon_visible(true);
    window.makeKeyAndOrderFront(None);
    NSApplication::sharedApplication(engine.mtm).activate();
    engine.bridge.emit(PlatformEvent::ConfiguratorShown);
}

// MARK: - Opening things

fn file_url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

/// The default app for `.toml`, else the default text editor.
fn open_in_editor(path: &Path) {
    let workspace = NSWorkspace::sharedWorkspace();
    let url = file_url(path);
    let has_app = workspace.URLForApplicationToOpenURL(&url).is_some();
    if has_app && workspace.openURL(&url) {
        return;
    }
    let _ = std::process::Command::new("/usr/bin/open")
        .arg("-t")
        .arg(path)
        .spawn();
}

/// Opens web, mail and System Settings links (nothing else).
fn open_url(url: &str) {
    let allowed = [
        "https://",
        "http://",
        "mailto:",
        "x-apple.systempreferences:",
    ];
    if !allowed.iter().any(|p| url.starts_with(p)) {
        eprintln!("[vitrail] refusing to open {url}");
        return;
    }
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(url)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_follows_state_changing_events() {
        assert!(needs_refresh(&PlatformEvent::DisplaysChanged(
            DisplaySetup::default()
        )));
        assert!(needs_refresh(&PlatformEvent::PermissionChanged(
            PermissionState::Granted
        )));
        assert!(!needs_refresh(&PlatformEvent::HotkeyRecorded(None)));
        assert!(!needs_refresh(&PlatformEvent::ToastDismissed(1)));
    }

    #[test]
    fn main_thread_detection() {
        // `cargo test` runs tests off the main thread.
        assert!(!is_main_thread());
        assert!(!launched_in_background() || std::env::args().any(|a| a == "--background"));
    }
}
