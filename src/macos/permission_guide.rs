//! The floating Permission Guide: a small glass panel that sits over System
//! Settings while the user grants window access.
//!
//! * macOS < 27.3: the panel holds a draggable Vitrail tile. Dropping it onto
//!   the privacy list adds the app (the drag carries the `.app` bundle URL).
//! * macOS ≥ 27.3: the list no longer accepts drops, so the panel explains the
//!   `+` button flow and offers "Reveal in Finder".
//!
//! A 250 ms timer keeps the panel docked to the System Settings window, hides
//! it while a sheet or an authentication prompt is up (it never covers a
//! password or Touch ID dialog), and closes it once access is granted or
//! System Settings quits.
//!
//! The geometry and window analysis are pure and unit-tested; everything
//! that touches AppKit runs on the main thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::{
    AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class,
    msg_send,
};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSAnimationContext, NSAppearanceCustomization,
    NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication,
    NSAttributedStringNSStringDrawing, NSAutoresizingMaskOptions, NSBackingStoreType, NSBezelStyle,
    NSBezierPath, NSButton, NSColor, NSCompositingOperation, NSControl, NSCursor, NSDragOperation,
    NSDraggingContext, NSDraggingItem, NSDraggingSession, NSDraggingSource, NSEvent,
    NSFloatingWindowLevel, NSFont, NSFontAttributeName, NSFontWeightMedium, NSFontWeightSemibold,
    NSForegroundColorAttributeName, NSImage, NSImageScaling, NSImageView, NSPanel, NSResponder,
    NSRunningApplication, NSScreen, NSTextAlignment, NSTextField, NSTrackingArea,
    NSTrackingAreaOptions, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView, NSWindowAnimationBehavior, NSWindowCollectionBehavior,
    NSWindowStyleMask, NSWorkspace,
};
use objc2_core_foundation::{CFDictionary, CFRetained, CFString, CGFloat, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGColor, CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo,
    CGWindowListOption, kCGWindowAlpha, kCGWindowBounds, kCGWindowLayer, kCGWindowOwnerName,
    kCGWindowOwnerPID,
};
use objc2_foundation::{
    NSArray, NSAttributedString, NSDictionary, NSNumber, NSObject, NSPoint, NSProcessInfo, NSRect,
    NSString, NSTimer, NSURL, ns_string,
};
use objc2_quartz_core::{CABasicAnimation, CAMediaTiming, kCACornerCurveContinuous};

use super::accessibility;
use super::lifecycle::{on_main, on_main_after};

/// System Settings' bundle identifier.
pub const SETTINGS_BUNDLE_ID: &str = "com.apple.systempreferences";

/// Panel sizes: the drag layout and the compact `+` button layout.
pub const DRAG_PANEL: GuideSize = GuideSize::new(460.0, 104.0);
pub const PROTECTED_PANEL: GuideSize = GuideSize::new(480.0, 76.0);

/// Distance kept from the System Settings window edges (drag mode).
const DOCK_INSET: f64 = 16.0;
/// Distance kept from the visible screen edges.
const SCREEN_MARGIN: f64 = 8.0;
/// Gap between the compact bar and the System Settings window.
const STACK_GAP: f64 = 12.0;
/// The compact bar never covers this band at the bottom of System Settings
/// (where the list's `+` button lives).
const SETTINGS_BOTTOM_BAND: f64 = 120.0;
/// Pointer travel that turns a press on the tile into a drag.
const DRAG_THRESHOLD: f64 = 3.0;
const TICK_SECONDS: f64 = 0.25;

const TILE_SIZE: GuideSize = GuideSize::new(156.0, 48.0);
const CORNER_RADIUS: f64 = 14.0;

/// Processes whose windows are password, Touch ID or consent prompts.
const AUTH_BUNDLE_IDS: [&str; 5] = [
    "com.apple.SecurityAgent",
    "com.apple.coreservices.uiagent",
    "com.apple.LocalAuthentication.UIAgent",
    "com.apple.coreautha",
    "com.apple.UserNotificationCenter",
];
const AUTH_OWNER_NAMES: [&str; 5] = [
    "SecurityAgent",
    "CoreServicesUIAgent",
    "LocalAuthenticationUIAgent",
    "coreautha",
    "UserNotificationCenter",
];

// MARK: - Version capability

/// Whether System Settings accepts an app dropped onto the privacy list
/// (macOS 14 through 27.2). From 27.3 on, apps are added with `+` only.
pub fn drag_supported() -> bool {
    drag_supported_for(accessibility::macos_version())
}

pub fn drag_supported_for((major, minor, _): (isize, isize, isize)) -> bool {
    (major, minor) < (27, 3)
}

// MARK: - Geometry (pure)

/// A frame in AppKit screen coordinates (origin bottom-left).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuideRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl GuideRect {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
    pub fn max_x(&self) -> f64 {
        self.x + self.width
    }
    pub fn max_y(&self) -> f64 {
        self.y + self.height
    }
    pub fn mid_x(&self) -> f64 {
        self.x + self.width / 2.0
    }
    pub fn mid_y(&self) -> f64 {
        self.y + self.height / 2.0
    }
    pub fn area(&self) -> f64 {
        self.width.max(0.0) * self.height.max(0.0)
    }
    pub fn intersects(&self, other: &GuideRect) -> bool {
        self.x < other.max_x()
            && other.x < self.max_x()
            && self.y < other.max_y()
            && other.y < self.max_y()
    }
    pub fn contains(&self, p: GuidePoint) -> bool {
        p.x >= self.x && p.x < self.max_x() && p.y >= self.y && p.y < self.max_y()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuideSize {
    pub width: f64,
    pub height: f64,
}

impl GuideSize {
    pub const fn new(width: f64, height: f64) -> Self {
        Self { width, height }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuidePoint {
    pub x: f64,
    pub y: f64,
}

impl GuidePoint {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
    fn distance(&self, other: &GuidePoint) -> f64 {
        ((self.x - other.x).powi(2) + (self.y - other.y).powi(2)).sqrt()
    }
}

/// Clamps `v` into `[lo, hi]`, preferring `lo` when the range is empty.
fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    v.min(hi).max(lo)
}

/// Where the panel goes, given the System Settings window and the visible
/// frame of its screen (both AppKit coordinates).
///
/// * Drag mode docks in the bottom-right corner of System Settings (the
///   empty area under the list), inside the screen.
/// * Protected mode stacks centered above System Settings, else below it,
///   else inside it but clear of its bottom band (where `+` is).
pub fn compute_guide_origin(
    settings: GuideRect,
    visible: GuideRect,
    panel: GuideSize,
    protected_mode: bool,
) -> GuidePoint {
    let min_x = visible.x + SCREEN_MARGIN;
    let max_x = visible.max_x() - panel.width - SCREEN_MARGIN;
    let min_y = visible.y + SCREEN_MARGIN;
    let max_y = visible.max_y() - panel.height - SCREEN_MARGIN;

    if !protected_mode {
        let x = settings.max_x() - panel.width - DOCK_INSET;
        let y = settings.y + DOCK_INSET;
        return GuidePoint::new(clamp(x, min_x, max_x), clamp(y, min_y, max_y));
    }

    let x = clamp(settings.mid_x() - panel.width / 2.0, min_x, max_x);
    let above = settings.max_y() + STACK_GAP;
    if above <= max_y {
        return GuidePoint::new(x, above);
    }
    let below = settings.y - STACK_GAP - panel.height;
    if below >= min_y {
        return GuidePoint::new(x, below);
    }
    // No room outside: sit at the top of System Settings, clear of its
    // bottom band.
    let inside = (settings.max_y() - panel.height - 52.0).max(settings.y + SETTINGS_BOTTOM_BAND);
    GuidePoint::new(x, clamp(inside, min_y, max_y))
}

/// Converts a Quartz window rect (origin top-left of the primary display)
/// to AppKit coordinates (origin bottom-left).
pub fn quartz_to_appkit(r: GuideRect, primary_height: f64) -> GuideRect {
    GuideRect::new(r.x, primary_height - r.y - r.height, r.width, r.height)
}

// MARK: - Window analysis (pure)

/// One on-screen window, front to back order, AppKit coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct GuideWindowInfo {
    pub pid: i32,
    pub bundle_id: Option<String>,
    pub owner_name: String,
    pub layer: i32,
    pub alpha: f64,
    pub bounds: GuideRect,
}

/// What stands in front of System Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocker {
    /// A sheet on the System Settings window.
    Sheet,
    /// A password, Touch ID or consent prompt.
    Authentication,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowAnalysis {
    /// The main System Settings window.
    pub settings: Option<GuideRect>,
    pub settings_pid: Option<i32>,
    pub blocker: Option<Blocker>,
}

impl WindowAnalysis {
    /// Whether the panel may be shown right now.
    pub fn guide_visible(&self) -> bool {
        self.settings.is_some() && self.blocker.is_none()
    }
}

fn is_settings(w: &GuideWindowInfo) -> bool {
    match &w.bundle_id {
        Some(id) => id == SETTINGS_BUNDLE_ID,
        None => w.owner_name == "System Settings" || w.owner_name == "System Preferences",
    }
}

fn is_auth_prompt(w: &GuideWindowInfo) -> bool {
    w.bundle_id
        .as_deref()
        .is_some_and(|id| AUTH_BUNDLE_IDS.contains(&id))
        || AUTH_OWNER_NAMES.contains(&w.owner_name.as_str())
}

fn is_shown(w: &GuideWindowInfo) -> bool {
    w.alpha > 0.01 && w.bounds.width >= 2.0 && w.bounds.height >= 2.0
}

/// Finds the main System Settings window and anything blocking it.
/// `windows` is front to back; the guide's own windows (`own_pid`) and
/// windows behind System Settings are ignored.
pub fn analyze_windows(windows: &[GuideWindowInfo], own_pid: i32) -> WindowAnalysis {
    let candidates = windows
        .iter()
        .enumerate()
        .filter(|(_, w)| w.pid != own_pid && is_shown(w));

    let main = candidates
        .clone()
        .filter(|(_, w)| {
            is_settings(w) && w.layer == 0 && w.bounds.width >= 400.0 && w.bounds.height >= 300.0
        })
        .max_by(|(_, a), (_, b)| a.bounds.area().total_cmp(&b.bounds.area()));
    let Some((main_index, main)) = main else {
        return WindowAnalysis {
            settings: None,
            settings_pid: None,
            blocker: None,
        };
    };

    let mut blocker = None;
    for (index, w) in candidates {
        if is_auth_prompt(w) {
            blocker = Some(Blocker::Authentication);
            break;
        }
        let in_front = index < main_index;
        let sheet = w.pid == main.pid
            && w.layer == 0
            && in_front
            && w.bounds.width >= 120.0
            && w.bounds.height >= 60.0
            && w.bounds.intersects(&main.bounds);
        if sheet && blocker.is_none() {
            blocker = Some(Blocker::Sheet);
        }
    }
    WindowAnalysis {
        settings: Some(main.bounds),
        settings_pid: Some(main.pid),
        blocker,
    }
}

// MARK: - Bundle (pure path resolution)

fn is_app_bundle(p: &Path) -> bool {
    p.extension().is_some_and(|e| e == "app")
}

/// The `.app` to drag: the running bundle, else an `.app` around the
/// executable, else a freshly built `dist/Vitrail.app` (dev runs), else the
/// executable itself.
pub fn resolve_bundle_path(
    bundle: &Path,
    exe: Option<&Path>,
    cwd: Option<&Path>,
    exists: &dyn Fn(&Path) -> bool,
) -> PathBuf {
    if is_app_bundle(bundle) {
        return bundle.to_path_buf();
    }
    if let Some(app) = exe.and_then(|e| e.ancestors().find(|p| is_app_bundle(p))) {
        return app.to_path_buf();
    }
    let dist = Path::new("dist").join("Vitrail.app");
    if let Some(candidate) = cwd.map(|c| c.join(&dist)).filter(|c| exists(c)) {
        return candidate;
    }
    if let Some(candidate) = exe.and_then(|e| {
        e.ancestors()
            .skip(1)
            .map(|a| a.join(&dist))
            .find(|c| exists(c))
    }) {
        return candidate;
    }
    exe.map_or_else(|| bundle.to_path_buf(), Path::to_path_buf)
}

fn app_bundle_path() -> PathBuf {
    let bundle = objc2_foundation::NSBundle::mainBundle()
        .bundleURL()
        .path()
        .map(|p| PathBuf::from(p.to_string()))
        .unwrap_or_default();
    let exe = std::env::current_exe().ok();
    let cwd = std::env::current_dir().ok();
    resolve_bundle_path(&bundle, exe.as_deref(), cwd.as_deref(), &|p| p.exists())
}

fn app_icon(mtm: MainThreadMarker, path: &Path) -> Retained<NSImage> {
    if is_app_bundle(path) {
        let icon = NSWorkspace::sharedWorkspace()
            .iconForFile(&NSString::from_str(&path.to_string_lossy()));
        return icon;
    }
    NSApplication::sharedApplication(mtm)
        .applicationIconImage()
        .unwrap_or_else(|| {
            NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(&path.to_string_lossy()))
        })
}

// MARK: - Small AppKit helpers

fn ns_rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    CGRect::new(CGPoint::new(x, y), CGSize::new(w, h))
}

fn system_font(size: CGFloat, semibold: bool) -> Retained<NSFont> {
    // SAFETY: AppKit's font weight constants.
    let weight = unsafe {
        if semibold {
            NSFontWeightSemibold
        } else {
            NSFontWeightMedium
        }
    };
    NSFont::systemFontOfSize_weight(size, weight)
}

fn attributed(text: &str, font: &NSFont, color: &NSColor) -> Retained<NSAttributedString> {
    // SAFETY: AppKit's attribute name constants with matching value types.
    unsafe {
        let keys: [&NSString; 2] = [NSFontAttributeName, NSForegroundColorAttributeName];
        let values: [&AnyObject; 2] = [font.as_ref(), color.as_ref()];
        let attrs = NSDictionary::from_slices(&keys, &values);
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &NSString::from_str(text),
            Some(&attrs),
        )
    }
}

fn label(
    mtm: MainThreadMarker,
    text: &str,
    font: &NSFont,
    color: &NSColor,
) -> Retained<NSTextField> {
    let field = NSTextField::wrappingLabelWithString(&NSString::from_str(text), mtm);
    field.setFont(Some(font));
    field.setTextColor(Some(color));
    field.setSelectable(false);
    field
}

/// Sizes a wrapping label to `width` and returns its height.
fn fit_label(field: &NSTextField, width: f64) -> f64 {
    field.setPreferredMaxLayoutWidth(width);
    let size = field.fittingSize();
    size.height.ceil()
}

fn is_dark(view: &NSView) -> bool {
    // SAFETY: AppKit's appearance name constants.
    let names = unsafe { NSArray::from_slice(&[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]) };
    view.effectiveAppearance()
        .bestMatchFromAppearancesWithNames(&names)
        .is_some_and(|n| unsafe { n.isEqualToString(NSAppearanceNameDarkAqua) })
}

fn cg_gray(white: f64, alpha: f64) -> CFRetained<CGColor> {
    CGColor::new_srgb(white, white, white, alpha)
}

// MARK: - Root view (glass surface, background drag)

#[derive(Default)]
struct RootIvars {
    /// Mouse and panel origin at the start of a background drag.
    drag_start: Cell<Option<(NSPoint, NSPoint)>>,
    /// Set once the user moved the panel: automatic docking stops.
    user_moved: Cell<bool>,
}

define_class!(
    /// The panel's content view: a rounded glass surface the user can drag
    /// to move the panel. Only the tile and buttons take their own clicks.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "VitrailGuideRootView"]
    #[ivars = RootIvars]
    struct GuideRoot;

    unsafe impl NSObjectProtocol for GuideRoot {}

    impl GuideRoot {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDownCanMoveWindow))]
        fn mouse_down_can_move_window(&self) -> bool {
            false
        }

        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            let hit: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: point] };
            let Some(hit) = hit else {
                return std::ptr::null_mut();
            };
            let this: &NSView = self.as_ref();
            let mut current: Option<Retained<NSView>> = Some(hit);
            while let Some(view) = current {
                if std::ptr::eq(&*view, this) {
                    break;
                }
                if view.isKindOfClass(GuideTile::class()) || view.isKindOfClass(NSButton::class()) {
                    // Retained by its superview; +0 return like AppKit's.
                    return Retained::as_ptr(&view).cast_mut();
                }
                // SAFETY: walking up a live view hierarchy on the main thread.
                current = unsafe { view.superview() };
            }
            (this as *const NSView).cast_mut()
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            let origin = self.window().map(|w| w.frame().origin);
            if let Some(origin) = origin {
                self.ivars()
                    .drag_start
                    .set(Some((NSEvent::mouseLocation(), origin)));
            }
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, _event: &NSEvent) {
            let (Some((mouse, origin)), Some(window)) =
                (self.ivars().drag_start.get(), self.window())
            else {
                return;
            };
            let now = NSEvent::mouseLocation();
            let (dx, dy) = (now.x - mouse.x, now.y - mouse.y);
            if !self.ivars().user_moved.get() && dx.hypot(dy) < DRAG_THRESHOLD {
                return;
            }
            self.ivars().user_moved.set(true);
            window.setFrameOrigin(NSPoint::new(origin.x + dx, origin.y + dy));
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _event: &NSEvent) {
            self.ivars().drag_start.set(None);
        }

        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn did_change_appearance(&self) {
            self.update_border();
        }
    }
);

impl GuideRoot {
    fn new(mtm: MainThreadMarker, size: GuideSize) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RootIvars::default());
        let frame = ns_rect(0.0, 0.0, size.width, size.height);
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        this.setWantsLayer(true);
        if let Some(layer) = this.layer() {
            layer.setCornerRadius(CORNER_RADIUS);
            // SAFETY: Core Animation's corner curve constant.
            layer.setCornerCurve(unsafe { kCACornerCurveContinuous });
            layer.setMasksToBounds(true);
            layer.setBorderWidth(1.0);
        }

        let glass = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), frame);
        glass.setMaterial(NSVisualEffectMaterial::Popover);
        glass.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        // The panel never becomes key; keep the glass lit anyway.
        glass.setState(NSVisualEffectState::Active);
        glass.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        this.addSubview(&glass);
        this.update_border();
        this
    }

    fn update_border(&self) {
        let color = if is_dark(self) {
            cg_gray(1.0, 0.16)
        } else {
            cg_gray(0.0, 0.12)
        };
        if let Some(layer) = self.layer() {
            layer.setBorderColor(Some(&color));
        }
    }
}

// MARK: - Draggable app tile

struct TileIvars {
    url: Retained<NSURL>,
    icon: Retained<NSImage>,
    down: RefCell<Option<Retained<NSEvent>>>,
    dragging: Cell<bool>,
    hovered: Cell<bool>,
    nudge: Cell<bool>,
}

define_class!(
    /// A Vitrail app tile that drags the `.app` bundle into System Settings.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "VitrailGuideTileView"]
    #[ivars = TileIvars]
    struct GuideTile;

    unsafe impl NSObjectProtocol for GuideTile {}

    unsafe impl NSDraggingSource for GuideTile {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn source_operation_mask(
            &self,
            _session: &NSDraggingSession,
            _context: NSDraggingContext,
        ) -> NSDragOperation {
            NSDragOperation::Copy | NSDragOperation::Link | NSDragOperation::Generic
        }

        #[unsafe(method(draggingSession:endedAtPoint:operation:))]
        fn ended(&self, _session: &NSDraggingSession, _point: NSPoint, _op: NSDragOperation) {
            self.ivars().dragging.set(false);
            self.ivars().down.replace(None);
            self.set_hovered(false);
        }
    }

    impl GuideTile {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDownCanMoveWindow))]
        fn mouse_down_can_move_window(&self) -> bool {
            false
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            self.draw();
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.set_hovered(true);
            NSCursor::openHandCursor().set();
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            if !self.ivars().dragging.get() {
                self.set_hovered(false);
                NSCursor::arrowCursor().set();
            }
        }

        #[unsafe(method(cursorUpdate:))]
        fn cursor_update(&self, _event: &NSEvent) {
            NSCursor::openHandCursor().set();
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.ivars().down.replace(Some(event.retain()));
            NSCursor::closedHandCursor().set();
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            if self.ivars().dragging.get() {
                return;
            }
            let Some(down) = self.ivars().down.borrow().clone() else {
                return;
            };
            let (a, b) = (down.locationInWindow(), event.locationInWindow());
            if (b.x - a.x).hypot(b.y - a.y) < DRAG_THRESHOLD {
                return;
            }
            self.begin_drag(&down);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _event: &NSEvent) {
            let was_drag = self.ivars().dragging.get();
            self.ivars().down.replace(None);
            NSCursor::openHandCursor().set();
            if !was_drag {
                self.play_nudge();
            }
        }
    }
);

impl GuideTile {
    fn new(
        mtm: MainThreadMarker,
        frame: NSRect,
        url: Retained<NSURL>,
        icon: Retained<NSImage>,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(TileIvars {
            url,
            icon,
            down: RefCell::new(None),
            dragging: Cell::new(false),
            hovered: Cell::new(false),
            nudge: Cell::new(false),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        this.setWantsLayer(true);
        if let Some(layer) = this.layer() {
            layer.setShadowColor(Some(&cg_gray(0.0, 1.0)));
            layer.setShadowRadius(6.0);
            layer.setShadowOffset(CGSize::new(0.0, -2.0));
            layer.setShadowOpacity(0.0);
        }
        let options = NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::CursorUpdate
            | NSTrackingAreaOptions::ActiveAlways
            | NSTrackingAreaOptions::InVisibleRect;
        // SAFETY: the view owns the tracking area and outlives it.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::ZERO,
                options,
                Some(this.as_ref()),
                None,
            )
        };
        this.addTrackingArea(&area);
        this.setToolTip(Some(ns_string!("Drag Vitrail into the list")));
        this
    }

    fn set_hovered(&self, hovered: bool) {
        if self.ivars().hovered.replace(hovered) == hovered {
            return;
        }
        if let Some(layer) = self.layer() {
            layer.setShadowOpacity(if hovered { 0.18 } else { 0.0 });
        }
        self.setNeedsDisplay(true);
    }

    fn draw(&self) {
        let ivars = self.ivars();
        let b = self.bounds();
        let hovered = ivars.hovered.get();
        let card = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
            ns_rect(0.5, 0.5, b.size.width - 1.0, b.size.height - 1.0),
            11.0,
            11.0,
        );
        NSColor::controlBackgroundColor().setFill();
        card.fill();
        if hovered {
            NSColor::controlAccentColor()
                .colorWithAlphaComponent(0.75)
                .setStroke();
            card.setLineWidth(1.5);
        } else {
            NSColor::separatorColor().setStroke();
            card.setLineWidth(1.0);
        }
        card.stroke();

        let icon_y = (b.size.height - 32.0) / 2.0;
        ivars.icon.drawInRect_fromRect_operation_fraction(
            ns_rect(8.0, icon_y, 32.0, 32.0),
            NSRect::ZERO,
            NSCompositingOperation::SourceOver,
            1.0,
        );

        let title = attributed("Vitrail", &system_font(13.0, true), &NSColor::labelColor());
        title.drawAtPoint(NSPoint::new(48.0, b.size.height / 2.0 + 1.0));
        let hint = if ivars.nudge.get() {
            "Hold and drag"
        } else {
            "Drag me"
        };
        let hint_color = if ivars.nudge.get() {
            NSColor::controlAccentColor()
        } else {
            NSColor::secondaryLabelColor()
        };
        let hint = attributed(hint, &system_font(11.0, false), &hint_color);
        hint.drawAtPoint(NSPoint::new(48.0, b.size.height / 2.0 - 15.0));

        // Grip dots.
        NSColor::tertiaryLabelColor().setFill();
        let mid = b.size.height / 2.0;
        for col in 0..2 {
            for row in -1..=1 {
                let x = b.size.width - 20.0 + f64::from(col) * 5.0;
                let y = mid + f64::from(row) * 5.0 - 1.25;
                NSBezierPath::bezierPathWithOvalInRect(ns_rect(x, y, 2.5, 2.5)).fill();
            }
        }
    }

    /// A crisp image of the tile for the drag.
    fn snapshot(&self) -> Option<Retained<NSImage>> {
        let bounds = self.bounds();
        let rep = self.bitmapImageRepForCachingDisplayInRect(bounds)?;
        self.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
        let image = NSImage::initWithSize(NSImage::alloc(), bounds.size);
        image.addRepresentation(&rep);
        Some(image)
    }

    fn begin_drag(&self, down: &NSEvent) {
        let ivars = self.ivars();
        ivars.dragging.set(true);
        let writer = ProtocolObject::from_ref(&*ivars.url);
        let item = NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), writer);
        let snapshot = self.snapshot();
        // SAFETY: the contents is an NSImage, as documented.
        unsafe {
            item.setDraggingFrame_contents(
                self.bounds(),
                snapshot.as_deref().map(|i| i.as_ref() as &AnyObject),
            );
        }
        let items = NSArray::from_retained_slice(&[item]);
        let session = self.beginDraggingSessionWithItems_event_source(
            &items,
            down,
            ProtocolObject::from_ref(self),
        );
        session.setAnimatesToStartingPositionsOnCancelOrFail(true);
    }

    /// A click without a drag: a small shake and a hint to drag instead.
    fn play_nudge(&self) {
        self.ivars().nudge.set(true);
        self.setNeedsDisplay(true);
        if let Some(layer) = self.layer() {
            let anim =
                CABasicAnimation::animationWithKeyPath(Some(ns_string!("transform.translation.x")));
            // SAFETY: NSNumber values for a scalar key path.
            unsafe {
                anim.setFromValue(Some(&NSNumber::new_f64(-3.0)));
                anim.setToValue(Some(&NSNumber::new_f64(3.0)));
            }
            anim.setDuration(0.07);
            anim.setAutoreverses(true);
            anim.setRepeatCount(2.0);
            layer.addAnimation_forKey(&anim, Some(ns_string!("nudge")));
        }
        on_main_after(Duration::from_millis(1800), || {
            with_guide(|g| {
                if let Some(tile) = &g.tile {
                    tile.ivars().nudge.set(false);
                    tile.setNeedsDisplay(true);
                }
            });
        });
    }
}

// MARK: - Buttons

define_class!(
    /// A button that works on the first click in the non-activating panel.
    #[unsafe(super(NSButton, NSControl, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "VitrailGuideButton"]
    struct GuideButton;

    impl GuideButton {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }
    }
);

impl GuideButton {
    fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let this = Self::alloc(mtm);
        unsafe { msg_send![this, initWithFrame: frame] }
    }
}

define_class!(
    /// Target for the panel's buttons.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "VitrailGuideActions"]
    struct GuideActions;

    unsafe impl NSObjectProtocol for GuideActions {}

    impl GuideActions {
        #[unsafe(method(closeGuide:))]
        fn close_guide(&self, _sender: Option<&AnyObject>) {
            // After the click finishes: the button lives in the panel.
            on_main(close);
        }

        #[unsafe(method(revealApp:))]
        fn reveal_app(&self, _sender: Option<&AnyObject>) {
            let url = GUIDE.with(|g| g.borrow().as_ref().map(|g| g.url.clone()));
            if let Some(url) = url {
                NSWorkspace::sharedWorkspace()
                    .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
            }
        }
    }
);

impl GuideActions {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm);
        unsafe { msg_send![this, init] }
    }
}

fn close_button(
    mtm: MainThreadMarker,
    size: GuideSize,
    actions: &GuideActions,
) -> Retained<GuideButton> {
    let button = GuideButton::new(
        mtm,
        ns_rect(size.width - 26.0, size.height - 26.0, 18.0, 18.0),
    );
    button.setBordered(false);
    match NSImage::imageWithSystemSymbolName_accessibilityDescription(
        ns_string!("xmark.circle.fill"),
        Some(ns_string!("Close guide")),
    ) {
        Some(image) => {
            button.setImage(Some(&image));
            button.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
            button.setTitle(ns_string!(""));
        }
        None => button.setTitle(ns_string!("×")),
    }
    button.setContentTintColor(Some(&NSColor::tertiaryLabelColor()));
    button.setToolTip(Some(ns_string!("Close guide")));
    // SAFETY: the target outlives the panel (owned by the guide).
    unsafe {
        button.setTarget(Some(actions.as_ref()));
        button.setAction(Some(objc2::sel!(closeGuide:)));
    }
    button
}

fn reveal_button(
    mtm: MainThreadMarker,
    actions: &GuideActions,
    link: bool,
) -> Retained<GuideButton> {
    let button = GuideButton::new(mtm, ns_rect(0.0, 0.0, 120.0, 20.0));
    if link {
        button.setBordered(false);
        button.setAttributedTitle(&attributed(
            "Reveal in Finder",
            &system_font(11.5, false),
            &NSColor::controlAccentColor(),
        ));
        button.setAlignment(NSTextAlignment::Left);
    } else {
        button.setBezelStyle(NSBezelStyle::Push);
        button.setTitle(ns_string!("Reveal in Finder"));
    }
    // SAFETY: the target outlives the panel (owned by the guide).
    unsafe {
        button.setTarget(Some(actions.as_ref()));
        button.setAction(Some(objc2::sel!(revealApp:)));
    }
    button.sizeToFit();
    button
}

// MARK: - Panel

struct Guide {
    panel: Retained<NSPanel>,
    root: Retained<GuideRoot>,
    tile: Option<Retained<GuideTile>>,
    _actions: Retained<GuideActions>,
    timer: Retained<NSTimer>,
    url: Retained<NSURL>,
    protected_mode: bool,
    size: GuideSize,
    /// System Settings has been seen on screen since the guide opened.
    seen_settings: bool,
    ticks: u32,
    visible: bool,
    target: Option<GuidePoint>,
    bundle_ids: HashMap<i32, Option<String>>,
}

thread_local! {
    static GUIDE: RefCell<Option<Guide>> = const { RefCell::new(None) };
}

static OPEN: AtomicBool = AtomicBool::new(false);
static GRANTED_WHILE_OPEN: AtomicBool = AtomicBool::new(false);

fn with_guide<R>(f: impl FnOnce(&mut Guide) -> R) -> Option<R> {
    GUIDE.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Whether the guide is open.
pub fn is_open() -> bool {
    OPEN.load(Ordering::SeqCst)
}

/// Whether the guide closed itself because access was granted since the
/// last call (clears the flag).
pub fn take_granted_while_open() -> bool {
    GRANTED_WHILE_OPEN.swap(false, Ordering::SeqCst)
}

/// Opens the guide (or refreshes it if already open). Main thread; called
/// from other threads it hops over.
pub fn show() {
    let Some(mtm) = MainThreadMarker::new() else {
        on_main(show);
        return;
    };
    if accessibility::is_trusted() {
        return;
    }
    let protected_mode = !drag_supported();
    let refreshed = with_guide(|g| {
        if g.protected_mode == protected_mode {
            g.seen_settings = false;
            g.ticks = 0;
            g.root.ivars().user_moved.set(false);
            true
        } else {
            false
        }
    });
    if refreshed == Some(true) {
        tick();
        return;
    }
    close();
    GRANTED_WHILE_OPEN.store(false, Ordering::SeqCst);
    let guide = build(mtm, protected_mode);
    GUIDE.with(|cell| *cell.borrow_mut() = Some(guide));
    OPEN.store(true, Ordering::SeqCst);
    tick();
}

/// Dismisses the guide and stops its timer. Main thread; called from other
/// threads it hops over.
pub fn close() {
    if MainThreadMarker::new().is_none() {
        on_main(close);
        return;
    }
    let Some(guide) = GUIDE.with(|cell| cell.try_borrow_mut().ok().and_then(|mut g| g.take()))
    else {
        return;
    };
    OPEN.store(false, Ordering::SeqCst);
    guide.timer.invalidate();
    guide.panel.orderOut(None);
    guide.panel.close();
    // Release the views on a later turn, outside any event they handle.
    RETIRED.with(|r| r.borrow_mut().push(guide));
    on_main(|| RETIRED.with(|r| r.borrow_mut().clear()));
}

thread_local! {
    static RETIRED: RefCell<Vec<Guide>> = const { RefCell::new(Vec::new()) };
}

fn build(mtm: MainThreadMarker, protected_mode: bool) -> Guide {
    let path = app_bundle_path();
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    let icon = app_icon(mtm, &path);
    let size = if protected_mode {
        PROTECTED_PANEL
    } else {
        DRAG_PANEL
    };

    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(mtm),
        ns_rect(0.0, 0.0, size.width, size.height),
        NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
        NSBackingStoreType::Buffered,
        false,
    );
    // SAFETY: the guide keeps its own strong reference.
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setFloatingPanel(true);
    panel.setBecomesKeyOnlyIfNeeded(true);
    panel.setLevel(NSFloatingWindowLevel);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::MoveToActiveSpace
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setHasShadow(true);
    panel.setHidesOnDeactivate(false);
    panel.setMovableByWindowBackground(false);
    panel.setAnimationBehavior(NSWindowAnimationBehavior::UtilityWindow);
    panel.setTitle(ns_string!("Vitrail Permission Guide"));

    let root = GuideRoot::new(mtm, size);
    let actions = GuideActions::new(mtm);
    let list = accessibility::privacy_list_name();
    let tile = if protected_mode {
        layout_protected(mtm, &root, size, &icon, &actions, list);
        None
    } else {
        Some(layout_drag(mtm, &root, size, &url, &icon, &actions, list))
    };
    root.addSubview(&close_button(mtm, size, &actions));
    panel.setContentView(Some(&root));

    let block = RcBlock::new(|_timer: NonNull<NSTimer>| tick());
    // SAFETY: the timer runs on the main run loop, where the block is used.
    let timer = unsafe {
        NSTimer::scheduledTimerWithTimeInterval_repeats_block(TICK_SECONDS, true, &block)
    };
    timer.setTolerance(0.05);

    Guide {
        panel,
        root,
        tile,
        _actions: actions,
        timer,
        url,
        protected_mode,
        size,
        seen_settings: false,
        ticks: 0,
        visible: false,
        target: None,
        bundle_ids: HashMap::new(),
    }
}

fn layout_drag(
    mtm: MainThreadMarker,
    root: &GuideRoot,
    size: GuideSize,
    url: &NSURL,
    icon: &NSImage,
    actions: &GuideActions,
    list: &str,
) -> Retained<GuideTile> {
    let tile_y = ((size.height - TILE_SIZE.height) / 2.0).round();
    let tile = GuideTile::new(
        mtm,
        ns_rect(16.0, tile_y, TILE_SIZE.width, TILE_SIZE.height),
        url.retain(),
        icon.retain(),
    );
    root.addSubview(&tile);

    let arrow = NSTextField::labelWithString(ns_string!("↖"), mtm);
    arrow.setFont(Some(&system_font(17.0, false)));
    arrow.setTextColor(Some(&NSColor::secondaryLabelColor()));
    arrow.setFrame(ns_rect(179.0, tile_y + 10.0, 22.0, 26.0));
    root.addSubview(&arrow);

    let x = 206.0;
    let width = size.width - x - 30.0;
    let title = label(
        mtm,
        "Drag Vitrail into the list",
        &system_font(13.5, true),
        &NSColor::labelColor(),
    );
    let title_h = fit_label(&title, width);
    let helper = label(
        mtm,
        &format!("Drop it onto “{list}”, then toggle the switch on."),
        &system_font(11.5, false),
        &NSColor::secondaryLabelColor(),
    );
    let helper_h = fit_label(&helper, width);
    let reveal = reveal_button(mtm, actions, true);
    let reveal_h = reveal.frame().size.height;
    let reveal_w = reveal.frame().size.width;

    let total = title_h + 3.0 + helper_h + 4.0 + reveal_h;
    let mut y = ((size.height + total) / 2.0).round();
    y -= title_h;
    title.setFrame(ns_rect(x, y, width, title_h));
    y -= 3.0 + helper_h;
    helper.setFrame(ns_rect(x, y, width, helper_h));
    y -= 4.0 + reveal_h;
    // Borderless buttons pad their title a little; line it up with the text.
    reveal.setFrame(ns_rect(x - 1.0, y, reveal_w, reveal_h));
    root.addSubview(&title);
    root.addSubview(&helper);
    root.addSubview(&reveal);
    tile
}

fn layout_protected(
    mtm: MainThreadMarker,
    root: &GuideRoot,
    size: GuideSize,
    icon: &NSImage,
    actions: &GuideActions,
    list: &str,
) {
    let image = NSImageView::imageViewWithImage(icon, mtm);
    image.setFrame(ns_rect(
        16.0,
        ((size.height - 32.0) / 2.0).round(),
        32.0,
        32.0,
    ));
    root.addSubview(&image);

    let reveal = reveal_button(mtm, actions, false);
    let reveal_frame = reveal.frame();
    let reveal_x = size.width - 34.0 - reveal_frame.size.width;
    reveal.setFrame(ns_rect(
        reveal_x,
        ((size.height - reveal_frame.size.height) / 2.0).round(),
        reveal_frame.size.width,
        reveal_frame.size.height,
    ));

    let x = 58.0;
    let width = reveal_x - x - 12.0;
    let title = label(
        mtm,
        &format!("Click + in “{list}” and select Vitrail"),
        &system_font(13.0, true),
        &NSColor::labelColor(),
    );
    let title_h = fit_label(&title, width);
    let helper = label(
        mtm,
        "Then toggle the switch on. This guide closes by itself.",
        &system_font(11.0, false),
        &NSColor::secondaryLabelColor(),
    );
    let helper_h = fit_label(&helper, width);
    let total = title_h + 2.0 + helper_h;
    let mut y = ((size.height + total) / 2.0).round() - title_h;
    title.setFrame(ns_rect(x, y, width, title_h));
    y -= 2.0 + helper_h;
    helper.setFrame(ns_rect(x, y, width, helper_h));
    root.addSubview(&title);
    root.addSubview(&helper);
    root.addSubview(&reveal);
}

// MARK: - Tracking

/// Number of a CGWindow dictionary entry.
fn number_for(dict: &NSDictionary<NSString, AnyObject>, key: &CFString) -> Option<f64> {
    // SAFETY: CFString and NSString are toll-free bridged.
    let key: &NSString = unsafe { &*(key as *const CFString).cast::<NSString>() };
    let value = dict.objectForKey(key)?;
    value.downcast_ref::<NSNumber>().map(|n| n.as_f64())
}

fn string_for(dict: &NSDictionary<NSString, AnyObject>, key: &CFString) -> Option<String> {
    // SAFETY: CFString and NSString are toll-free bridged.
    let key: &NSString = unsafe { &*(key as *const CFString).cast::<NSString>() };
    let value = dict.objectForKey(key)?;
    value.downcast_ref::<NSString>().map(|s| s.to_string())
}

fn bounds_for(dict: &NSDictionary<NSString, AnyObject>) -> Option<GuideRect> {
    // SAFETY: CFString and NSString are toll-free bridged; the bounds value
    // is a CFDictionary as documented.
    unsafe {
        let key: &NSString = &*(kCGWindowBounds as *const CFString).cast::<NSString>();
        let value = dict.objectForKey(key)?;
        let cf: &CFDictionary = &*(Retained::as_ptr(&value)).cast::<CFDictionary>();
        let mut rect = CGRect::default();
        CGRectMakeWithDictionaryRepresentation(Some(cf), &mut rect).then_some(GuideRect::new(
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        ))
    }
}

/// On-screen windows, front to back, in AppKit coordinates.
fn list_windows(
    mtm: MainThreadMarker,
    bundle_ids: &mut HashMap<i32, Option<String>>,
) -> Vec<GuideWindowInfo> {
    let options =
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(array) = CGWindowListCopyWindowInfo(options, 0) else {
        return Vec::new();
    };
    // SAFETY: CFArray of CFDictionary is toll-free bridged to NSArray of
    // NSDictionary; `array` keeps it alive for this function.
    let array: &NSArray<NSDictionary<NSString, AnyObject>> =
        unsafe { &*CFRetained::as_ptr(&array).as_ptr().cast() };
    let primary_height = NSScreen::screens(mtm)
        .firstObject()
        .map_or(0.0, |s| s.frame().size.height);

    let mut out = Vec::with_capacity(array.count());
    for dict in array.iter() {
        // SAFETY: Core Graphics' window dictionary key constants.
        let (pid, layer, alpha, owner) = unsafe {
            (
                number_for(&dict, kCGWindowOwnerPID),
                number_for(&dict, kCGWindowLayer),
                number_for(&dict, kCGWindowAlpha),
                string_for(&dict, kCGWindowOwnerName),
            )
        };
        let (Some(pid), Some(bounds)) = (pid, bounds_for(&dict)) else {
            continue;
        };
        let pid = pid as i32;
        let bundle_id = bundle_ids
            .entry(pid)
            .or_insert_with(|| {
                NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
                    .and_then(|app| app.bundleIdentifier())
                    .map(|id| id.to_string())
            })
            .clone();
        out.push(GuideWindowInfo {
            pid,
            bundle_id,
            owner_name: owner.unwrap_or_default(),
            layer: layer.unwrap_or(0.0) as i32,
            alpha: alpha.unwrap_or(1.0),
            bounds: quartz_to_appkit(bounds, primary_height),
        });
    }
    out
}

/// The visible frame of the screen showing most of `rect`.
fn visible_frame_for(mtm: MainThreadMarker, rect: GuideRect) -> GuideRect {
    let center = GuidePoint::new(rect.mid_x(), rect.mid_y());
    let screens = NSScreen::screens(mtm);
    let to_rect = |f: NSRect| GuideRect::new(f.origin.x, f.origin.y, f.size.width, f.size.height);
    screens
        .iter()
        .find(|s| to_rect(s.frame()).contains(center))
        .or_else(|| NSScreen::mainScreen(mtm))
        .map_or(GuideRect::new(0.0, 0.0, 1440.0, 900.0), |s| {
            to_rect(s.visibleFrame())
        })
}

fn settings_running() -> bool {
    NSRunningApplication::runningApplicationsWithBundleIdentifier(ns_string!(
        "com.apple.systempreferences"
    ))
    .count()
        > 0
}

enum Step {
    Keep,
    Hide,
    Show(Option<GuidePoint>),
    Close,
}

fn tick() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    if !is_open() {
        return;
    }
    if accessibility::is_trusted() {
        GRANTED_WHILE_OPEN.store(true, Ordering::SeqCst);
        close();
        return;
    }
    let own_pid = NSProcessInfo::processInfo().processIdentifier();
    let frontmost = NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .map(|app| app.processIdentifier());

    let step = with_guide(|g| {
        g.ticks += 1;
        let windows = list_windows(mtm, &mut g.bundle_ids);
        let analysis = analyze_windows(&windows, own_pid);
        match analysis.settings {
            Some(settings) => {
                g.seen_settings = true;
                let in_front = frontmost.is_none() || frontmost == analysis.settings_pid;
                if !analysis.guide_visible() || !in_front {
                    return Step::Hide;
                }
                if g.root.ivars().user_moved.get() {
                    return Step::Show(None);
                }
                let visible = visible_frame_for(mtm, settings);
                Step::Show(Some(compute_guide_origin(
                    settings,
                    visible,
                    g.size,
                    g.protected_mode,
                )))
            }
            None if g.seen_settings => {
                // Minimized, hidden or on another Space: wait. Quit: done.
                if settings_running() {
                    Step::Hide
                } else {
                    Step::Close
                }
            }
            None => {
                // Still launching. After ~2 s show the guide anyway (bottom
                // right of the main screen); give up after a minute.
                if g.ticks > 240 && !settings_running() {
                    Step::Close
                } else if g.ticks > 8 && !g.visible {
                    let main = NSScreen::mainScreen(mtm).map_or(
                        GuideRect::new(0.0, 0.0, 1440.0, 900.0),
                        |s| {
                            let f = s.visibleFrame();
                            GuideRect::new(f.origin.x, f.origin.y, f.size.width, f.size.height)
                        },
                    );
                    Step::Show(Some(GuidePoint::new(
                        main.max_x() - g.size.width - 24.0,
                        main.y + 24.0,
                    )))
                } else {
                    Step::Keep
                }
            }
        }
    });

    match step {
        None | Some(Step::Keep) => {}
        Some(Step::Close) => close(),
        Some(Step::Hide) => {
            with_guide(|g| {
                if g.visible {
                    g.panel.orderOut(None);
                    g.visible = false;
                }
            });
        }
        Some(Step::Show(origin)) => {
            with_guide(|g| present(g, origin));
        }
    }
}

/// Shows the panel (fading in) and moves it to `origin` (gliding).
fn present(g: &mut Guide, origin: Option<GuidePoint>) {
    let frame_at = |p: GuidePoint| ns_rect(p.x.round(), p.y.round(), g.size.width, g.size.height);
    if !g.visible {
        if let Some(p) = origin {
            g.panel.setFrame_display(frame_at(p), false);
            g.target = Some(p);
        }
        g.panel.setAlphaValue(0.0);
        g.panel.orderFrontRegardless();
        g.panel.invalidateShadow();
        NSAnimationContext::runAnimationGroup(&RcBlock::new(|ctx: NonNull<NSAnimationContext>| {
            // SAFETY: AppKit passes a valid context for the block's duration.
            unsafe { ctx.as_ref() }.setDuration(0.18);
        }));
        g.panel.animator().setAlphaValue(1.0);
        g.visible = true;
        return;
    }
    let Some(p) = origin else {
        return;
    };
    if g.target.is_some_and(|t| t.distance(&p) < 0.5) {
        return;
    }
    g.target = Some(p);
    let frame = frame_at(p);
    let panel = g.panel.clone();
    NSAnimationContext::runAnimationGroup(&RcBlock::new(
        move |ctx: NonNull<NSAnimationContext>| {
            // SAFETY: AppKit passes a valid context for the block's duration.
            unsafe { ctx.as_ref() }.setDuration(0.16);
            panel.animator().setFrame_display(frame, true);
        },
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: GuideRect = GuideRect::new(0.0, 0.0, 1512.0, 944.0);

    fn window(pid: i32, bundle: &str, layer: i32, bounds: GuideRect) -> GuideWindowInfo {
        GuideWindowInfo {
            pid,
            bundle_id: Some(bundle.to_string()),
            owner_name: String::new(),
            layer,
            alpha: 1.0,
            bounds,
        }
    }

    fn settings_window() -> GuideWindowInfo {
        window(
            500,
            SETTINGS_BUNDLE_ID,
            0,
            GuideRect::new(300.0, 200.0, 715.0, 600.0),
        )
    }

    #[test]
    fn drag_follows_macos_version() {
        assert!(drag_supported_for((14, 6, 0)));
        assert!(drag_supported_for((26, 4, 1)));
        assert!(drag_supported_for((27, 0, 0)));
        assert!(drag_supported_for((27, 2, 9)));
        assert!(!drag_supported_for((27, 3, 0)));
        assert!(!drag_supported_for((28, 0, 0)));
        let _ = drag_supported();
    }

    #[test]
    fn drag_mode_docks_bottom_right_of_settings() {
        let settings = GuideRect::new(300.0, 200.0, 715.0, 600.0);
        let p = compute_guide_origin(settings, SCREEN, DRAG_PANEL, false);
        assert_eq!(p, GuidePoint::new(1015.0 - 460.0 - 16.0, 216.0));
        // Fully inside System Settings.
        let panel = GuideRect::new(p.x, p.y, DRAG_PANEL.width, DRAG_PANEL.height);
        assert!(panel.x >= settings.x && panel.max_x() <= settings.max_x());
        assert!(panel.y >= settings.y && panel.max_y() <= settings.max_y());
    }

    #[test]
    fn drag_mode_clamps_to_visible_frame() {
        // System Settings hanging off the bottom-right corner.
        let settings = GuideRect::new(1200.0, -300.0, 715.0, 600.0);
        let p = compute_guide_origin(settings, SCREEN, DRAG_PANEL, false);
        assert_eq!(p.x, 1512.0 - 460.0 - 8.0);
        assert_eq!(p.y, 8.0);
        // And off the left edge with a narrow window.
        let narrow = GuideRect::new(-200.0, 300.0, 300.0, 500.0);
        let p = compute_guide_origin(narrow, SCREEN, DRAG_PANEL, false);
        assert_eq!(p.x, 8.0);
        assert_eq!(p.y, 316.0);
    }

    #[test]
    fn protected_mode_stacks_above_settings() {
        let settings = GuideRect::new(300.0, 200.0, 715.0, 600.0);
        let p = compute_guide_origin(settings, SCREEN, PROTECTED_PANEL, true);
        assert_eq!(p.x, settings.mid_x() - 240.0);
        assert_eq!(p.y, 812.0);
        assert!(p.y >= settings.max_y());
    }

    #[test]
    fn protected_mode_goes_below_without_room_above() {
        let settings = GuideRect::new(300.0, 250.0, 715.0, 690.0);
        let p = compute_guide_origin(settings, SCREEN, PROTECTED_PANEL, true);
        assert_eq!(p.y, 250.0 - 12.0 - 76.0);
        assert!(p.y + PROTECTED_PANEL.height <= settings.y);
    }

    #[test]
    fn protected_mode_never_covers_settings_bottom_band() {
        // Fills the screen: no room above or below.
        let settings = GuideRect::new(0.0, 0.0, 1512.0, 944.0);
        let p = compute_guide_origin(settings, SCREEN, PROTECTED_PANEL, true);
        assert!(p.y >= settings.y + SETTINGS_BOTTOM_BAND);
        assert!(p.y + PROTECTED_PANEL.height <= SCREEN.max_y() - SCREEN_MARGIN);
        assert!(p.x >= SCREEN_MARGIN);
    }

    #[test]
    fn quartz_rects_flip_to_appkit() {
        let q = GuideRect::new(100.0, 50.0, 700.0, 600.0);
        assert_eq!(
            quartz_to_appkit(q, 982.0),
            GuideRect::new(100.0, 332.0, 700.0, 600.0)
        );
    }

    #[test]
    fn settings_alone_shows_the_guide() {
        let a = analyze_windows(&[settings_window()], 42);
        assert_eq!(a.settings, Some(settings_window().bounds));
        assert_eq!(a.settings_pid, Some(500));
        assert_eq!(a.blocker, None);
        assert!(a.guide_visible());
    }

    #[test]
    fn no_settings_hides_the_guide() {
        let other = window(7, "com.apple.finder", 0, SCREEN);
        let a = analyze_windows(&[other], 42);
        assert_eq!(a.settings, None);
        assert!(!a.guide_visible());
    }

    #[test]
    fn modal_sheet_hides_the_guide() {
        let sheet = window(
            500,
            SETTINGS_BUNDLE_ID,
            0,
            GuideRect::new(420.0, 520.0, 460.0, 260.0),
        );
        let a = analyze_windows(&[sheet, settings_window()], 42);
        assert_eq!(a.settings, Some(settings_window().bounds));
        assert_eq!(a.blocker, Some(Blocker::Sheet));
        assert!(!a.guide_visible());
    }

    #[test]
    fn authentication_prompt_hides_the_guide() {
        let prompt = window(
            90,
            "com.apple.SecurityAgent",
            2002,
            GuideRect::new(600.0, 400.0, 260.0, 300.0),
        );
        let a = analyze_windows(&[prompt, settings_window()], 42);
        assert_eq!(a.blocker, Some(Blocker::Authentication));
        assert!(!a.guide_visible());

        // Matched by owner name when the bundle id is unknown.
        let mut touch_id = window(91, "", 0, GuideRect::new(600.0, 400.0, 260.0, 300.0));
        touch_id.bundle_id = None;
        touch_id.owner_name = "coreautha".into();
        let a = analyze_windows(&[settings_window(), touch_id], 42);
        assert_eq!(a.blocker, Some(Blocker::Authentication));

        let ui_agent = window(
            92,
            "com.apple.coreservices.uiagent",
            8,
            GuideRect::new(500.0, 500.0, 420.0, 180.0),
        );
        let a = analyze_windows(&[ui_agent, settings_window()], 42);
        assert_eq!(a.blocker, Some(Blocker::Authentication));
    }

    #[test]
    fn own_and_background_windows_are_ignored() {
        let own_panel = window(
            42,
            "com.vitrail.app",
            3,
            GuideRect::new(540.0, 216.0, 460.0, 104.0),
        );
        let own_window = window(
            42,
            "com.vitrail.app",
            0,
            GuideRect::new(320.0, 220.0, 800.0, 600.0),
        );
        let behind = window(
            7,
            "com.apple.finder",
            0,
            GuideRect::new(350.0, 250.0, 500.0, 400.0),
        );
        let settings_behind_sheet = window(
            500,
            SETTINGS_BUNDLE_ID,
            0,
            GuideRect::new(420.0, 520.0, 460.0, 260.0),
        );
        let menu_bar = window(
            1,
            "com.apple.controlcenter",
            25,
            GuideRect::new(0.0, 944.0, 1512.0, 38.0),
        );
        let a = analyze_windows(
            &[
                own_panel,
                own_window,
                menu_bar,
                settings_window(),
                behind,
                // Behind the main window: not a sheet.
                settings_behind_sheet,
            ],
            42,
        );
        assert_eq!(a.settings, Some(settings_window().bounds));
        assert_eq!(a.blocker, None);
        assert!(a.guide_visible());
    }

    #[test]
    fn transparent_and_tiny_settings_windows_are_skipped() {
        let mut ghost = settings_window();
        ghost.alpha = 0.0;
        let a = analyze_windows(&[ghost], 42);
        assert_eq!(a.settings, None);

        let small = window(
            500,
            SETTINGS_BUNDLE_ID,
            0,
            GuideRect::new(0.0, 0.0, 200.0, 100.0),
        );
        let a = analyze_windows(&[small], 42);
        assert_eq!(a.settings, None);

        let mut by_name = settings_window();
        by_name.bundle_id = None;
        by_name.owner_name = "System Settings".into();
        assert!(analyze_windows(&[by_name], 42).guide_visible());
    }

    #[test]
    fn bundle_path_resolution() {
        let none = |_: &Path| false;
        let app = Path::new("/Applications/Vitrail.app");
        assert_eq!(resolve_bundle_path(app, None, None, &none), app);

        let exe = Path::new("/Applications/Vitrail.app/Contents/MacOS/vitrail");
        assert_eq!(
            resolve_bundle_path(
                Path::new("/Applications/Vitrail.app/Contents/MacOS"),
                Some(exe),
                None,
                &none
            ),
            app
        );

        let dev_exe = Path::new("/src/vitrail/target/debug/vitrail");
        let dev_dir = Path::new("/src/vitrail/target/debug");
        let only_dist = |p: &Path| p == Path::new("/src/vitrail/dist/Vitrail.app");
        assert_eq!(
            resolve_bundle_path(
                dev_dir,
                Some(dev_exe),
                Some(Path::new("/src/vitrail")),
                &only_dist
            ),
            Path::new("/src/vitrail/dist/Vitrail.app")
        );
        // cwd elsewhere: found from the executable's ancestors.
        assert_eq!(
            resolve_bundle_path(dev_dir, Some(dev_exe), Some(Path::new("/tmp")), &only_dist),
            Path::new("/src/vitrail/dist/Vitrail.app")
        );
        // Nothing built: the executable itself.
        assert_eq!(
            resolve_bundle_path(dev_dir, Some(dev_exe), Some(Path::new("/tmp")), &none),
            dev_exe
        );
    }
}
