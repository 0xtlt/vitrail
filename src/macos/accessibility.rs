//! The Accessibility permission (AXIsProcessTrusted).

use crate::state::PermissionState;

/// Whether Vitrail may move other apps' windows.
pub fn is_trusted() -> bool {
    // STUB: AXIsProcessTrusted()
    false
}

/// Checks the permission, showing the system prompt when `prompt` and not trusted.
pub fn request_access(prompt: bool) -> bool {
    // STUB: AXIsProcessTrustedWithOptions({kAXTrustedCheckOptionPrompt: prompt})
    let _ = prompt;
    is_trusted()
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
    // STUB: open x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility
}
