//! Moving and resizing other apps' windows through the Accessibility API.

use std::collections::HashSet;
use std::ptr::NonNull;
use std::time::Duration;

use objc2::rc::Retained;
use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication};
use objc2_application_services::{AXError, AXUIElement, AXValue, AXValueType};
use objc2_core_foundation::{CFArray, CFBoolean, CFRetained, CFString, CFType, CGPoint, CGSize};

use super::{accessibility, apps, screens};
use crate::config::{DisplaySetup, Layout, Spacing, WindowRule};
use crate::geometry::Rect;
use crate::state::{LayoutApplyReport, RunningAppInfo};

/// Applies the variant of `layout` (index `layout_index`) matching `setup`:
/// launches missing apps, moves/resizes their windows, and hides other apps
/// when `hide_others`. Main thread.
pub fn apply_layout(
    layout_index: usize,
    layout: &Layout,
    setup: &DisplaySetup,
    spacing: Spacing,
    hide_others: bool,
) -> LayoutApplyReport {
    let variant = layout.matching_variant(setup);
    let mut report = LayoutApplyReport {
        layout_index,
        layout_name: layout.name.clone(),
        variant_name: variant.map(|v| v.name.clone()),
        ..Default::default()
    };
    let Some(variant) = variant else {
        return report;
    };
    if !accessibility::is_trusted() {
        report
            .errors
            .push("Accessibility permission is required to move windows".into());
        return report;
    }
    apply_rules(&variant.windows, spacing, hide_others, &mut report);
    report
}

// MARK: - Placement

struct Target {
    app: Retained<NSRunningApplication>,
    app_element: CFRetained<AXUIElement>,
    window: CFRetained<AXUIElement>,
    rule: WindowRule,
}

fn apply_rules(
    rules: &[WindowRule],
    spacing: Spacing,
    hide_others: bool,
    report: &mut LayoutApplyReport,
) {
    let running = apps::regular_running_apps();
    let mut targets: Vec<Target> = Vec::new();
    // Windows already given to an earlier rule (`CFEqual` identity).
    let mut used: Vec<CFRetained<AXUIElement>> = Vec::new();

    for rule in rules {
        let candidates: Vec<&(Retained<NSRunningApplication>, RunningAppInfo)> = running
            .iter()
            .filter(|(_, info)| apps::matches(&rule.app, info))
            .collect();
        if candidates.is_empty() {
            if report.launched.contains(&rule.app) || report.missing.contains(&rule.app) {
                continue;
            }
            if apps::launch(&rule.app) {
                report.launched.push(rule.app.clone());
            } else {
                report.missing.push(rule.app.clone());
            }
            continue;
        }

        match find_window(&candidates, rule, &used) {
            Some((app, app_element, window)) => {
                used.push(window.clone());
                targets.push(Target {
                    app,
                    app_element,
                    window,
                    rule: rule.clone(),
                });
            }
            None => report.errors.push(match &rule.title {
                Some(title) => format!("{}: no window titled “{title}”", rule.app),
                None => format!("{}: no window", rule.app),
            }),
        }
    }

    // Hidden apps' windows can't be moved: unhide, then give AppKit a beat.
    let mut unhid = false;
    let mut seen = HashSet::new();
    for target in &targets {
        if seen.insert(target.app.processIdentifier()) && target.app.isHidden() {
            target.app.unhide();
            unhid = true;
        }
    }
    if unhid {
        std::thread::sleep(Duration::from_millis(80));
    }

    for target in &targets {
        let Some(frame) = screens::tile_frame(
            target.rule.x,
            target.rule.y,
            target.rule.width,
            target.rule.height,
            target.rule.screen,
            spacing,
        ) else {
            report
                .errors
                .push(format!("{}: no screen", target.rule.app));
            continue;
        };
        if is_minimized(&target.window) {
            set_bool(&target.window, "AXMinimized", false);
        }
        match set_frame(&target.app_element, &target.window, frame) {
            Ok(()) => {
                if !report.placed.contains(&target.rule.app) {
                    report.placed.push(target.rule.app.clone());
                }
            }
            Err(err) => report.errors.push(format!(
                "{}: could not move the window (AX error {})",
                target.rule.app, err.0
            )),
        }
    }

    // First rule = bottom-most, last = top-most.
    // Raise targets before hiding others so macOS never refuses to hide the
    // previously frontmost app when another app is taking focus.
    let mut previous_pid = None;
    for target in &targets {
        let pid = target.app.processIdentifier();
        if previous_pid.is_some_and(|p| p != pid) {
            // Activation is asynchronous; let the previous one land first.
            std::thread::sleep(Duration::from_millis(40));
        }
        previous_pid = Some(pid);
        target
            .app
            .activateWithOptions(NSApplicationActivationOptions::empty());
        // macOS 14+ may ignore activation requests from a background app;
        // the Accessibility route brings the app forward regardless.
        set_bool(&target.app_element, "AXFrontmost", true);
        set_bool(&target.window, "AXMain", true);
        perform(&target.window, "AXRaise");
    }

    if hide_others {
        hide_unlisted(&running, &targets, &used);
    }
}

/// Hides every regular app not in `targets` and minimizes any extra unlisted
/// standard windows (including windows of apps macOS refuses to hide, such as
/// the last active app when applying an empty layout).
fn hide_unlisted(
    running: &[(Retained<NSRunningApplication>, RunningAppInfo)],
    targets: &[Target],
    used: &[CFRetained<AXUIElement>],
) {
    let keep: HashSet<i32> = targets.iter().map(|t| t.app.processIdentifier()).collect();

    // 1. Hide every running regular app that is not part of the layout.
    for (app, _) in running {
        let pid = app.processIdentifier();
        if keep.contains(&pid) {
            continue;
        }
        if !app.isHidden() {
            let hid = app.hide();
            if !hid || !app.isHidden() {
                let ax_app = unsafe { AXUIElement::new_application(pid) };
                let _ = unsafe { ax_app.set_messaging_timeout(0.5) };
                set_bool(&ax_app, "AXHidden", true);
                // macOS refuses to hide the sole remaining active app (e.g. an
                // empty layout clearing the screen); minimize its windows instead.
                if !app.isHidden() {
                    minimize_windows(&ax_app, &[]);
                }
            }
        }
    }

    // 2. For apps that ARE in the layout, minimize any extra standard windows
    // that were not matched by a rule (e.g. a second browser or terminal window).
    let mut cleaned_apps: HashSet<i32> = HashSet::new();
    for target in targets {
        let pid = target.app.processIdentifier();
        if cleaned_apps.insert(pid) {
            minimize_windows(&target.app_element, used);
        }
    }
}

fn minimize_windows(app_element: &AXUIElement, keep_windows: &[CFRetained<AXUIElement>]) {
    for window in windows(app_element) {
        if keep_windows.iter().any(|u| **u == *window) {
            continue;
        }
        if !is_standard_window(&window) || is_minimized(&window) {
            continue;
        }
        set_bool(&window, "AXMinimized", true);
    }
}

fn is_standard_window(window: &AXUIElement) -> bool {
    if let Some(role) = copy_string(window, "AXRole")
        && role != "AXWindow"
    {
        return false;
    }
    matches!(
        copy_string(window, "AXSubrole").as_deref(),
        Some("AXStandardWindow") | None
    )
}

type Found = (
    Retained<NSRunningApplication>,
    CFRetained<AXUIElement>,
    CFRetained<AXUIElement>,
);

/// The rule's window: the first (title-matching) window of the matching
/// apps, preferring visible windows and ones no earlier rule took.
fn find_window(
    candidates: &[&(Retained<NSRunningApplication>, RunningAppInfo)],
    rule: &WindowRule,
    used: &[CFRetained<AXUIElement>],
) -> Option<Found> {
    let filter = rule
        .title
        .as_deref()
        .map(normalized_spaces)
        .filter(|f| !f.is_empty());
    let mut fallback: Option<Found> = None;

    for (app, _) in candidates {
        let app_element = unsafe { AXUIElement::new_application(app.processIdentifier()) };
        // A hung app must not freeze Vitrail for the 6 s default.
        let _ = unsafe { app_element.set_messaging_timeout(1.0) };
        let mut windows = windows(&app_element);
        if let Some(filter) = &filter {
            windows.retain(|w| title(w).is_some_and(|t| normalized_spaces(&t).contains(filter)));
        }
        // Minimized windows last (stable).
        windows.sort_by_key(is_minimized);
        for window in windows {
            let taken = used.iter().any(|u| **u == *window);
            if !taken {
                return Some((Retained::clone(app), app_element.clone(), window));
            }
            if fallback.is_none() {
                fallback = Some((Retained::clone(app), app_element.clone(), window));
            }
        }
    }
    fallback
}

/// Every Unicode space separator (and tab) as a plain space, so a title
/// filter typed with a normal space matches "Meeting\u{202F}Notes".
pub fn normalized_spaces(s: &str) -> String {
    s.chars()
        .map(|c| if is_horizontal_space(c) { ' ' } else { c })
        .collect()
}

fn is_horizontal_space(c: char) -> bool {
    matches!(
        c,
        '\t' | ' ' | '\u{00A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

/// Size → position → size: the first resize lets the window fit on the
/// target screen, the second fixes what the old screen's bounds clamped.
/// Electron/Chromium apps animate frame changes while
/// `AXEnhancedUserInterface` is on, so it is switched off meanwhile.
fn set_frame(app: &AXUIElement, window: &AXUIElement, frame: Rect) -> Result<(), AXError> {
    let enhanced = copy_bool(app, "AXEnhancedUserInterface") == Some(true);
    if enhanced {
        set_bool(app, "AXEnhancedUserInterface", false);
    }
    let size = CGSize::new(frame.width.max(1.0), frame.height.max(1.0));
    let origin = CGPoint::new(frame.x, frame.y);
    let _ = set_size(window, size);
    let moved = set_position(window, origin);
    let resized = set_size(window, size);
    if enhanced {
        set_bool(app, "AXEnhancedUserInterface", true);
    }
    moved.and(resized)
}

// MARK: - AX helpers

fn ok(err: AXError) -> Result<(), AXError> {
    if err == AXError::Success {
        Ok(())
    } else {
        Err(err)
    }
}

fn copy_attr(element: &AXUIElement, attribute: &str) -> Option<CFRetained<CFType>> {
    let name = CFString::from_str(attribute);
    let mut value: *const CFType = std::ptr::null();
    // SAFETY: `value` is a valid out pointer; on success it holds a +1 reference.
    let err = unsafe { element.copy_attribute_value(&name, NonNull::from(&mut value)) };
    let value = NonNull::new(value.cast_mut())?;
    // SAFETY: Copy rule: we own the returned reference.
    let value = unsafe { CFRetained::from_raw(value) };
    (err == AXError::Success).then_some(value)
}

fn windows(app: &AXUIElement) -> Vec<CFRetained<AXUIElement>> {
    let Some(value) = copy_attr(app, "AXWindows") else {
        return Vec::new();
    };
    let Ok(array) = value.downcast::<CFArray>() else {
        return Vec::new();
    };
    // SAFETY: AXWindows is documented as an array of AXUIElements.
    let array: CFRetained<CFArray<AXUIElement>> = unsafe { CFRetained::cast_unchecked(array) };
    array.to_vec()
}

fn copy_string(element: &AXUIElement, attribute: &str) -> Option<String> {
    copy_attr(element, attribute)?
        .downcast::<CFString>()
        .ok()
        .map(|s| s.to_string())
}

fn title(window: &AXUIElement) -> Option<String> {
    copy_string(window, "AXTitle")
}

fn copy_bool(element: &AXUIElement, attribute: &str) -> Option<bool> {
    copy_attr(element, attribute)?
        .downcast::<CFBoolean>()
        .ok()
        .map(|b| b.as_bool())
}

fn is_minimized(window: &CFRetained<AXUIElement>) -> bool {
    copy_bool(window, "AXMinimized") == Some(true)
}

fn set_bool(element: &AXUIElement, attribute: &str, value: bool) {
    let name = CFString::from_str(attribute);
    // SAFETY: a CFBoolean for a boolean attribute.
    let _ = unsafe { element.set_attribute_value(&name, CFBoolean::new(value).as_ref()) };
}

fn set_value<T>(
    window: &AXUIElement,
    attribute: &str,
    kind: AXValueType,
    value: &T,
) -> Result<(), AXError> {
    // SAFETY: `kind` matches `T` (CGPoint / CGSize), the pointer is valid.
    let value =
        unsafe { AXValue::new(kind, NonNull::from(value).cast()) }.ok_or(AXError::Failure)?;
    let name = CFString::from_str(attribute);
    ok(unsafe { window.set_attribute_value(&name, value.as_ref()) })
}

fn set_position(window: &AXUIElement, origin: CGPoint) -> Result<(), AXError> {
    set_value(window, "AXPosition", AXValueType::CGPoint, &origin)
}

fn set_size(window: &AXUIElement, size: CGSize) -> Result<(), AXError> {
    set_value(window, "AXSize", AXValueType::CGSize, &size)
}

fn perform(element: &AXUIElement, action: &str) {
    let name = CFString::from_str(action);
    // SAFETY: a valid element and action name.
    let _ = unsafe { element.perform_action(&name) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::LayoutVariant;

    #[test]
    fn title_filter_spaces_are_normalized() {
        assert_eq!(normalized_spaces("Meeting\u{202F}Notes"), "Meeting Notes");
        assert_eq!(normalized_spaces("a\u{00A0}b\u{3000}c\td"), "a b c d");
        assert_eq!(normalized_spaces("line\nbreak"), "line\nbreak");
    }

    #[test]
    fn no_matching_variant_reports_nothing_to_do() {
        let layout = Layout {
            name: "work".into(),
            hotkey: "alt+1".into(),
            variants: vec![LayoutVariant {
                name: "Elsewhere".into(),
                display_setup: DisplaySetup::decode(
                    "name=X;kind=external;primary=1;scale=1;frame=0,0,1,1",
                )
                .unwrap(),
                windows: vec![WindowRule::new("Safari", 0.0, 0.0, 50.0, 100.0)],
            }],
        };
        let report = apply_layout(
            3,
            &layout,
            &DisplaySetup::default(),
            Spacing::default(),
            true,
        );
        assert_eq!(report.layout_index, 3);
        assert_eq!(report.layout_name, "work");
        assert_eq!(report.variant_name, None);
        assert!(report.placed.is_empty() && report.errors.is_empty());
        assert!(!report.is_success());
    }
}
