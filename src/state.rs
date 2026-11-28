//! The contract between the Prism UI (`ui`), the native engine (`macos`) and
//! the floating HUD (`macos::hud`).
//!
//! * The UI and the menu bar send [`PlatformCommand`]s with
//!   [`AppBridge::send`]; the engine installs the handler
//!   ([`AppBridge::set_command_handler`]) or drains them
//!   ([`AppBridge::drain_commands`]).
//! * The engine reports with [`AppBridge::emit`]: the event is folded into the
//!   shared [`AppState`] ([`AppState::apply`]) and then given to every
//!   subscriber ([`AppBridge::subscribe`]).
//! * Anyone reads the current state with [`AppBridge::snapshot`] /
//!   [`AppBridge::with_state`].
//!
//! Handlers and listeners are called on the thread that sends/emits, with no
//! lock held, so they may call back into the bridge. AppKit work must happen
//! on the main thread (`macos::lifecycle::on_main`).

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use crate::config::{Config, ConfigLoadResult, DisplaySetup, StarterPreset};
use crate::hud_model::{HudSnapshot, HudToast, HudToastKind};
use crate::updater::Release;

/// The Accessibility permission (needed to move other apps' windows).
///
/// Note: `prism::prelude` also exports a `PermissionState`; import this one
/// explicitly (`use crate::state::PermissionState;`) — an explicit import wins
/// over the prelude's glob.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PermissionState {
    #[default]
    Unknown,
    Granted,
    Denied,
}

/// A running regular (Dock) app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunningAppInfo {
    /// Localized name, as matched against `WindowRule::app`.
    pub name: String,
    pub bundle_id: Option<String>,
    /// `/Applications/Slack.app`, for icons.
    pub bundle_path: Option<PathBuf>,
    pub pid: i32,
    /// Frontmost app.
    pub is_active: bool,
    pub is_hidden: bool,
}

/// How applying a layout went.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LayoutApplyReport {
    pub layout_index: usize,
    pub layout_name: String,
    /// `None` when the layout has no variant for the current display setup.
    pub variant_name: Option<String>,
    /// Apps whose windows were moved.
    pub placed: Vec<String>,
    /// Apps that are not running (and were launched, if they could be).
    pub launched: Vec<String>,
    /// Apps that are neither running nor launchable.
    pub missing: Vec<String>,
    /// Per-window failures (`"Slack: no window"`).
    pub errors: Vec<String>,
}

impl LayoutApplyReport {
    pub fn is_success(&self) -> bool {
        self.variant_name.is_some() && self.missing.is_empty() && self.errors.is_empty()
    }
}

/// What registering the layouts' global hotkeys did.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HotkeyRegistrationReport {
    /// `(layout index, hotkey)` that are live.
    pub registered: Vec<(usize, String)>,
    /// Hotkeys already used by an earlier layout.
    pub duplicates: Vec<String>,
    /// Hotkeys that do not parse, or the system refused.
    pub invalid: Vec<String>,
}

/// Everything the UI shows about the app's health.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AppStatus {
    pub accessibility: PermissionState,
    pub config_path: PathBuf,
    /// `false` → first launch: offer the starter presets.
    pub config_existed: bool,
    pub parse_warning: Option<String>,
    pub current_setup: DisplaySetup,
    pub launch_at_login: bool,
    pub hotkeys_paused: bool,
    pub hotkeys: HotkeyRegistrationReport,
    pub update_available: Option<Release>,
    pub is_homebrew: bool,
    pub last_apply: Option<LayoutApplyReport>,
}

/// The shared application state.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AppState {
    /// The config as loaded/saved (the configurator edits a copy and sends
    /// [`PlatformCommand::SaveConfig`]).
    pub config: Config,
    pub status: AppStatus,
    pub running_apps: Vec<RunningAppInfo>,
    pub hud: HudSnapshot,
    /// Source of [`HudToast::id`].
    pub next_toast_id: u64,
}

impl AppState {
    /// Initial state from the startup config load.
    pub fn from_load(load: ConfigLoadResult, setup: DisplaySetup) -> Self {
        let hud = HudSnapshot::from_config(&load.config, &setup);
        Self {
            config: load.config,
            status: AppStatus {
                config_path: load.path,
                config_existed: load.existed,
                parse_warning: load.parse_warning,
                current_setup: setup,
                is_homebrew: crate::updater::is_homebrew(),
                ..AppStatus::default()
            },
            running_apps: Vec::new(),
            hud,
            next_toast_id: 1,
        }
    }

    /// A toast with the next id.
    pub fn make_toast(&mut self, kind: HudToastKind, title: impl Into<String>) -> HudToast {
        let id = self.next_toast_id;
        self.next_toast_id += 1;
        HudToast::new(id, kind, title)
    }

    fn rebuild_hud(&mut self) {
        let mut hud = HudSnapshot::from_config(&self.config, &self.status.current_setup);
        hud.visible = self.hud.visible;
        hud.toast = self.hud.toast.take();
        hud.highlighted = self.hud.highlighted.filter(|&i| i < hud.layouts.len());
        self.hud = hud;
    }

    /// Folds an engine event into the state.
    pub fn apply(&mut self, event: &PlatformEvent) {
        match event {
            PlatformEvent::ConfigLoaded(load) => {
                self.config = load.config.clone();
                self.status.config_path = load.path.clone();
                self.status.config_existed = load.existed;
                self.status.parse_warning = load.parse_warning.clone();
                self.rebuild_hud();
            }
            PlatformEvent::ConfigSaved { config, path } => {
                self.config = config.clone();
                self.status.config_path = path.clone();
                self.status.config_existed = true;
                self.status.parse_warning = None;
                self.rebuild_hud();
            }
            PlatformEvent::DisplaysChanged(setup) => {
                self.status.current_setup = setup.clone();
                self.rebuild_hud();
            }
            PlatformEvent::RunningAppsChanged(apps) => self.running_apps = apps.clone(),
            PlatformEvent::PermissionChanged(state) => self.status.accessibility = *state,
            PlatformEvent::HotkeysRegistered(report) => self.status.hotkeys = report.clone(),
            PlatformEvent::HotkeysPaused(paused) => self.status.hotkeys_paused = *paused,
            PlatformEvent::LayoutApplied(report) => {
                self.hud.highlighted =
                    Some(report.layout_index).filter(|&i| i < self.hud.layouts.len());
                self.status.last_apply = Some(report.clone());
            }
            PlatformEvent::LaunchAtLoginChanged(enabled) => self.status.launch_at_login = *enabled,
            PlatformEvent::UpdateAvailable(release) => {
                self.status.update_available = release.clone()
            }
            PlatformEvent::HudVisibilityChanged(visible) => self.hud.visible = *visible,
            PlatformEvent::Toast(toast) => self.hud.toast = Some(toast.clone()),
            PlatformEvent::ToastDismissed(id) => {
                if self.hud.toast.as_ref().is_some_and(|t| t.id == *id) {
                    self.hud.toast = None;
                }
            }
            PlatformEvent::Error(_)
            | PlatformEvent::HotkeyRecorded(_)
            | PlatformEvent::ConfiguratorShown
            | PlatformEvent::SetupTourRequested => {}
        }
    }
}

/// UI / menu bar → engine.
#[derive(Debug, Clone, PartialEq)]
pub enum PlatformCommand {
    /// Apply `config.layouts[index]` on the current display setup.
    ApplyLayout {
        index: usize,
    },
    /// Re-read the config file (menu "Reload Config").
    ReloadConfig,
    /// Write this config to disk, then re-register hotkeys.
    SaveConfig(Config),
    /// Write a starter preset (first launch); `apps` fill its tiles first.
    WriteStarterConfig {
        preset: StarterPreset,
        apps: Vec<String>,
    },
    /// Create the file if needed (`Config::ensure_file_exists`) and open it in the default editor.
    OpenConfigFile,
    /// Show the config file in Finder.
    RevealConfigFile,
    /// Show the Accessibility prompt.
    RequestAccessibility,
    /// System Settings → Privacy & Security → Accessibility.
    OpenAccessibilitySettings,
    SetLaunchAtLogin(bool),
    /// Pause global hotkeys (while recording one in the configurator).
    PauseHotkeys,
    ResumeHotkeys,
    RefreshRunningApps,
    RefreshDisplays,
    CheckForUpdates,
    /// Run `brew upgrade vitrail` in Terminal.
    BrewUpgrade,
    OpenUrl(String),
    /// Bring the configurator window to the front.
    ShowConfigurator,
    /// Show the configurator and restart the setup tour (menu bar).
    RunSetupTour,
    /// Show the HUD (optionally highlighting a layout).
    ShowHud {
        highlight: Option<usize>,
    },
    HideHud,
    /// Start listening for a key combination for the hotkey field.
    StartHotkeyRecording,
    StopHotkeyRecording,
    Quit,
}

/// Engine → UI / HUD.
#[derive(Debug, Clone, PartialEq)]
pub enum PlatformEvent {
    ConfigLoaded(ConfigLoadResult),
    ConfigSaved {
        config: Config,
        path: PathBuf,
    },
    DisplaysChanged(DisplaySetup),
    RunningAppsChanged(Vec<RunningAppInfo>),
    PermissionChanged(PermissionState),
    HotkeysRegistered(HotkeyRegistrationReport),
    HotkeysPaused(bool),
    LayoutApplied(LayoutApplyReport),
    LaunchAtLoginChanged(bool),
    /// `None` = up to date.
    UpdateAvailable(Option<Release>),
    /// A recorded combination (`"alt+1"`), or `None` when cancelled.
    HotkeyRecorded(Option<String>),
    HudVisibilityChanged(bool),
    Toast(HudToast),
    ToastDismissed(u64),
    ConfiguratorShown,
    /// The user asked to run the setup tour again (menu bar).
    SetupTourRequested,
    /// Something failed that the user should hear about.
    Error(String),
}

type CommandHandler = Arc<dyn Fn(PlatformCommand) + Send + Sync>;
type Listener = Arc<dyn Fn(&PlatformEvent, &AppState) + Send + Sync>;

/// Returned by [`AppBridge::subscribe`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SubscriptionId(u64);

struct Inner {
    state: Mutex<AppState>,
    handler: Mutex<Option<CommandHandler>>,
    queue: Mutex<VecDeque<PlatformCommand>>,
    listeners: Mutex<Vec<(SubscriptionId, Listener)>>,
    next_subscription: AtomicU64,
    revision: AtomicU64,
}

/// Cheap to clone; every clone shares the same state.
#[derive(Clone)]
pub struct AppBridge {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for AppBridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppBridge")
            .field("revision", &self.revision())
            .finish_non_exhaustive()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panicking listener must not take the whole app down with it.
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl AppBridge {
    pub fn new(state: AppState) -> Self {
        Self {
            inner: Arc::new(Inner {
                state: Mutex::new(state),
                handler: Mutex::new(None),
                queue: Mutex::new(VecDeque::new()),
                listeners: Mutex::new(Vec::new()),
                next_subscription: AtomicU64::new(1),
                revision: AtomicU64::new(0),
            }),
        }
    }

    // MARK: Commands

    /// Sends a command to the engine: to its handler if installed, else queued.
    pub fn send(&self, command: PlatformCommand) {
        let handler = lock(&self.inner.handler).clone();
        match handler {
            Some(handler) => handler(command),
            None => lock(&self.inner.queue).push_back(command),
        }
    }

    /// Installs the engine's command handler, first replaying queued commands.
    pub fn set_command_handler(&self, handler: impl Fn(PlatformCommand) + Send + Sync + 'static) {
        let handler: CommandHandler = Arc::new(handler);
        for command in self.drain_commands() {
            handler(command);
        }
        *lock(&self.inner.handler) = Some(handler);
    }

    /// Takes the queued commands (when no handler is installed).
    pub fn drain_commands(&self) -> Vec<PlatformCommand> {
        lock(&self.inner.queue).drain(..).collect()
    }

    // MARK: Events

    /// Applies `event` to the state, then notifies every listener.
    pub fn emit(&self, event: PlatformEvent) {
        let state = {
            let mut state = lock(&self.inner.state);
            state.apply(&event);
            self.inner.revision.fetch_add(1, Ordering::SeqCst);
            state.clone()
        };
        let listeners: Vec<Listener> = lock(&self.inner.listeners)
            .iter()
            .map(|(_, l)| l.clone())
            .collect();
        for listener in listeners {
            listener(&event, &state);
        }
    }

    /// Calls `listener` after every [`emit`](Self::emit) with the event and the updated state.
    pub fn subscribe(
        &self,
        listener: impl Fn(&PlatformEvent, &AppState) + Send + Sync + 'static,
    ) -> SubscriptionId {
        let id = SubscriptionId(self.inner.next_subscription.fetch_add(1, Ordering::SeqCst));
        lock(&self.inner.listeners).push((id, Arc::new(listener)));
        id
    }

    pub fn unsubscribe(&self, id: SubscriptionId) {
        lock(&self.inner.listeners).retain(|(i, _)| *i != id);
    }

    // MARK: State

    /// A copy of the current state.
    pub fn snapshot(&self) -> AppState {
        lock(&self.inner.state).clone()
    }

    pub fn with_state<R>(&self, f: impl FnOnce(&AppState) -> R) -> R {
        f(&lock(&self.inner.state))
    }

    /// Mutates the state directly (no event, no listeners); bumps the revision.
    pub fn update<R>(&self, f: impl FnOnce(&mut AppState) -> R) -> R {
        let result = f(&mut lock(&self.inner.state));
        self.inner.revision.fetch_add(1, Ordering::SeqCst);
        result
    }

    /// Changes on every [`emit`](Self::emit) / [`update`](Self::update):
    /// a cheap way for a polling UI to know when to re-render.
    pub fn revision(&self) -> u64 {
        self.inner.revision.load(Ordering::SeqCst)
    }

    /// Emits a toast with the next id.
    pub fn toast(
        &self,
        kind: HudToastKind,
        title: impl Into<String>,
        message: Option<String>,
    ) -> u64 {
        let mut toast = self.update(|s| s.make_toast(kind, title));
        toast.message = message;
        let id = toast.id;
        self.emit(PlatformEvent::Toast(toast));
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::{EXAMPLE, desk_setup, macbook_setup};
    use std::path::Path;

    fn bridge() -> AppBridge {
        let load = Config::load_or_default(
            Path::new("/nonexistent/vitrail/config.toml"),
            &macbook_setup(),
        );
        AppBridge::new(AppState::from_load(load, macbook_setup()))
    }

    #[test]
    fn initial_state_from_missing_config() {
        let state = bridge().snapshot();
        assert!(!state.status.config_existed);
        assert_eq!(state.config, Config::default());
        assert!(state.hud.layouts.is_empty());
        assert_eq!(state.status.current_setup, macbook_setup());
    }

    #[test]
    fn commands_queue_until_a_handler_is_installed() {
        let bridge = bridge();
        bridge.send(PlatformCommand::ReloadConfig);
        bridge.send(PlatformCommand::ApplyLayout { index: 1 });
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        bridge.set_command_handler(move |c| sink.lock().unwrap().push(c));
        bridge.send(PlatformCommand::Quit);
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                PlatformCommand::ReloadConfig,
                PlatformCommand::ApplyLayout { index: 1 },
                PlatformCommand::Quit
            ]
        );
        assert!(bridge.drain_commands().is_empty());
    }

    #[test]
    fn events_update_state_and_reach_listeners() {
        let bridge = bridge();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        let id = bridge.subscribe(move |event, state| {
            sink.lock()
                .unwrap()
                .push((event.clone(), state.hud.layouts.len()));
        });

        let config = Config::parse(EXAMPLE, &macbook_setup());
        let start = bridge.revision();
        bridge.emit(PlatformEvent::ConfigSaved {
            config: config.clone(),
            path: "/tmp/c.toml".into(),
        });
        assert!(bridge.revision() > start);
        let state = bridge.snapshot();
        assert_eq!(state.config, config);
        assert!(state.status.config_existed);
        assert_eq!(state.hud.layouts.len(), 2);
        assert!(state.hud.layouts[1].available);

        bridge.emit(PlatformEvent::DisplaysChanged(desk_setup()));
        let state = bridge.snapshot();
        assert!(!state.hud.layouts[1].available, "work has no desk variant");
        assert_eq!(state.hud.display_setup_name, "Studio Display XDR + 1");

        bridge.emit(PlatformEvent::LayoutApplied(LayoutApplyReport {
            layout_index: 0,
            layout_name: "perso".into(),
            variant_name: Some("Desk".into()),
            placed: vec!["Slack".into()],
            ..Default::default()
        }));
        let state = bridge.snapshot();
        assert_eq!(state.hud.highlighted, Some(0));
        assert!(state.status.last_apply.unwrap().is_success());

        bridge.unsubscribe(id);
        bridge.emit(PlatformEvent::PermissionChanged(PermissionState::Granted));
        assert_eq!(
            bridge.snapshot().status.accessibility,
            PermissionState::Granted
        );
        assert_eq!(seen.lock().unwrap().len(), 3);
    }

    #[test]
    fn toasts_get_increasing_ids_and_dismiss() {
        let bridge = bridge();
        let a = bridge.toast(HudToastKind::Info, "a", None);
        let b = bridge.toast(HudToastKind::Applied, "b", Some("ok".into()));
        assert!(b > a);
        bridge.emit(PlatformEvent::ToastDismissed(a));
        assert_eq!(bridge.snapshot().hud.toast.unwrap().id, b);
        bridge.emit(PlatformEvent::ToastDismissed(b));
        assert!(bridge.snapshot().hud.toast.is_none());
    }

    #[test]
    fn listeners_may_reenter_the_bridge() {
        let bridge = bridge();
        let inner = bridge.clone();
        bridge.subscribe(move |event, _| {
            if matches!(event, PlatformEvent::HotkeysPaused(true)) {
                inner.send(PlatformCommand::ResumeHotkeys);
            }
        });
        bridge.emit(PlatformEvent::HotkeysPaused(true));
        assert_eq!(
            bridge.drain_commands(),
            vec![PlatformCommand::ResumeHotkeys]
        );
        assert!(bridge.snapshot().status.hotkeys_paused);
    }
}
