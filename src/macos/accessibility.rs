//! The Accessibility permission (AXIsProcessTrusted).

use objc2_app_kit::NSWorkspace;
use objc2_application_services::{
    AXIsProcessTrusted, AXIsProcessTrustedWithOptions, kAXTrustedCheckOptionPrompt,
};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString, CFType};
use objc2_foundation::{NSProcessInfo, NSString, NSURL};

use crate::state::PermissionState;

/// System Settings → Privacy & Security → Accessibility.
pub const SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

/// Whether Vitrail may move other apps' windows.
pub fn is_trusted() -> bool {
    // SAFETY: no arguments; safe from any thread.
    unsafe { AXIsProcessTrusted() }
}

/// Checks the permission, showing the system prompt when `prompt` and not trusted.
pub fn request_access(prompt: bool) -> bool {
    // SAFETY: the key is a valid CFString constant, the value a CFBoolean; the
    // dictionary has the documented key/value types.
    unsafe {
        let key: &CFString = kAXTrustedCheckOptionPrompt;
        let value: &CFBoolean = CFBoolean::new(prompt);
        let options =
            CFDictionary::<CFType, CFType>::from_slices(&[key.as_ref()], &[value.as_ref()]);
        AXIsProcessTrustedWithOptions(Some(options.as_opaque()))
    }
}

pub fn permission_state() -> PermissionState {
    if is_trusted() {
        PermissionState::Granted
    } else {
        PermissionState::Denied
    }
}

/// Opens System Settings → Privacy & Security → Accessibility.
pub fn open_settings() {
    let Some(url) = NSURL::URLWithString(&NSString::from_str(SETTINGS_URL)) else {
        return;
    };
    if !NSWorkspace::sharedWorkspace().openURL(&url) {
        eprintln!("[vitrail] could not open System Settings");
    }
}

/// `(major, minor, patch)` of the running macOS.
pub fn macos_version() -> (isize, isize, isize) {
    let v = NSProcessInfo::processInfo().operatingSystemVersion();
    (v.majorVersion, v.minorVersion, v.patchVersion)
}

/// What System Settings calls the privacy list Vitrail must be enabled in,
/// for onboarding copy ("enable Vitrail in …").
pub fn privacy_list_name() -> &'static str {
    privacy_list_name_for(macos_version())
}

fn privacy_list_name_for((major, minor, _): (isize, isize, isize)) -> &'static str {
    match (major, minor) {
        (..=26, _) => "Accessibility",
        (27, ..=2) => "Device Control and Data Access",
        _ => "System & App Protection Override",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn privacy_list_name_follows_macos_version() {
        assert_eq!(privacy_list_name_for((14, 6, 0)), "Accessibility");
        assert_eq!(privacy_list_name_for((26, 4, 1)), "Accessibility");
        assert_eq!(
            privacy_list_name_for((27, 0, 0)),
            "Device Control and Data Access"
        );
        assert_eq!(
            privacy_list_name_for((27, 2, 1)),
            "Device Control and Data Access"
        );
        assert_eq!(
            privacy_list_name_for((27, 3, 0)),
            "System & App Protection Override"
        );
        assert_eq!(
            privacy_list_name_for((28, 0, 0)),
            "System & App Protection Override"
        );
    }

    #[test]
    fn checking_without_prompt_never_panics() {
        let trusted = request_access(false);
        assert_eq!(trusted, is_trusted());
        let _ = permission_state();
        let _ = privacy_list_name();
    }
}
