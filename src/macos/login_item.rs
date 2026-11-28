//! Launch at login (SMAppService.mainApp).

pub fn is_enabled() -> bool {
    // STUB: SMAppService.mainAppService.status == enabled
    false
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    // STUB: register / unregister
    let _ = enabled;
    Err("launch at login is not implemented yet".into())
}
