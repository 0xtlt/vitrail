//! Launch at login (SMAppService.mainApp).
//!
//! Only a bundled `Vitrail.app` can register itself; an unbundled dev binary
//! (`cargo run`) gets a clear error instead of a crash.

use objc2_foundation::NSBundle;
use objc2_service_management::{SMAppService, SMAppServiceStatus};

/// Whether the process runs from an `.app` bundle with an identifier.
fn is_bundled() -> bool {
    let bundle = NSBundle::mainBundle();
    bundle.bundleIdentifier().is_some() && bundle.bundlePath().to_string().ends_with(".app")
}

pub fn is_enabled() -> bool {
    if !is_bundled() {
        return false;
    }
    // SAFETY: plain property reads on the shared main-app service.
    unsafe { SMAppService::mainAppService().status() == SMAppServiceStatus::Enabled }
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    if !is_bundled() {
        return Err("Launch at login needs Vitrail.app (not available in a dev build)".into());
    }
    // SAFETY: SMAppService calls with no arguments; errors come back as NSError.
    let service = unsafe { SMAppService::mainAppService() };
    let status = unsafe { service.status() };
    if (status == SMAppServiceStatus::Enabled) == enabled {
        return Ok(());
    }
    let result = unsafe {
        if enabled {
            service.registerAndReturnError()
        } else {
            service.unregisterAndReturnError()
        }
    };
    result.map_err(|err| {
        let verb = if enabled { "enable" } else { "disable" };
        format!(
            "Could not {verb} launch at login: {}",
            err.localizedDescription()
        )
    })?;
    if enabled && unsafe { service.status() } == SMAppServiceStatus::RequiresApproval {
        return Err(
            "Allow Vitrail in System Settings → General → Login Items to launch it at login".into(),
        );
    }
    Ok(())
}
