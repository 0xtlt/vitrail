//! Global hotkeys (Carbon RegisterEventHotKey), one per layout, and the
//! configurator's hotkey recorder (a local key-down monitor).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Once};

use crate::config::Layout;
use crate::hotkeys_parse::{self, HotkeySpec, Modifiers};
use crate::state::HotkeyRegistrationReport;

/// Called with the layout index when its hotkey is pressed (main thread).
pub type HotkeyCallback = Arc<dyn Fn(usize) + Send + Sync>;

// MARK: - Carbon

#[allow(non_camel_case_types, non_snake_case, non_upper_case_globals)]
mod carbon {
    use std::ffi::c_void;

    pub type OSStatus = i32;
    pub type EventTargetRef = *mut c_void;
    pub type EventHandlerRef = *mut c_void;
    pub type EventHandlerCallRef = *mut c_void;
    pub type EventRef = *mut c_void;
    pub type EventHotKeyRef = *mut c_void;
    pub type EventHandlerUPP =
        extern "C" fn(EventHandlerCallRef, EventRef, *mut c_void) -> OSStatus;

    #[repr(C)]
    pub struct EventTypeSpec {
        pub eventClass: u32,
        pub eventKind: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct EventHotKeyID {
        pub signature: u32,
        pub id: u32,
    }

    pub const noErr: OSStatus = 0;
    pub const eventNotHandledErr: OSStatus = -9874;
    pub const kEventClassKeyboard: u32 = u32::from_be_bytes(*b"keyb");
    pub const kEventHotKeyPressed: u32 = 5;
    pub const kEventParamDirectObject: u32 = u32::from_be_bytes(*b"----");
    pub const typeEventHotKeyID: u32 = u32::from_be_bytes(*b"hkid");

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        pub fn GetApplicationEventTarget() -> EventTargetRef;
        pub fn InstallEventHandler(
            target: EventTargetRef,
            handler: EventHandlerUPP,
            num_types: usize,
            list: *const EventTypeSpec,
            user_data: *mut c_void,
            out_ref: *mut EventHandlerRef,
        ) -> OSStatus;
        pub fn RegisterEventHotKey(
            key_code: u32,
            modifiers: u32,
            id: EventHotKeyID,
            target: EventTargetRef,
            options: u32,
            out_ref: *mut EventHotKeyRef,
        ) -> OSStatus;
        pub fn UnregisterEventHotKey(hot_key: EventHotKeyRef) -> OSStatus;
        pub fn GetEventParameter(
            event: EventRef,
            name: u32,
            desired_type: u32,
            actual_type: *mut u32,
            buffer_size: usize,
            actual_size: *mut usize,
            data: *mut c_void,
        ) -> OSStatus;
    }

    /// `InstallApplicationEventHandler` (a C macro).
    pub unsafe fn InstallApplicationEventHandler(
        handler: EventHandlerUPP,
        list: &[EventTypeSpec],
        out_ref: *mut EventHandlerRef,
    ) -> OSStatus {
        unsafe {
            InstallEventHandler(
                GetApplicationEventTarget(),
                handler,
                list.len(),
                list.as_ptr(),
                std::ptr::null_mut(),
                out_ref,
            )
        }
    }
}

/// `'Vtrl'`: our hotkeys' signature.
const SIGNATURE: u32 = u32::from_be_bytes(*b"Vtrl");

/// What the Carbon handler needs to dispatch a press.
struct Live {
    layout_index: usize,
    callback: HotkeyCallback,
    paused: Arc<AtomicBool>,
}

fn live() -> MutexGuard<'static, BTreeMap<u32, Live>> {
    static LIVE: Mutex<BTreeMap<u32, Live>> = Mutex::new(BTreeMap::new());
    LIVE.lock().unwrap_or_else(|e| e.into_inner())
}

extern "C" fn on_hotkey(
    _next: carbon::EventHandlerCallRef,
    event: carbon::EventRef,
    _user_data: *mut c_void,
) -> carbon::OSStatus {
    let mut id = carbon::EventHotKeyID::default();
    // SAFETY: reads the event's hot-key id into a correctly sized buffer.
    let status = unsafe {
        carbon::GetEventParameter(
            event,
            carbon::kEventParamDirectObject,
            carbon::typeEventHotKeyID,
            std::ptr::null_mut(),
            std::mem::size_of::<carbon::EventHotKeyID>(),
            std::ptr::null_mut(),
            (&mut id as *mut carbon::EventHotKeyID).cast(),
        )
    };
    if status != carbon::noErr || id.signature != SIGNATURE {
        return carbon::eventNotHandledErr;
    }
    // Clone out of the lock: the callback may re-register hotkeys.
    let target = live()
        .get(&id.id)
        .filter(|l| !l.paused.load(Ordering::SeqCst))
        .map(|l| (l.layout_index, l.callback.clone()));
    match target {
        Some((index, callback)) => {
            // A panic must not unwind into Carbon.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback(index)));
            carbon::noErr
        }
        None => carbon::eventNotHandledErr,
    }
}

fn install_handler() -> bool {
    static INSTALL: Once = Once::new();
    static INSTALLED: AtomicBool = AtomicBool::new(false);
    INSTALL.call_once(|| {
        let spec = [carbon::EventTypeSpec {
            eventClass: carbon::kEventClassKeyboard,
            eventKind: carbon::kEventHotKeyPressed,
        }];
        let mut handler: carbon::EventHandlerRef = std::ptr::null_mut();
        // SAFETY: a static handler function, installed once for the app lifetime.
        let status =
            unsafe { carbon::InstallApplicationEventHandler(on_hotkey, &spec, &mut handler) };
        INSTALLED.store(status == carbon::noErr, Ordering::SeqCst);
        if status != carbon::noErr {
            eprintln!("[vitrail] could not install the hotkey handler ({status})");
        }
    });
    INSTALLED.load(Ordering::SeqCst)
}

// MARK: - Planning (pure)

/// The outcome of checking the layouts' hotkeys before registering them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HotkeyPlan {
    /// `(layout index, raw hotkey, parsed)` to register, in layout order.
    pub entries: Vec<(usize, String, HotkeySpec)>,
    pub duplicates: Vec<String>,
    pub invalid: Vec<String>,
}

/// Parses every layout's hotkey: layouts without one are skipped, the first
/// layout using a combination wins (`alt+1` and `option+1` are the same).
pub fn plan(layouts: &[Layout]) -> HotkeyPlan {
    let mut plan = HotkeyPlan::default();
    for (index, layout) in layouts.iter().enumerate() {
        let raw = layout.hotkey.trim();
        if raw.is_empty() {
            continue;
        }
        match hotkeys_parse::parse_hotkey(raw) {
            None => plan.invalid.push(raw.to_string()),
            Some(spec) if plan.entries.iter().any(|(_, _, s)| *s == spec) => {
                plan.duplicates.push(raw.to_string())
            }
            Some(spec) => plan.entries.push((index, raw.to_string(), spec)),
        }
    }
    plan
}

// MARK: - Manager

struct Registration {
    id: u32,
    layout_index: usize,
    hotkey: String,
    spec: HotkeySpec,
    /// `None` while paused (unregistered so the recorder sees the keys).
    carbon_ref: Option<carbon::EventHotKeyRef>,
}

/// Owns the registered hotkeys; dropping it unregisters them.
#[derive(Default)]
pub struct HotkeyManager {
    paused: bool,
    shared_paused: Arc<AtomicBool>,
    registrations: Vec<Registration>,
    callback: Option<HotkeyCallback>,
}

impl HotkeyManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces every registration with the layouts' hotkeys. Duplicates
    /// (after the first) and unparsable hotkeys are skipped and reported.
    pub fn register(
        &mut self,
        layouts: &[Layout],
        on_trigger: HotkeyCallback,
    ) -> HotkeyRegistrationReport {
        self.unregister_all();
        let plan = plan(layouts);
        let mut report = HotkeyRegistrationReport {
            duplicates: plan.duplicates,
            invalid: plan.invalid,
            ..Default::default()
        };
        self.callback = Some(on_trigger.clone());

        let usable = super::lifecycle::is_main_thread() && install_handler();
        for (layout_index, hotkey, spec) in plan.entries {
            if !usable {
                report.invalid.push(hotkey);
                continue;
            }
            let mut registration = Registration {
                id: next_id(),
                layout_index,
                hotkey: hotkey.clone(),
                spec,
                carbon_ref: None,
            };
            live().insert(
                registration.id,
                Live {
                    layout_index,
                    callback: on_trigger.clone(),
                    paused: self.shared_paused.clone(),
                },
            );
            if !self.paused && !carbon_register(&mut registration) {
                live().remove(&registration.id);
                report.invalid.push(hotkey);
                continue;
            }
            report.registered.push((layout_index, hotkey));
            self.registrations.push(registration);
        }
        report
    }

    pub fn unregister_all(&mut self) {
        let mut live = live();
        for mut registration in self.registrations.drain(..) {
            carbon_unregister(&mut registration);
            live.remove(&registration.id);
        }
    }

    /// Stops reacting (while the configurator records a hotkey). The
    /// combinations are released so the recorder receives them.
    pub fn pause(&mut self) {
        self.paused = true;
        self.shared_paused.store(true, Ordering::SeqCst);
        for registration in &mut self.registrations {
            carbon_unregister(registration);
        }
    }

    pub fn resume(&mut self) {
        self.paused = false;
        self.shared_paused.store(false, Ordering::SeqCst);
        if !super::lifecycle::is_main_thread() {
            return;
        }
        for registration in &mut self.registrations {
            if registration.carbon_ref.is_none() && !carbon_register(registration) {
                eprintln!(
                    "[vitrail] could not re-register hotkey {}",
                    registration.hotkey
                );
            }
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// `(layout index, hotkey)` currently registered.
    pub fn registered(&self) -> Vec<(usize, String)> {
        self.registrations
            .iter()
            .map(|r| (r.layout_index, r.hotkey.clone()))
            .collect()
    }
}

impl Drop for HotkeyManager {
    fn drop(&mut self) {
        self.unregister_all();
    }
}

fn next_id() -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    NEXT.fetch_add(1, Ordering::SeqCst)
}

fn carbon_register(registration: &mut Registration) -> bool {
    let mut hot_key: carbon::EventHotKeyRef = std::ptr::null_mut();
    // SAFETY: plain values and a valid out pointer, on the main thread.
    let status = unsafe {
        carbon::RegisterEventHotKey(
            u32::from(registration.spec.key_code()),
            registration.spec.modifiers.carbon_mask(),
            carbon::EventHotKeyID {
                signature: SIGNATURE,
                id: registration.id,
            },
            carbon::GetApplicationEventTarget(),
            0,
            &mut hot_key,
        )
    };
    if status == carbon::noErr && !hot_key.is_null() {
        registration.carbon_ref = Some(hot_key);
        true
    } else {
        false
    }
}

fn carbon_unregister(registration: &mut Registration) {
    if let Some(hot_key) = registration.carbon_ref.take() {
        // SAFETY: a ref RegisterEventHotKey returned and not yet unregistered.
        unsafe { carbon::UnregisterEventHotKey(hot_key) };
    }
}

// MARK: - Recording

thread_local! {
    static RECORDER: RefCell<Option<objc2::rc::Retained<objc2::runtime::AnyObject>>> =
        const { RefCell::new(None) };
}

/// What a key-down means while recording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordedKey {
    /// Escape: stop, nothing recorded.
    Cancel,
    /// A modifier + supported key: stop with this config string.
    Hotkey(String),
    /// Anything else: keep listening.
    Ignore,
}

/// Interprets a key-down (`NSEvent.keyCode`, `NSEvent.modifierFlags` bits).
pub fn interpret_key(key_code: u16, modifier_flags: u64) -> RecordedKey {
    let modifiers = Modifiers::from_event_flags(modifier_flags);
    if key_code == hotkeys_parse::KEY_CODE_ESCAPE && modifiers.is_empty() {
        return RecordedKey::Cancel;
    }
    match HotkeySpec::from_key_event(key_code, modifiers) {
        Some(spec) => RecordedKey::Hotkey(spec.to_config_string()),
        None => RecordedKey::Ignore,
    }
}

/// Listens for the next key combination typed in Vitrail's windows and calls
/// `on_done` with it (`None` on Escape), then stops. Main thread.
pub fn start_recording(on_done: impl Fn(Option<String>) + 'static) {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2_app_kit::{NSEvent, NSEventMask};

    stop_recording();
    let on_done = std::rc::Rc::new(on_done);
    let block = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit hands the monitor a valid event.
        let e = unsafe { event.as_ref() };
        if e.isARepeat() {
            return std::ptr::null_mut();
        }
        let result = match interpret_key(e.keyCode(), e.modifierFlags().0 as u64) {
            RecordedKey::Cancel => None,
            RecordedKey::Hotkey(hotkey) => Some(hotkey),
            // Swallow plain typing while recording.
            RecordedKey::Ignore => return std::ptr::null_mut(),
        };
        let on_done = on_done.clone();
        // Remove the monitor outside its own callback.
        let finish = move || {
            stop_recording();
            on_done(result.clone());
        };
        run_later_on_main(finish);
        std::ptr::null_mut()
    });
    // SAFETY: the block returns the event or null, as the monitor expects.
    let monitor = unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &block)
    };
    RECORDER.with(|r| *r.borrow_mut() = monitor);
}

/// Stops listening (no callback).
pub fn stop_recording() {
    if let Some(monitor) = RECORDER.with(|r| r.borrow_mut().take()) {
        // SAFETY: a monitor `addLocalMonitorForEventsMatchingMask:` returned.
        unsafe { objc2_app_kit::NSEvent::removeMonitor(&monitor) };
    }
}

pub fn is_recording() -> bool {
    RECORDER.with(|r| r.borrow().is_some())
}

/// Runs a non-`Send` closure on the next main run-loop turn (we are on the
/// main thread already).
fn run_later_on_main(f: impl FnOnce() + 'static) {
    struct AssertSend<F>(F);
    // SAFETY: only ever created and run on the main thread.
    unsafe impl<F> Send for AssertSend<F> {}
    let job = AssertSend(f);
    dispatch2::DispatchQueue::main().exec_async(move || {
        let job = job;
        (job.0)()
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Layout;

    fn layout(name: &str, hotkey: &str) -> Layout {
        Layout {
            name: name.into(),
            hotkey: hotkey.into(),
            variants: Vec::new(),
        }
    }

    #[test]
    fn plan_skips_duplicates_and_invalid() {
        let layouts = [
            layout("a", "alt+1"),
            layout("b", "option+1"),
            layout("c", "cmd+shift+k"),
            layout("d", "nonsense"),
            layout("e", ""),
            layout("f", "ctrl+space"),
        ];
        let plan = plan(&layouts);
        let registered: Vec<(usize, &str)> = plan
            .entries
            .iter()
            .map(|(i, h, _)| (*i, h.as_str()))
            .collect();
        assert_eq!(
            registered,
            vec![(0, "alt+1"), (2, "cmd+shift+k"), (5, "ctrl+space")]
        );
        assert_eq!(plan.duplicates, vec!["option+1"]);
        assert_eq!(plan.invalid, vec!["nonsense"]);
    }

    #[test]
    fn register_off_main_thread_reports_instead_of_crashing() {
        let mut manager = HotkeyManager::new();
        let report = manager.register(
            &[layout("a", "alt+1"), layout("b", "alt+1")],
            Arc::new(|_| {}),
        );
        assert!(report.registered.is_empty());
        assert_eq!(report.duplicates, vec!["alt+1"]);
        assert_eq!(report.invalid, vec!["alt+1"]);
        manager.pause();
        assert!(manager.is_paused());
        manager.resume();
        assert!(!manager.is_paused());
        manager.unregister_all();
    }

    #[test]
    fn recorder_interprets_keys() {
        let option = 1 << 19;
        let command = 1 << 20;
        assert_eq!(interpret_key(53, 0), RecordedKey::Cancel);
        assert_eq!(
            interpret_key(18, option),
            RecordedKey::Hotkey("alt+1".into())
        );
        assert_eq!(
            interpret_key(40, option | command),
            RecordedKey::Hotkey("alt+cmd+k".into())
        );
        assert_eq!(interpret_key(18, 0), RecordedKey::Ignore);
        assert_eq!(interpret_key(122, option), RecordedKey::Ignore);
    }
}
