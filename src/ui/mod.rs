//! The Prism UI: the configurator window (layout studio, shortcuts,
//! preferences) and the first-launch setup tour.
//!
//! * [`tokens`]: the design tokens; [`controls`], [`keycaps`], [`icons`]:
//!   the design system's building blocks.
//! * [`shell`]: sidebar, raised content panel, pane header, toast.
//! * Panes: [`layouts_pane`] (+ [`canvas`]), [`shortcuts_pane`],
//!   [`general_pane`] (+ [`spacing_preview`]); overlay: [`onboarding`].
//! * [`editor`]: the editing model (draft config, selection, edits), pure.
//!
//! The view reads the shared [`AppState`] and sends [`PlatformCommand`]s
//! through the [`AppBridge`]; engine events reach it through a Prism
//! channel (no polling), so it re-renders as soon as the engine reports.

pub mod canvas;
pub mod controls;
pub mod editor;
pub mod general_pane;
pub mod icons;
pub mod keycaps;
pub mod layouts_pane;
pub mod onboarding;
pub mod shell;
pub mod shortcuts_pane;
pub mod spacing_preview;
pub mod tokens;

use std::time::Duration;

use prism::prelude::*;

use crate::hotkeys_parse;
use crate::hud_model::{HudToast, HudToastKind};
use crate::state::SubscriptionId;
use crate::state::{AppBridge, AppState, PermissionState, PlatformCommand, PlatformEvent};

use self::canvas::{CanvasDrag, DEFAULT_STAGE};
use self::editor::{Editor, Tour, TourAdvance};

/// What System Settings calls the privacy list Vitrail must be enabled in
/// (it changed names in macOS 27).
pub fn privacy_list_name() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        crate::macos::accessibility::privacy_list_name()
    }
    #[cfg(not(target_os = "macos"))]
    {
        "Accessibility"
    }
}

/// Whether the floating permission guide lets the user drag Vitrail into
/// the privacy list (before macOS 27.3); otherwise it walks through `+`.
pub fn permission_drag_supported() -> bool {
    #[cfg(target_os = "macos")]
    {
        crate::macos::permission_guide::drag_supported()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// Configurator window size (points).
pub const WINDOW_SIZE: (f32, f32) = (920.0, 660.0);
/// The smallest size the layout still works at.
pub const WINDOW_MIN_SIZE: (f32, f32) = (860.0, 580.0);

/// The sidebar's panes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Layouts,
    Shortcuts,
    General,
}

impl Pane {
    pub const ALL: [Pane; 3] = [Pane::Layouts, Pane::Shortcuts, Pane::General];

    pub fn title(self) -> &'static str {
        match self {
            Pane::Layouts => "Layouts",
            Pane::Shortcuts => "Shortcuts",
            Pane::General => "General",
        }
    }

    pub fn icon(self) -> icons::Icon {
        match self {
            Pane::Layouts => icons::Icon::Layouts,
            Pane::Shortcuts => icons::Icon::Shortcuts,
            Pane::General => icons::Icon::General,
        }
    }
}

/// A hotkey being recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recording {
    pub layout: usize,
    /// Where it was started: the Shortcuts pane saves at once, the layout
    /// editor only edits the draft.
    pub origin: Pane,
}

/// Tone of an in-window toast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastTone {
    Success,
    Info,
    Warning,
    Error,
}

/// The floating feedback pill at the bottom of the panel.
#[derive(Debug, Clone, PartialEq)]
pub struct UiToast {
    pub id: u64,
    pub tone: ToastTone,
    pub title: String,
    pub message: Option<String>,
}

impl UiToast {
    fn from_hud(toast: &HudToast) -> Self {
        Self {
            id: 0,
            tone: match toast.kind {
                HudToastKind::Applied => ToastTone::Success,
                HudToastKind::Info => ToastTone::Info,
                HudToastKind::Warning => ToastTone::Warning,
                HudToastKind::Error => ToastTone::Error,
            },
            title: toast.title.clone(),
            message: toast.message.clone(),
        }
    }
}

/// A numeric inspector field being typed in (its raw text).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    X,
    Y,
    W,
    H,
    Spacing,
}

/// The root view of the configurator window.
pub struct RootView {
    pub bridge: AppBridge,
    /// The shared state as of the last event.
    pub(crate) state: AppState,
    seen_revision: u64,
    subscription: Option<SubscriptionId>,
    pub(crate) pane: Pane,
    pub(crate) editor: Editor,
    pub(crate) recording: Option<Recording>,
    /// A rejected hotkey: `(layout, message)`.
    pub(crate) hotkey_notice: Option<(usize, String)>,
    pub(crate) tour: Option<Tour>,
    tour_dismissed: bool,
    pub(crate) toast: Option<UiToast>,
    next_toast: u64,
    pub(crate) stage_size: (f32, f32),
    pub(crate) drag: Option<CanvasDrag>,
    /// The raw text of the numeric field being typed in.
    pub(crate) field_edit: Option<(Field, String)>,
    /// A text field has the keyboard focus (⌫ then edits text, not tiles).
    pub(crate) text_focus: bool,
    pending_save: bool,
    pending_apply: Option<usize>,
    pub(crate) checking_update: bool,
}

impl RootView {
    /// A view on `bridge`'s state, not yet listening for events (see [`root`]).
    pub fn new(bridge: AppBridge) -> Self {
        let state = bridge.snapshot();
        let editor = Editor::new(state.config.clone(), &state.status.current_setup);
        let mut view = Self {
            seen_revision: bridge.revision(),
            bridge,
            subscription: None,
            pane: Pane::Layouts,
            editor,
            recording: None,
            hotkey_notice: None,
            tour: None,
            tour_dismissed: false,
            toast: None,
            next_toast: 1,
            stage_size: DEFAULT_STAGE,
            drag: None,
            field_edit: None,
            text_focus: false,
            pending_save: false,
            pending_apply: None,
            checking_update: false,
            state,
        };
        view.maybe_open_tour();
        view
    }

    /// Listens for engine events (delivered on the UI thread) and, as a
    /// fallback for state changed without an event, the bridge revision.
    fn connect(&mut self, cx: &mut Context<Self>) {
        let (tx, mut rx) = prism::channel::<PlatformEvent>();
        self.subscription = Some(self.bridge.subscribe(move |event, _| {
            let _ = tx.send(event.clone());
        }));
        let _ = cx
            .spawn(move |this, cx| async move {
                while let Some(event) = rx.recv().await {
                    let alive = cx.update_entity(&this, |view, cx| view.on_event(event, cx));
                    if alive.is_none() {
                        break;
                    }
                }
            })
            .cancel_on_release();
        let _ = cx
            .spawn(move |this, cx| async move {
                loop {
                    cx.sleep(Duration::from_millis(1000)).await;
                    let alive = cx.update_entity(&this, |view, _| view.refresh_if_changed());
                    if alive.is_none() {
                        break;
                    }
                }
            })
            .cancel_on_release();
    }

    /// Shows `pane` (the menu bar's « Shortcuts… », « Settings… »).
    pub fn show_pane(&mut self, pane: Pane) {
        self.pane = pane;
        self.field_edit = None;
    }

    /// Opens the setup tour over the window.
    pub fn start_setup_tour(&mut self) {
        self.open_tour();
    }

    fn refresh_if_changed(&mut self) {
        let revision = self.bridge.revision();
        if revision != self.seen_revision {
            self.refresh();
        }
    }

    fn refresh(&mut self) {
        self.state = self.bridge.snapshot();
        self.seen_revision = self.bridge.revision();
    }

    pub(crate) fn send(&self, command: PlatformCommand) {
        self.bridge.send(command);
    }

    pub(crate) fn setup(&self) -> crate::config::DisplaySetup {
        self.state.status.current_setup.clone()
    }

    /// Folds an engine event into the view.
    pub fn on_event(&mut self, event: PlatformEvent, cx: &mut Context<Self>) {
        self.refresh();
        let setup = self.setup();
        match event {
            PlatformEvent::ConfigLoaded(_) => {
                self.editor.rebase(self.state.config.clone(), &setup);
            }
            PlatformEvent::ConfigSaved { .. } => {
                self.editor.rebase(self.state.config.clone(), &setup);
                if std::mem::take(&mut self.pending_save) {
                    self.show_toast(ToastTone::Success, "Changes saved", None, cx);
                }
            }
            PlatformEvent::DisplaysChanged(_) => {
                self.editor.rebase(self.state.config.clone(), &setup);
            }
            PlatformEvent::HotkeyRecorded(hotkey) => self.finish_recording(hotkey, cx),
            PlatformEvent::LayoutApplied(report) => {
                if self.pending_apply.take().is_some() {
                    let (tone, title, message) = if report.variant_name.is_none() {
                        (
                            ToastTone::Warning,
                            format!("“{}” has no setup for these displays", report.layout_name),
                            None,
                        )
                    } else if report.is_success() {
                        (
                            ToastTone::Success,
                            format!("Applied “{}”", report.layout_name),
                            (!report.launched.is_empty())
                                .then(|| format!("Launched {}", report.launched.join(", "))),
                        )
                    } else {
                        let mut problems = report.missing.clone();
                        problems.extend(report.errors.iter().cloned());
                        (
                            ToastTone::Warning,
                            format!("Applied “{}” with issues", report.layout_name),
                            Some(problems.join(" · ")),
                        )
                    };
                    self.show_toast(tone, title, message, cx);
                }
            }
            PlatformEvent::UpdateAvailable(release) => {
                if std::mem::take(&mut self.checking_update) {
                    match release {
                        Some(r) => self.show_toast(
                            ToastTone::Info,
                            format!("Vitrail {} is available", r.version),
                            None,
                            cx,
                        ),
                        None => {
                            self.show_toast(ToastTone::Success, "Vitrail is up to date", None, cx)
                        }
                    }
                }
            }
            PlatformEvent::Toast(toast) => {
                let t = UiToast::from_hud(&toast);
                self.show_toast(t.tone, t.title, t.message, cx);
            }
            PlatformEvent::Error(message) => {
                self.pending_save = false;
                self.show_toast(ToastTone::Error, "Something went wrong", Some(message), cx);
            }
            PlatformEvent::PermissionChanged(_)
            | PlatformEvent::RunningAppsChanged(_)
            | PlatformEvent::HotkeysRegistered(_)
            | PlatformEvent::HotkeysPaused(_)
            | PlatformEvent::LaunchAtLoginChanged(_)
            | PlatformEvent::HudVisibilityChanged(_)
            | PlatformEvent::ToastDismissed(_)
            | PlatformEvent::ConfiguratorShown => {}
            PlatformEvent::SetupTourRequested => {
                self.start_setup_tour();
                return;
            }
        }
        self.maybe_open_tour();
    }

    // MARK: Toasts

    pub(crate) fn show_toast(
        &mut self,
        tone: ToastTone,
        title: impl Into<String>,
        message: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let id = self.next_toast;
        self.next_toast += 1;
        self.toast = Some(UiToast {
            id,
            tone,
            title: title.into(),
            message,
        });
        let ms = match tone {
            ToastTone::Error | ToastTone::Warning => 4200,
            _ => 2400,
        };
        let _ = cx
            .spawn(move |this, cx| async move {
                cx.sleep(Duration::from_millis(ms)).await;
                cx.update_entity(&this, |view, _| {
                    if view.toast.as_ref().is_some_and(|t| t.id == id) {
                        view.toast = None;
                    }
                });
            })
            .cancel_on_release();
    }

    // MARK: Saving

    pub(crate) fn is_dirty(&self) -> bool {
        self.editor.is_dirty()
    }

    pub(crate) fn save(&mut self) {
        if self.is_dirty() {
            self.pending_save = true;
            self.send(PlatformCommand::SaveConfig(self.editor.draft.clone()));
        }
    }

    pub(crate) fn revert(&mut self) {
        let setup = self.setup();
        self.editor.discard(&setup);
        self.field_edit = None;
        self.hotkey_notice = None;
    }

    pub(crate) fn apply_layout(&mut self, index: usize) {
        self.pending_apply = Some(index);
        self.send(PlatformCommand::ApplyLayout { index });
    }

    // MARK: Hotkey recording

    pub(crate) fn start_recording(&mut self, layout: usize, origin: Pane) {
        if self.recording.as_ref().is_some_and(|r| r.layout == layout) {
            self.cancel_recording();
            return;
        }
        self.hotkey_notice = None;
        self.recording = Some(Recording { layout, origin });
        self.send(PlatformCommand::PauseHotkeys);
        self.send(PlatformCommand::StartHotkeyRecording);
    }

    pub(crate) fn cancel_recording(&mut self) {
        if self.recording.take().is_some() {
            self.send(PlatformCommand::StopHotkeyRecording);
            self.send(PlatformCommand::ResumeHotkeys);
        }
    }

    fn finish_recording(&mut self, hotkey: Option<String>, cx: &mut Context<Self>) {
        let Some(recording) = self.recording.take() else {
            return;
        };
        self.send(PlatformCommand::ResumeHotkeys);
        let Some(hotkey) = hotkey else {
            return;
        };
        match recording.origin {
            Pane::Shortcuts => {
                // Saved at once, without the layout editor's other edits.
                let mut on_disk = Editor::new(self.editor.saved.clone(), &self.setup());
                match on_disk.set_hotkey(recording.layout, &hotkey) {
                    Ok(normalized) => {
                        let _ = self.editor.set_hotkey(recording.layout, &normalized);
                        self.pending_save = true;
                        self.send(PlatformCommand::SaveConfig(on_disk.draft));
                        self.hotkey_notice = None;
                    }
                    Err(err) => self.reject_hotkey(recording.layout, err.message(&hotkey), cx),
                }
            }
            _ => match self.editor.set_hotkey(recording.layout, &hotkey) {
                Ok(_) => self.hotkey_notice = None,
                Err(err) => self.reject_hotkey(recording.layout, err.message(&hotkey), cx),
            },
        }
    }

    fn reject_hotkey(&mut self, layout: usize, message: String, cx: &mut Context<Self>) {
        self.hotkey_notice = Some((layout, message.clone()));
        self.show_toast(
            ToastTone::Warning,
            "Shortcut not changed",
            Some(message),
            cx,
        );
    }

    // MARK: Setup tour

    /// First launch (no config) or missing access opens the tour once.
    fn maybe_open_tour(&mut self) {
        if self.tour.is_some() || self.tour_dismissed {
            return;
        }
        let status = &self.state.status;
        // `Unknown` is « not reported yet », not « missing ».
        if !status.config_existed || status.accessibility == PermissionState::Denied {
            self.tour = Some(Tour::new(!self.state.config.layouts.is_empty()));
        }
    }

    pub(crate) fn open_tour(&mut self) {
        self.cancel_recording();
        self.tour = Some(Tour::new(!self.state.config.layouts.is_empty()));
    }

    pub(crate) fn close_tour(&mut self) {
        self.tour = None;
        self.tour_dismissed = true;
    }

    /// Moves the setup tour on (writing the starter layout when leaving
    /// its step).
    pub fn tour_continue(&mut self) {
        let Some(tour) = self.tour.as_mut() else {
            return;
        };
        match tour.advance() {
            TourAdvance::Moved => {}
            TourAdvance::WriteStarter(preset) => {
                let apps = editor::starter_apps(&self.state.running_apps);
                self.send(PlatformCommand::WriteStarterConfig { preset, apps });
            }
            TourAdvance::Finished => self.close_tour(),
        }
    }

    // MARK: Keyboard

    fn on_key(&mut self, e: &KeyEvent) {
        if e.repeat && !e.is("Backspace") {
            return;
        }
        if e.modifiers.command() && e.is("s") {
            self.save();
            return;
        }
        if e.is("Escape") {
            if self.recording.is_some() {
                self.cancel_recording();
            } else if self.tour.is_some() {
                self.close_tour();
            } else {
                self.editor.select_window(None);
            }
            return;
        }
        if (e.is("Backspace") || e.is("Delete"))
            && !self.text_focus
            && self.pane == Pane::Layouts
            && self.tour.is_none()
            && self.editor.window.is_some()
        {
            self.editor.delete_window();
        }
    }

    /// Tracks text-field focus (for ⌫) from a field's focus handler.
    pub(crate) fn focus_listener(cx: &Context<Self>) -> Handler<FocusEvent> {
        cx.listener(|this: &mut RootView, e: &FocusEvent, _| {
            this.text_focus = e.focused;
            if !e.focused {
                this.field_edit = None;
            }
        })
    }
}

impl Drop for RootView {
    fn drop(&mut self) {
        if let Some(id) = self.subscription.take() {
            self.bridge.unsubscribe(id);
        }
    }
}

impl Render for RootView {
    fn render(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let custom_chrome = cx.window_controls().is_some();
        let tour = self.tour.is_some();
        div()
            .flex_1()
            .w_full()
            .min_h(0.)
            .bg(tokens::color::bg_deep())
            .on_global_key_down(cx.listener(|this: &mut RootView, e: &KeyEvent, _| this.on_key(e)))
            .child(
                div()
                    .flex_1()
                    .min_h(0.)
                    .flex_row()
                    .inert(tour)
                    .child(shell::sidebar(self, custom_chrome, cx))
                    .child(shell::content_panel(self, cx)),
            )
            .when(tour, |d| d.child(onboarding::overlay(self, cx)))
    }
}

/// Builds the root entity (`Application::run`'s init closure).
pub fn root(cx: &mut App, bridge: AppBridge) -> Entity<RootView> {
    cx.new_entity(move |cx| {
        let mut view = RootView::new(bridge);
        view.connect(cx);
        view
    })
}

/// `"alt+1"` → `["⌥", "1"]`.
pub(crate) fn hotkey_tokens(hotkey: &str) -> Vec<String> {
    hotkeys_parse::key_tokens(hotkey)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::config::tests::{EXAMPLE, macbook_setup};
    use crate::state::AppState;
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    fn bridge(config_text: Option<&str>) -> AppBridge {
        let mut load = Config::load_or_default(
            Path::new("/nonexistent/vitrail/config.toml"),
            &macbook_setup(),
        );
        if let Some(text) = config_text {
            load.config = Config::parse(text, &macbook_setup());
            load.existed = true;
        }
        AppBridge::new(AppState::from_load(load, macbook_setup()))
    }

    /// Boots the view in a headless Prism runtime and renders it.
    fn boot(bridge: AppBridge) -> (prism::Runtime, Vec<prism::Patch>) {
        let init: prism::AppInit = Arc::new(move |cx: &mut App| {
            let view = root(cx, bridge.clone());
            cx.set_root(view);
        });
        let mut rt = prism::Runtime::new(&init);
        let mut patches = rt.set_viewport(WINDOW_SIZE.0, WINDOW_SIZE.1);
        patches.extend(rt.render());
        (rt, patches)
    }

    fn texts(patches: &[prism::Patch]) -> Vec<String> {
        patches
            .iter()
            .filter_map(|p| match p {
                prism::Patch::SetText { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn window_size_contract() {
        assert_eq!(WINDOW_SIZE, (920.0, 660.0));
        assert!(WINDOW_MIN_SIZE.0 <= WINDOW_SIZE.0 && WINDOW_MIN_SIZE.1 <= WINDOW_SIZE.1);
    }

    #[test]
    fn renders_the_layout_studio() {
        let (_, patches) = boot(bridge(Some(EXAMPLE)));
        let texts = texts(&patches);
        for expected in [
            "Layouts",
            "Shortcuts",
            "General",
            "perso",
            "work",
            "Version 3.0.0",
        ] {
            assert!(
                texts.iter().any(|t| t == expected),
                "missing {expected:?} in {texts:?}"
            );
        }
    }

    #[test]
    fn first_launch_opens_the_setup_tour() {
        let view = RootView::new(bridge(None));
        assert!(view.tour.is_some());
        let (_, patches) = boot(bridge(None));
        let texts = texts(&patches);
        assert!(
            texts
                .iter()
                .any(|t| t == "Every window, right where you expect it."),
            "{texts:?}"
        );
        // An existing config with unknown access does not.
        assert!(RootView::new(bridge(Some(EXAMPLE))).tour.is_none());
    }

    #[test]
    fn saving_sends_the_draft_and_recording_pauses_hotkeys() {
        let bridge = bridge(Some(EXAMPLE));
        let sent = Arc::new(Mutex::new(Vec::new()));
        let sink = sent.clone();
        bridge.set_command_handler(move |c| sink.lock().unwrap().push(c));
        let mut view = RootView::new(bridge);
        view.save();
        assert!(sent.lock().unwrap().is_empty(), "nothing to save");
        view.editor.rename_layout("home");
        view.save();
        view.start_recording(1, Pane::Layouts);
        view.cancel_recording();
        let sent = sent.lock().unwrap();
        assert!(matches!(&sent[0], PlatformCommand::SaveConfig(c) if c.layouts[0].name == "home"));
        assert_eq!(
            sent[1..],
            [
                PlatformCommand::PauseHotkeys,
                PlatformCommand::StartHotkeyRecording,
                PlatformCommand::StopHotkeyRecording,
                PlatformCommand::ResumeHotkeys
            ]
        );
    }

    #[test]
    fn panes_render_without_panicking() {
        let bridge = bridge(Some(EXAMPLE));
        for pane in Pane::ALL {
            let b = bridge.clone();
            let init: prism::AppInit = Arc::new(move |cx: &mut App| {
                let view = root(cx, b.clone());
                view.update(cx, |v, _| {
                    v.pane = pane;
                    v.editor.select_window(Some(0));
                });
                cx.set_root(view);
            });
            let mut rt = prism::Runtime::new(&init);
            let mut patches = rt.set_viewport(WINDOW_SIZE.0, WINDOW_SIZE.1);
            patches.extend(rt.render());
            let texts = texts(&patches);
            assert!(
                texts.iter().any(|t| t == pane.title()),
                "{pane:?}: {texts:?}"
            );
        }
    }

    #[test]
    fn every_tour_step_renders() {
        for step in editor::TourStep::ALL {
            let b = bridge(None);
            let init: prism::AppInit = Arc::new(move |cx: &mut App| {
                let view = root(cx, b.clone());
                view.update(cx, |v, _| {
                    if let Some(t) = v.tour.as_mut() {
                        t.step = step;
                    }
                });
                cx.set_root(view);
            });
            let mut rt = prism::Runtime::new(&init);
            let mut patches = rt.set_viewport(WINDOW_SIZE.0, WINDOW_SIZE.1);
            patches.extend(rt.render());
            assert!(!patches.is_empty(), "{step:?}");
        }
    }
}
