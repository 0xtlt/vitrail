//! Running and installed apps, name matching (localized names), icons.
//!
//! Everything here only touches thread-safe Foundation / AppKit API
//! (`NSWorkspace`, `NSRunningApplication`, `NSBundle`, offscreen bitmap
//! drawing), so it may be called from any thread.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2_app_kit::{NSApplicationActivationPolicy, NSRunningApplication, NSWorkspace};
use objc2_foundation::{NSBundle, NSFileManager, NSString, NSStringCompareOptions};

use crate::state::RunningAppInfo;

/// An app found in /Applications, /Applications/Utilities or /System/Applications.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledApp {
    pub path: PathBuf,
    pub bundle_id: Option<String>,
    /// Bundle name (what the config usually stores).
    pub name: String,
    /// Localized display name (what Finder shows).
    pub display_name: String,
    /// Every name the app may be referred to by.
    pub aliases: Vec<String>,
}

/// Where [`installed_apps`] looks.
pub const APPLICATION_DIRECTORIES: [&str; 3] = [
    "/Applications",
    "/Applications/Utilities",
    "/System/Applications",
];

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// MARK: - Names

/// Lowercased, single-spaced (all Unicode whitespace) match key. Case and
/// diacritics are folded too (`"Réglages"` matches `"reglages"`).
pub fn normalize(name: &str) -> String {
    let spaced = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let folded = NSString::from_str(&spaced)
        .stringByFoldingWithOptions_locale(
            NSStringCompareOptions::CaseInsensitiveSearch
                | NSStringCompareOptions::DiacriticInsensitiveSearch,
            None,
        )
        .to_string();
    folded.to_lowercase()
}

fn strip_app_extension(name: &str) -> &str {
    name.strip_suffix(".app").unwrap_or(name)
}

/// Non-empty trimmed names, first spelling of each match key kept.
fn dedup_names(names: impl IntoIterator<Item = Option<String>>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for name in names.into_iter().flatten() {
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        if seen.insert(normalize(name)) {
            out.push(name.to_string());
        }
    }
    out
}

/// The names a bundle's Info.plist (and Finder) give it.
#[derive(Debug, Clone, Default)]
struct BundleNames {
    bundle_id: Option<String>,
    /// `CFBundleName`, else `CFBundleDisplayName`, else the file name.
    preferred: String,
    /// What Finder shows (localized), without `.app`.
    display: String,
    aliases: Vec<String>,
}

fn info_string(
    dict: Option<&objc2_foundation::NSDictionary<NSString, objc2::runtime::AnyObject>>,
    key: &str,
) -> Option<String> {
    dict?
        .objectForKey(&NSString::from_str(key))
        .and_then(|v| v.downcast::<NSString>().ok())
        .map(|s| s.to_string())
}

fn read_bundle_names(path: &Path, extra: &[Option<String>]) -> BundleNames {
    let path_str = NSString::from_str(&path.to_string_lossy());
    let stem = path
        .file_name()
        .map(|n| strip_app_extension(&n.to_string_lossy()).to_string())
        .unwrap_or_default();
    let bundle = NSBundle::bundleWithPath(&path_str);
    let localized_key = |key: &str| -> Option<String> {
        bundle
            .as_ref()?
            .objectForInfoDictionaryKey(&NSString::from_str(key))
            .and_then(|v| v.downcast::<NSString>().ok())
            .map(|s| s.to_string())
            .filter(|s| !s.trim().is_empty())
    };
    let info = bundle.as_ref().and_then(|b| b.infoDictionary());
    let localized_info = bundle.as_ref().and_then(|b| b.localizedInfoDictionary());

    let bundle_name = localized_key("CFBundleName");
    let bundle_display_name = localized_key("CFBundleDisplayName");
    let preferred = bundle_name
        .clone()
        .or_else(|| bundle_display_name.clone())
        .or_else(|| extra.iter().flatten().next().cloned())
        .unwrap_or_else(|| stem.clone());

    let finder_name = Some(
        strip_app_extension(
            &NSFileManager::defaultManager()
                .displayNameAtPath(&path_str)
                .to_string(),
        )
        .to_string(),
    )
    .filter(|n| !n.trim().is_empty() && path.exists());
    let display = finder_name
        .clone()
        .or_else(|| bundle_display_name.clone())
        .or_else(|| bundle_name.clone())
        .unwrap_or_else(|| preferred.clone());

    let mut candidates = vec![Some(preferred.clone()), Some(display.clone())];
    candidates.extend(extra.iter().cloned());
    candidates.extend([
        bundle_display_name,
        bundle_name,
        info_string(info.as_deref(), "CFBundleDisplayName"),
        info_string(info.as_deref(), "CFBundleName"),
        info_string(localized_info.as_deref(), "CFBundleDisplayName"),
        info_string(localized_info.as_deref(), "CFBundleName"),
        finder_name,
        Some(stem),
    ]);

    BundleNames {
        bundle_id: bundle
            .as_ref()
            .and_then(|b| b.bundleIdentifier())
            .map(|s| s.to_string()),
        preferred,
        display,
        aliases: dedup_names(candidates),
    }
}

/// Bundle aliases, cached per path (Info.plists do not change while running).
fn bundle_aliases(path: &Path) -> Vec<String> {
    static CACHE: Mutex<Option<HashMap<PathBuf, Vec<String>>>> = Mutex::new(None);
    if let Some(hit) = lock(&CACHE).as_ref().and_then(|c| c.get(path)) {
        return hit.clone();
    }
    let aliases = read_bundle_names(path, &[]).aliases;
    lock(&CACHE)
        .get_or_insert_with(HashMap::new)
        .insert(path.to_path_buf(), aliases.clone());
    aliases
}

fn matches_any(wanted: &str, aliases: &[String]) -> bool {
    let key = normalize(wanted);
    !key.is_empty() && aliases.iter().any(|a| normalize(a) == key)
}

// MARK: - Running apps

fn ns_path(url: Option<Retained<objc2_foundation::NSURL>>) -> Option<PathBuf> {
    url.and_then(|u| u.path())
        .map(|p| PathBuf::from(p.to_string()))
}

fn running_info(app: &NSRunningApplication) -> RunningAppInfo {
    let bundle_path = ns_path(app.bundleURL());
    let localized = app.localizedName().map(|s| s.to_string());
    let bundle_id = app.bundleIdentifier().map(|s| s.to_string());
    let name = match &bundle_path {
        Some(path) => read_bundle_names(path, std::slice::from_ref(&localized)).preferred,
        None => localized
            .clone()
            .or_else(|| bundle_id.clone())
            .unwrap_or_default(),
    };
    RunningAppInfo {
        name,
        bundle_id,
        bundle_path,
        pid: app.processIdentifier(),
        is_active: app.isActive(),
        is_hidden: app.isHidden(),
    }
}

/// Regular (Dock) running apps with their info (Vitrail itself excluded).
pub(crate) fn regular_running_apps() -> Vec<(Retained<NSRunningApplication>, RunningAppInfo)> {
    let own_pid = std::process::id() as i32;
    NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| {
            app.activationPolicy() == NSApplicationActivationPolicy::Regular
                && app.processIdentifier() != own_pid
                && !app.isTerminated()
        })
        .map(|app| {
            let info = running_info(&app);
            (app, info)
        })
        .collect()
}

/// Regular (Dock) apps currently running, frontmost first.
pub fn running_apps() -> Vec<RunningAppInfo> {
    let mut apps: Vec<RunningAppInfo> = regular_running_apps()
        .into_iter()
        .map(|(_, info)| info)
        .collect();
    sort_running(&mut apps);
    apps
}

/// Frontmost first, then by name (case-insensitive), then by pid.
fn sort_running(apps: &mut [RunningAppInfo]) {
    apps.sort_by(|a, b| {
        b.is_active
            .cmp(&a.is_active)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then(a.pid.cmp(&b.pid))
    });
}

/// Every alias of a running app: its name, localized name, bundle names.
fn running_aliases(app: &RunningAppInfo) -> Vec<String> {
    let mut names = vec![app.name.clone()];
    if let Some(path) = &app.bundle_path {
        names.extend(bundle_aliases(path));
    }
    names
}

/// Whether the config name `wanted` refers to `app` (case, diacritics and
/// whitespace insensitive; matches localized names and aliases).
pub fn matches(wanted: &str, app: &RunningAppInfo) -> bool {
    matches_any(wanted, &running_aliases(app))
}

/// Whether the config name `wanted` refers to the installed `app`.
pub fn matches_installed(wanted: &str, app: &InstalledApp) -> bool {
    matches_any(wanted, &app.aliases)
        || app
            .bundle_id
            .as_deref()
            .is_some_and(|id| id.eq_ignore_ascii_case(wanted.trim()))
}

// MARK: - Installed apps

/// Installed apps, sorted by display name.
pub fn installed_apps() -> Vec<InstalledApp> {
    static CACHE: Mutex<Option<(Instant, Vec<InstalledApp>)>> = Mutex::new(None);
    const TTL: Duration = Duration::from_secs(30);
    if let Some((at, apps)) = lock(&CACHE).as_ref()
        && at.elapsed() < TTL
    {
        return apps.clone();
    }
    let apps = scan_installed_apps(&APPLICATION_DIRECTORIES.map(Path::new));
    *lock(&CACHE) = Some((Instant::now(), apps.clone()));
    apps
}

fn scan_installed_apps(dirs: &[&Path]) -> Vec<InstalledApp> {
    let mut seen = HashSet::new();
    let mut apps = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "app"))
            .collect();
        paths.sort();
        for path in paths {
            let names = read_bundle_names(&path, &[]);
            let key = names
                .bundle_id
                .as_ref()
                .map(|id| id.to_lowercase())
                .unwrap_or_else(|| normalize(&names.preferred));
            if !seen.insert(key) {
                continue;
            }
            apps.push(InstalledApp {
                path,
                bundle_id: names.bundle_id,
                name: names.preferred,
                display_name: names.display,
                aliases: names.aliases,
            });
        }
    }
    apps.sort_by(|a, b| {
        a.display_name
            .to_lowercase()
            .cmp(&b.display_name.to_lowercase())
            .then_with(|| a.path.cmp(&b.path))
    });
    apps
}

/// The installed app `name` refers to.
pub fn find_installed(name: &str) -> Option<InstalledApp> {
    installed_apps()
        .into_iter()
        .find(|app| matches_installed(name, app))
}

// MARK: - Launch / hide

/// Launches the app named `name` (without activating it). `false` if not found.
pub fn launch(name: &str) -> bool {
    let name = name.trim();
    if name.is_empty() {
        return false;
    }
    if let Some(app) = find_installed(name) {
        return open_application(&app.path);
    }
    // Apps outside the scanned folders (~/Applications, Setapp…): let Launch
    // Services resolve the name; `-g` keeps it in the background.
    std::process::Command::new("/usr/bin/open")
        .args(["-g", "-a", name])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn open_application(path: &Path) -> bool {
    use objc2_app_kit::NSWorkspaceOpenConfiguration;
    use objc2_foundation::NSURL;

    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    let configuration = NSWorkspaceOpenConfiguration::configuration();
    configuration.setActivates(false);
    NSWorkspace::sharedWorkspace().openApplicationAtURL_configuration_completionHandler(
        &url,
        &configuration,
        None,
    );
    true
}

/// Hides every regular app whose name is not in `keep`.
pub fn hide_others(keep: &[String]) {
    for (app, info) in regular_running_apps() {
        if !keep.iter().any(|name| matches(name, &info)) && !app.isHidden() {
            app.hide();
        }
    }
}

/// Hides every regular app whose pid is not in `keep_pids` (never Vitrail).
pub fn hide_others_except_pids(keep_pids: &[i32]) {
    for (app, _) in regular_running_apps() {
        if !keep_pids.contains(&app.processIdentifier()) && !app.isHidden() {
            app.hide();
        }
    }
}

// MARK: - Icons

/// The app icon at `bundle_path` as PNG bytes, `size` points square (@2x).
pub fn icon_png(bundle_path: &Path, size: u32) -> Option<Vec<u8>> {
    type IconCache = HashMap<(PathBuf, u32), Option<Vec<u8>>>;
    static CACHE: Mutex<Option<IconCache>> = Mutex::new(None);
    if size == 0 || size > 512 {
        return None;
    }
    let key = (bundle_path.to_path_buf(), size);
    if let Some(hit) = lock(&CACHE).as_ref().and_then(|c| c.get(&key)) {
        return hit.clone();
    }
    let png = render_icon_png(bundle_path, size);
    lock(&CACHE)
        .get_or_insert_with(HashMap::new)
        .insert(key, png.clone());
    png
}

/// The icon of the installed or running app named `name` (see [`icon_png`]).
pub fn icon_png_for_name(name: &str, size: u32) -> Option<Vec<u8>> {
    let path = running_apps()
        .into_iter()
        .find(|a| matches(name, a))
        .and_then(|a| a.bundle_path)
        .or_else(|| find_installed(name).map(|a| a.path))?;
    icon_png(&path, size)
}

fn render_icon_png(bundle_path: &Path, size: u32) -> Option<Vec<u8>> {
    use objc2::AnyThread;
    use objc2_app_kit::{
        NSBitmapImageFileType, NSBitmapImageRep, NSCompositingOperation, NSDeviceRGBColorSpace,
        NSGraphicsContext, NSImageInterpolation,
    };
    use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize};

    if !bundle_path.exists() {
        return None;
    }
    let image = NSWorkspace::sharedWorkspace()
        .iconForFile(&NSString::from_str(&bundle_path.to_string_lossy()));
    let points = f64::from(size);
    let pixels = (size * 2) as isize;

    // SAFETY: a fresh RGBA bitmap AppKit allocates itself (null planes); the
    // colour-space name is AppKit's constant.
    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            pixels,
            pixels,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            0,
            0,
        )
    }?;
    rep.setSize(NSSize::new(points, points));

    let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)?;
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&context));
    context.setImageInterpolation(NSImageInterpolation::High);
    image.drawInRect_fromRect_operation_fraction(
        NSRect::new(NSPoint::ZERO, NSSize::new(points, points)),
        NSRect::ZERO,
        NSCompositingOperation::SourceOver,
        1.0,
    );
    context.flushGraphics();
    NSGraphicsContext::restoreGraphicsState_class();

    // SAFETY: an empty properties dictionary is valid for PNG.
    let data = unsafe {
        rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }?;
    Some(data.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running(name: &str, path: Option<&str>) -> RunningAppInfo {
        RunningAppInfo {
            name: name.into(),
            bundle_id: None,
            bundle_path: path.map(PathBuf::from),
            pid: 1,
            is_active: false,
            is_hidden: false,
        }
    }

    #[test]
    fn normalize_folds_case_diacritics_and_whitespace() {
        assert_eq!(normalize("  Google\u{00A0}Chrome "), "google chrome");
        assert_eq!(normalize("Réglages Système"), "reglages systeme");
        assert_eq!(normalize("FaceTime"), "facetime");
        assert_eq!(normalize("\t"), "");
    }

    #[test]
    fn matching_by_name() {
        let app = running("Visual Studio Code", None);
        assert!(matches("visual  studio code", &app));
        assert!(matches("Visual Studio Code", &app));
        assert!(!matches("Visual Studio", &app));
        assert!(!matches("", &app));
    }

    #[test]
    fn matching_by_bundle_aliases() {
        // Finder's localized name and the file stem both match.
        let app = running("Safari", Some("/Applications/Safari.app"));
        if Path::new("/Applications/Safari.app").exists() {
            assert!(matches("safari", &app));
            assert!(matches("Safari", &app));
        }
        let terminal = running(
            "Terminal",
            Some("/System/Applications/Utilities/Terminal.app"),
        );
        assert!(matches("terminal", &terminal));
    }

    #[test]
    fn running_sort_puts_frontmost_first() {
        let mut apps = vec![
            running("zed", None),
            running("Arc", None),
            running("mail", None),
        ];
        apps[2].is_active = true;
        sort_running(&mut apps);
        let names: Vec<_> = apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, vec!["mail", "Arc", "zed"]);
    }

    #[test]
    fn dedup_keeps_first_spelling() {
        let names = dedup_names([
            Some("Notes".into()),
            Some(" notes ".into()),
            None,
            Some(String::new()),
            Some("Notizen".into()),
        ]);
        assert_eq!(names, vec!["Notes", "Notizen"]);
    }

    #[test]
    fn installed_scan_reads_bundles() {
        let apps = scan_installed_apps(&[Path::new("/System/Applications")]);
        if let Some(notes) = apps
            .iter()
            .find(|a| a.bundle_id.as_deref() == Some("com.apple.Notes"))
        {
            assert_eq!(notes.name, "Notes");
            assert!(matches_installed("notes", notes));
            assert!(matches_installed("com.apple.Notes", notes));
        }
        let mut sorted = apps.clone();
        sorted.sort_by_key(|a| a.display_name.to_lowercase());
        assert_eq!(
            apps.iter()
                .map(|a| a.display_name.to_lowercase())
                .collect::<Vec<_>>(),
            sorted
                .iter()
                .map(|a| a.display_name.to_lowercase())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn icons_render_as_png() {
        let path = Path::new("/System/Applications/Notes.app");
        if !path.exists() {
            return;
        }
        let png = icon_png(path, 16).expect("icon");
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(icon_png(path, 16), Some(png));
        assert_eq!(icon_png(Path::new("/nonexistent/X.app"), 16), None);
    }

    #[test]
    fn launching_nothing_fails() {
        assert!(!launch("   "));
    }
}
