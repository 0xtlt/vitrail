//! Connected displays, in Vitrail's screen order (left to right, then top to
//! bottom), and the current [`DisplaySetup`].

use crate::config::{DisplayDescriptor, DisplaySetup, Spacing};
use crate::geometry::{self, Rect};

/// One connected display.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenInfo {
    /// 1-based, as used by `WindowRule::screen`.
    pub index: u32,
    pub display_id: u32,
    pub name: String,
    pub is_builtin: bool,
    /// The screen with the menu bar.
    pub is_primary: bool,
    pub scale: f64,
    /// CGDisplayBounds (global, top-left origin).
    pub bounds: Rect,
    /// NSScreen.frame (bottom-left origin).
    pub frame: Rect,
    /// NSScreen.visibleFrame (bottom-left origin, minus menu bar and Dock).
    pub visible_frame: Rect,
}

impl ScreenInfo {
    pub fn descriptor(&self) -> DisplayDescriptor {
        DisplayDescriptor {
            name: self.name.clone(),
            is_builtin: self.is_builtin,
            is_primary: self.is_primary,
            scale: self.scale,
            frame: self.bounds,
        }
    }
}

/// Connected displays in screen order.
///
/// On the main thread this reads `NSScreen.screens`. Elsewhere (tests, a
/// background thread) it returns the last main-thread result, or — before
/// there is one — what CoreGraphics alone knows (generic names).
pub fn screens() -> Vec<ScreenInfo> {
    match objc2::MainThreadMarker::new() {
        Some(mtm) => {
            let screens = appkit_screens(mtm);
            *lock_cache() = Some(screens.clone());
            screens
        }
        None => lock_cache().clone().unwrap_or_else(core_graphics_screens),
    }
}

static CACHE: std::sync::Mutex<Option<Vec<ScreenInfo>>> = std::sync::Mutex::new(None);

fn lock_cache() -> std::sync::MutexGuard<'static, Option<Vec<ScreenInfo>>> {
    CACHE.lock().unwrap_or_else(|e| e.into_inner())
}

fn rect(r: objc2_core_foundation::CGRect) -> Rect {
    Rect::new(r.origin.x, r.origin.y, r.size.width, r.size.height)
}

/// Sorts left to right, then top to bottom, then by display id (the order
/// Vitrail has always used: `screen = 1` is the left-most display).
fn sort_in_screen_order(screens: &mut [ScreenInfo]) {
    screens.sort_by(|a, b| {
        a.bounds
            .min_x()
            .total_cmp(&b.bounds.min_x())
            .then(a.bounds.min_y().total_cmp(&b.bounds.min_y()))
            .then(a.display_id.cmp(&b.display_id))
    });
    for (i, screen) in screens.iter_mut().enumerate() {
        screen.index = i as u32 + 1;
    }
}

fn appkit_screens(mtm: objc2::MainThreadMarker) -> Vec<ScreenInfo> {
    use objc2_app_kit::NSScreen;
    use objc2_core_graphics::{CGDisplayBounds, CGDisplayIsBuiltin, CGMainDisplayID};
    use objc2_foundation::{NSNumber, NSString};

    let key = NSString::from_str("NSScreenNumber");
    let main_display = CGMainDisplayID();
    let all = NSScreen::screens(mtm);
    let mut out: Vec<ScreenInfo> = all
        .iter()
        .enumerate()
        .map(|(position, screen)| {
            let display_id = screen
                .deviceDescription()
                .objectForKey(&key)
                .and_then(|n| n.downcast::<NSNumber>().ok())
                .map(|n| n.unsignedIntValue());
            let frame = rect(screen.frame());
            let bounds = display_id
                .map(|id| rect(CGDisplayBounds(id)))
                .filter(|b| !b.is_empty() && b.x.is_finite() && b.y.is_finite())
                .unwrap_or(frame);
            // The menu-bar screen: CoreGraphics' main display (always at the
            // global origin), which AppKit also lists first.
            let is_primary = match display_id {
                Some(id) => id == main_display,
                None => position == 0,
            };
            ScreenInfo {
                index: 0,
                display_id: display_id.unwrap_or(0),
                name: screen.localizedName().to_string(),
                is_builtin: display_id.is_some_and(|id| CGDisplayIsBuiltin(id)),
                is_primary,
                scale: screen.backingScaleFactor(),
                bounds,
                frame,
                visible_frame: rect(screen.visibleFrame()),
            }
        })
        .collect();
    if !out.is_empty() && !out.iter().any(|s| s.is_primary) {
        out[0].is_primary = true;
    }
    sort_in_screen_order(&mut out);
    out
}

/// Headless fallback: CoreGraphics only (no localized names, no Dock / menu
/// bar insets).
fn core_graphics_screens() -> Vec<ScreenInfo> {
    use objc2_core_graphics::{
        CGDisplayBounds, CGDisplayCopyDisplayMode, CGDisplayIsBuiltin, CGDisplayMode,
        CGGetActiveDisplayList, CGMainDisplayID,
    };

    let mut ids = [0u32; 16];
    let mut count = 0u32;
    // SAFETY: the buffer holds `ids.len()` display ids.
    let err = unsafe { CGGetActiveDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut count) };
    if err.0 != 0 {
        return Vec::new();
    }
    let main_display = CGMainDisplayID();
    let primary_height = rect(CGDisplayBounds(main_display)).height;
    let mut out: Vec<ScreenInfo> = ids[..count as usize]
        .iter()
        .map(|&id| {
            let bounds = rect(CGDisplayBounds(id));
            let mode = CGDisplayCopyDisplayMode(id);
            let points = CGDisplayMode::width(mode.as_deref()) as f64;
            let pixels = CGDisplayMode::pixel_width(mode.as_deref()) as f64;
            let scale = if points > 0.0 { pixels / points } else { 1.0 };
            // CoreGraphics (top-left) → AppKit (bottom-left) coordinates.
            let frame = Rect::new(
                bounds.x,
                primary_height - bounds.y - bounds.height,
                bounds.width,
                bounds.height,
            );
            let is_builtin = CGDisplayIsBuiltin(id);
            ScreenInfo {
                index: 0,
                display_id: id,
                name: if is_builtin {
                    "Built-in Display".into()
                } else {
                    "Display".into()
                },
                is_builtin,
                is_primary: id == main_display,
                scale,
                bounds,
                frame,
                visible_frame: frame,
            }
        })
        .collect();
    sort_in_screen_order(&mut out);
    out
}

/// The current display setup (what layout variants are matched against).
pub fn current_display_setup() -> DisplaySetup {
    DisplaySetup::new(screens().iter().map(ScreenInfo::descriptor).collect())
}

/// Screen `index` (1-based); out of range → the primary screen.
pub fn screen_at(index: u32) -> Option<ScreenInfo> {
    let all = screens();
    all.iter()
        .find(|s| s.index == index)
        .or_else(|| all.iter().find(|s| s.is_primary))
        .or(all.first())
        .cloned()
}

/// The Accessibility frame for a percentage tile on screen `screen_index`.
pub fn tile_frame(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    screen_index: u32,
    spacing: Spacing,
) -> Option<Rect> {
    let target = screen_at(screen_index)?;
    let primary_height = screens()
        .iter()
        .find(|s| s.is_primary)
        .map(|s| s.frame.height)
        .unwrap_or(target.frame.height);
    let gap = geometry::spacing_pixels(spacing, target.visible_frame);
    Some(geometry::tile_frame(
        target.visible_frame,
        primary_height,
        x,
        y,
        width,
        height,
        gap,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(id: u32, x: f64, y: f64) -> ScreenInfo {
        let bounds = Rect::new(x, y, 1000.0, 800.0);
        ScreenInfo {
            index: 0,
            display_id: id,
            name: format!("D{id}"),
            is_builtin: false,
            is_primary: x == 0.0 && y == 0.0,
            scale: 2.0,
            bounds,
            frame: bounds,
            visible_frame: bounds,
        }
    }

    #[test]
    fn screen_order_is_left_to_right_then_top_to_bottom_then_id() {
        let mut all = vec![
            screen(7, 1000.0, 0.0),
            screen(3, -1000.0, 200.0),
            screen(9, 0.0, 0.0),
            screen(5, 1000.0, -800.0),
            screen(2, 0.0, 0.0),
        ];
        sort_in_screen_order(&mut all);
        let ids: Vec<u32> = all.iter().map(|s| s.display_id).collect();
        assert_eq!(ids, vec![3, 2, 9, 5, 7]);
        let indexes: Vec<u32> = all.iter().map(|s| s.index).collect();
        assert_eq!(indexes, vec![1, 2, 3, 4, 5]);
    }

    #[test]
    fn signature_encoding_matches_v2() {
        let info = ScreenInfo {
            index: 1,
            display_id: 1,
            name: "Built-in Retina Display".into(),
            is_builtin: true,
            is_primary: true,
            scale: 2.0,
            bounds: Rect::new(0.0, 0.0, 1512.0, 982.0),
            frame: Rect::new(0.0, 0.0, 1512.0, 982.0),
            visible_frame: Rect::new(0.0, 0.0, 1512.0, 949.0),
        };
        assert_eq!(
            DisplaySetup::new(vec![info.descriptor()]).signature(),
            "name=Built-in Retina Display;kind=builtin;primary=1;scale=2;frame=0,0,1512,982"
        );
    }

    #[test]
    fn screens_off_the_main_thread_do_not_panic() {
        let all = screens();
        for (i, s) in all.iter().enumerate() {
            assert_eq!(s.index, i as u32 + 1);
        }
        let _ = current_display_setup();
    }
}
