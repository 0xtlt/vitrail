//! The floating HUD panel (non-activating NSPanel above all windows).
//!
//! One borderless, click-through panel hosts two dark glass capsules: the
//! layout strip ([`HudController::show`]) and a transient toast
//! ([`HudController::toast`]). Each capsule has its own generation-checked
//! auto-dismiss; the panel is ordered out once both are gone.
//!
//! * [`layout`]: pure geometry (cells, mini tiles, toast pill, placement).
//! * [`motion`]: pure state machine and animation parameters.
//! * [`style`]: pure palette and emphasis rules.
//! * `render` / `icons`: Core Animation layers and app icons (main thread).
//!
//! Events: [`PlatformEvent::HudVisibilityChanged`] when the panel comes and
//! goes, [`PlatformEvent::ToastDismissed`] when a toast leaves. They are
//! emitted asynchronously on the main queue, so listeners may call back into
//! the controller's owner without re-entering it.

mod icons;
pub mod layout;
pub mod motion;
mod render;
pub mod style;

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use dispatch2::{DispatchQueue, DispatchTime, MainThreadBound};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSEvent, NSPanel, NSPopUpMenuWindowLevel, NSScreen, NSView,
    NSWindowAnimationBehavior, NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
};
use objc2_quartz_core::CALayer;

use self::icons::IconCache;
use self::layout::{Scene, StripLayout, ToastLayout};
use self::motion::{Element, MotionSpec, Transition};
use self::render::{Capsule, Fonts, StripPaint};
use crate::geometry::Rect;
use crate::hud_model::{HudSnapshot, HudToast};
use crate::state::{AppBridge, PlatformEvent};

pub struct HudController {
    bridge: AppBridge,
    /// `None` when created off the main thread (the HUD then stays inert).
    core: Option<Rc<RefCell<Core>>>,
}

impl HudController {
    /// Creates the (hidden) panel. Main thread.
    pub fn new(bridge: AppBridge) -> Self {
        let core = match MainThreadMarker::new() {
            Some(mtm) => Some(Core::new(bridge.clone(), mtm)),
            None => {
                eprintln!("[vitrail] HUD must be created on the main thread; HUD disabled");
                None
            }
        };
        Self { bridge, core }
    }

    pub fn bridge(&self) -> &AppBridge {
        &self.bridge
    }

    /// Shows / redraws the panel for `snapshot` (honours `snapshot.settings`).
    ///
    /// Already visible: the content and the highlight update in place and
    /// the auto-dismiss timer restarts, without replaying the entrance.
    pub fn show(&mut self, snapshot: &HudSnapshot) {
        self.with_core(|core| core.show(snapshot));
    }

    /// Redraws if visible.
    pub fn update(&mut self, snapshot: &HudSnapshot) {
        self.with_core(|core| core.update(snapshot));
    }

    pub fn hide(&mut self) {
        self.with_core(Core::hide);
    }

    /// Shows a toast, auto-dismissed after `toast.duration_ms`.
    pub fn toast(&mut self, toast: &HudToast) {
        self.with_core(|core| core.toast(toast));
    }

    pub fn is_visible(&self) -> bool {
        self.core
            .as_ref()
            .and_then(|c| c.try_borrow().ok().map(|c| c.panel_open))
            .unwrap_or(false)
    }

    fn with_core(&mut self, f: impl FnOnce(&mut Core)) {
        if MainThreadMarker::new().is_none() {
            eprintln!("[vitrail] HUD called off the main thread; ignored");
            return;
        }
        if let Some(core) = &self.core
            && let Ok(mut core) = core.try_borrow_mut()
        {
            f(&mut core);
        }
    }
}

impl Drop for HudController {
    fn drop(&mut self) {
        if let Some(core) = &self.core
            && let Ok(core) = core.try_borrow()
        {
            core.panel.orderOut(None);
        }
    }
}

/// Which capsule a timer belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Strip,
    Toast,
}

/// The screen the panel opened on (kept while it stays up).
#[derive(Debug, Clone, Copy)]
struct ScreenGeom {
    visible: Rect,
    scale: f64,
}

struct Core {
    bridge: AppBridge,
    me: Weak<RefCell<Core>>,
    mtm: MainThreadMarker,
    panel: Retained<NSPanel>,
    root: Retained<CALayer>,
    strip_capsule: Capsule,
    toast_capsule: Capsule,
    fonts: Fonts,
    icons: IconCache,
    strip: Element,
    toast_el: Element,
    snapshot: HudSnapshot,
    toast: Option<HudToast>,
    strip_layout: Option<StripLayout>,
    toast_layout: Option<ToastLayout>,
    panel_open: bool,
    screen: ScreenGeom,
}

impl Core {
    fn new(bridge: AppBridge, mtm: MainThreadMarker) -> Rc<RefCell<Self>> {
        let panel = make_panel(mtm);
        let root = CALayer::new();
        let view = NSView::new(mtm);
        // Layer-hosting view: the tree below `root` is entirely ours.
        view.setLayer(Some(&root));
        view.setWantsLayer(true);
        panel.setContentView(Some(&view));

        let strip_capsule = Capsule::new(&root, true);
        let toast_capsule = Capsule::new(&root, false);
        let snapshot = bridge.with_state(|s| s.hud.clone());
        Rc::new_cyclic(|me| {
            RefCell::new(Self {
                bridge,
                me: me.clone(),
                mtm,
                panel,
                root,
                strip_capsule,
                toast_capsule,
                fonts: Fonts::new(),
                icons: IconCache::default(),
                strip: Element::default(),
                toast_el: Element::default(),
                snapshot,
                toast: None,
                strip_layout: None,
                toast_layout: None,
                panel_open: false,
                screen: ScreenGeom {
                    visible: Rect::new(0.0, 0.0, 1440.0, 900.0),
                    scale: 2.0,
                },
            })
        })
    }

    // MARK: Commands

    fn show(&mut self, snapshot: &HudSnapshot) {
        self.snapshot = snapshot.clone();
        if !snapshot.settings.enabled {
            self.leave(Part::Strip);
            return;
        }
        let (transition, generation) = self.strip.present();
        self.open_panel();
        self.render(Some(transition), None);
        self.arm(Part::Strip, motion::STRIP_DWELL_MS, generation);
    }

    fn update(&mut self, snapshot: &HudSnapshot) {
        self.snapshot = snapshot.clone();
        if !snapshot.settings.enabled {
            self.leave(Part::Strip);
        } else if self.strip.is_shown() {
            self.render(Some(Transition::Refresh), None);
        }
    }

    fn hide(&mut self) {
        self.leave(Part::Strip);
        self.leave(Part::Toast);
    }

    fn toast(&mut self, toast: &HudToast) {
        if !motion::toast_allowed(self.snapshot.settings.enabled, toast.kind) {
            self.emit_later(PlatformEvent::ToastDismissed(toast.id));
            return;
        }
        if let Some(old) = &self.toast
            && old.id != toast.id
            && !self.toast_el.is_hidden()
        {
            // Replaced before its timer ran out.
            self.emit_later(PlatformEvent::ToastDismissed(old.id));
        }
        self.toast = Some(toast.clone());
        let (transition, generation) = self.toast_el.present();
        self.open_panel();
        self.render(None, Some(transition));
        self.arm(Part::Toast, motion::toast_dwell_ms(toast), generation);
    }

    // MARK: Panel

    fn open_panel(&mut self) {
        if self.panel_open {
            return;
        }
        self.screen = active_screen(self.mtm);
        self.icons.forget_misses();
        self.panel_open = true;
        self.emit_later(PlatformEvent::HudVisibilityChanged(true));
    }

    fn close_panel(&mut self) {
        if !self.panel_open {
            return;
        }
        self.panel.orderOut(None);
        self.panel_open = false;
        self.strip_layout = None;
        self.toast_layout = None;
        self.emit_later(PlatformEvent::HudVisibilityChanged(false));
    }

    fn reduce_motion() -> bool {
        NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
    }

    /// Lays out both capsules and repaints the ones given a transition.
    fn render(&mut self, strip_t: Option<Transition>, toast_t: Option<Transition>) {
        let ScreenGeom { visible, scale } = self.screen;
        let position = self.snapshot.settings.position;
        let reduce = Self::reduce_motion();

        if strip_t.is_some() {
            self.strip_layout = Some(layout::strip_layout(
                &self.snapshot.layouts,
                self.snapshot.settings.style,
                layout::max_capsule_width(visible),
                &self.fonts,
            ));
        }
        if toast_t.is_some()
            && let Some(toast) = &self.toast
        {
            self.toast_layout = Some(layout::toast_layout(
                &toast.title,
                toast.message.as_deref(),
                layout::max_capsule_width(visible),
                &self.fonts,
            ));
        }
        let strip_size = self
            .strip_layout
            .as_ref()
            .filter(|_| !self.strip.is_hidden())
            .map(|s| (s.width, s.height));
        let toast_size = self
            .toast_layout
            .as_ref()
            .filter(|_| !self.toast_el.is_hidden())
            .map(|t| (t.width, t.height));
        let Scene {
            panel: panel_frame,
            strip: strip_frame,
            toast: toast_frame,
        } = layout::scene(visible, position, strip_size, toast_size);

        let ordering_in = !self.panel.isVisible();
        render::without_actions(|| {
            if ordering_in {
                self.panel
                    .setFrame_display(render::cg_rect(panel_frame), false);
                self.root.setFrame(render::cg_rect(Rect::new(
                    0.0,
                    0.0,
                    panel_frame.width,
                    panel_frame.height,
                )));
                self.root.setContentsScale(scale);
            }

            if let (Some(t), Some(frame), Some(strip)) = (strip_t, strip_frame, &self.strip_layout)
            {
                self.strip_capsule.reshape(frame, scale);
                let running = self.bridge.with_state(|s| s.running_apps.clone());
                let icons = &mut self.icons;
                let mut lookup = |app: &str| icons.icon(app, &running);
                let mut paint = StripPaint {
                    fonts: &self.fonts,
                    entries: &self.snapshot.layouts,
                    highlighted: self.snapshot.highlighted,
                    scale,
                    icon: &mut lookup,
                };
                let animate = t == Transition::Refresh && !reduce;
                render::paint_strip(&self.strip_capsule, strip, &mut paint, animate);
                if t == Transition::Enter {
                    self.strip_capsule
                        .animate_presence(MotionSpec::enter(position, reduce), true);
                }
            }

            if let Some(frame) = toast_frame {
                match (toast_t, &self.toast_layout, &self.toast) {
                    (Some(t), Some(layout), Some(toast)) => {
                        self.toast_capsule.reshape(frame, scale);
                        render::paint_toast(
                            &self.toast_capsule,
                            layout,
                            toast.kind,
                            &self.fonts,
                            scale,
                        );
                        match t {
                            Transition::Enter => self
                                .toast_capsule
                                .animate_presence(MotionSpec::enter(position, reduce), true),
                            Transition::Refresh if !reduce => {
                                self.toast_capsule.crossfade_content()
                            }
                            Transition::Refresh => {}
                        }
                    }
                    // Not repainted, but its slot may have changed (the strip
                    // came or went).
                    _ if self.toast_el.is_shown() => {
                        if reduce {
                            self.toast_capsule.group.setFrame(render::cg_rect(frame));
                        } else {
                            self.toast_capsule.glide_to(frame);
                        }
                    }
                    _ => {}
                }
            }
        });
        if ordering_in {
            self.panel.orderFrontRegardless();
        }
    }

    // MARK: Timers

    fn element(&mut self, part: Part) -> &mut Element {
        match part {
            Part::Strip => &mut self.strip,
            Part::Toast => &mut self.toast_el,
        }
    }

    fn capsule(&self, part: Part) -> &Capsule {
        match part {
            Part::Strip => &self.strip_capsule,
            Part::Toast => &self.toast_capsule,
        }
    }

    /// Arms the dwell timer of `part` for `generation`.
    fn arm(&self, part: Part, ms: u64, generation: u64) {
        self.after(ms, move |core| {
            if let Some(token) = core.element(part).timer_fired(generation) {
                core.start_exit(part, token);
            }
        });
    }

    /// Starts `part`'s exit now (explicit hide / HUD disabled).
    fn leave(&mut self, part: Part) {
        if let Some(token) = self.element(part).dismiss() {
            self.start_exit(part, token);
        }
    }

    fn start_exit(&mut self, part: Part, token: u64) {
        let spec = MotionSpec::exit(self.snapshot.settings.position, Self::reduce_motion());
        render::without_actions(|| self.capsule(part).animate_presence(spec, false));
        self.after(spec.duration_ms + motion::EXIT_SETTLE_MS, move |core| {
            if core.element(part).finish_leave(token) {
                core.finished_exit(part);
            }
        });
    }

    fn finished_exit(&mut self, part: Part) {
        render::without_actions(|| self.capsule(part).conceal());
        match part {
            Part::Strip => self.strip_layout = None,
            Part::Toast => {
                self.toast_layout = None;
                if let Some(toast) = self.toast.take() {
                    self.emit_later(PlatformEvent::ToastDismissed(toast.id));
                }
            }
        }
        if motion::panel_needed(&self.strip, &self.toast_el) {
            // The remaining capsule may move into the freed slot.
            self.render(None, None);
        } else {
            self.close_panel();
        }
    }

    /// Runs `f` on the main queue after `ms`, if the HUD still exists.
    fn after(&self, ms: u64, f: impl FnOnce(&mut Core) + 'static) {
        let bound = MainThreadBound::new((self.me.clone(), f), self.mtm);
        let delay = i64::try_from(ms.saturating_mul(1_000_000)).unwrap_or(i64::MAX);
        let _ = DispatchQueue::main().after(DispatchTime::NOW.time(delay), move || {
            // The main queue runs on the main thread.
            let Some(mtm) = MainThreadMarker::new() else {
                return;
            };
            let (me, f) = bound.into_inner(mtm);
            if let Some(core) = me.upgrade()
                && let Ok(mut core) = core.try_borrow_mut()
            {
                f(&mut core);
            }
        });
    }

    /// Emits on the next main-queue turn (never re-entrantly).
    fn emit_later(&self, event: PlatformEvent) {
        let bridge = self.bridge.clone();
        DispatchQueue::main().exec_async(move || bridge.emit(event));
    }
}

fn make_panel(mtm: MainThreadMarker) -> Retained<NSPanel> {
    let frame = render::cg_rect(Rect::new(0.0, 0.0, 400.0, layout::PANEL_HEIGHT));
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(mtm),
        frame,
        NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
        NSBackingStoreType::Buffered,
        false,
    );
    // SAFETY: we keep our own strong reference and never close the panel.
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setFloatingPanel(true);
    panel.setBecomesKeyOnlyIfNeeded(true);
    panel.setLevel(NSPopUpMenuWindowLevel);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle
            | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    // The capsules paint their own layered shadows.
    panel.setHasShadow(false);
    panel.setIgnoresMouseEvents(true);
    panel.setHidesOnDeactivate(false);
    panel.setCanHide(false);
    panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
    panel
}

/// The screen under the mouse (else the main screen), its visible frame and
/// backing scale.
fn active_screen(mtm: MainThreadMarker) -> ScreenGeom {
    let screens = NSScreen::screens(mtm);
    let frames: Vec<Rect> = screens
        .iter()
        .map(|s| {
            let f = s.frame();
            Rect::new(f.origin.x, f.origin.y, f.size.width, f.size.height)
        })
        .collect();
    let mouse = NSEvent::mouseLocation();
    let screen = if frames.is_empty() {
        NSScreen::mainScreen(mtm)
    } else {
        Some(screens.objectAtIndex(layout::screen_under(&frames, (mouse.x, mouse.y))))
    };
    match screen {
        Some(screen) => {
            let v = screen.visibleFrame();
            ScreenGeom {
                visible: Rect::new(v.origin.x, v.origin.y, v.size.width, v.size.height),
                scale: screen.backingScaleFactor(),
            }
        }
        None => ScreenGeom {
            visible: Rect::new(0.0, 0.0, 1440.0, 900.0),
            scale: 2.0,
        },
    }
}
