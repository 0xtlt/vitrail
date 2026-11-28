//! Update check against the latest GitHub release, and Homebrew detection.

use std::path::Path;
use std::process::Command;
use std::thread::{self, JoinHandle};

use serde::{Deserialize, Serialize};

/// This build's version (`Cargo.toml`, kept equal to `Prism.toml`).
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
/// GitHub `owner/repo` releases are published to.
pub const REPO: &str = "0xtlt/vitrail";
/// Where Homebrew keeps the installed cask.
pub const HOMEBREW_CASKROOM_PATHS: [&str; 2] = [
    "/opt/homebrew/Caskroom/vitrail",
    "/usr/local/Caskroom/vitrail",
];

/// A newer release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    /// Without the leading `v`.
    pub version: String,
    /// The release page.
    pub url: String,
}

/// `https://api.github.com/repos/0xtlt/vitrail/releases/latest`
pub fn latest_release_api_url() -> String {
    format!("https://api.github.com/repos/{REPO}/releases/latest")
}

/// Whether `remote` is a newer `major.minor.patch` than `current`.
/// A leading `v` is ignored, missing parts count as 0 and non-numeric parts
/// (`-beta` suffixes) are skipped.
pub fn is_newer(remote: &str, current: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> {
        v.trim()
            .trim_start_matches(['v', 'V'])
            .split('.')
            .filter_map(|p| p.parse().ok())
            .collect()
    };
    let (r, c) = (parse(remote), parse(current));
    for i in 0..r.len().max(c.len()) {
        let rv = r.get(i).copied().unwrap_or(0);
        let cv = c.get(i).copied().unwrap_or(0);
        if rv != cv {
            return rv > cv;
        }
    }
    false
}

/// Whether Vitrail was installed with `brew install --cask vitrail`.
pub fn is_homebrew() -> bool {
    HOMEBREW_CASKROOM_PATHS
        .iter()
        .any(|p| Path::new(p).exists())
}

/// Opens Terminal running `brew upgrade vitrail`.
pub fn brew_upgrade() -> std::io::Result<()> {
    let script =
        "tell application \"Terminal\"\n\tactivate\n\tdo script \"brew upgrade vitrail\"\nend tell";
    Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(script)
        .spawn()
        .map(|_| ())
}

/// Reads a GitHub "latest release" response: the release if it is newer
/// than `current`.
pub fn parse_latest_release(json: &str, current: &str) -> Option<Release> {
    #[derive(Deserialize)]
    struct GitHubRelease {
        tag_name: String,
        html_url: String,
        #[serde(default)]
        draft: bool,
        #[serde(default)]
        prerelease: bool,
    }
    let release: GitHubRelease = serde_json::from_str(json).ok()?;
    if release.draft || release.prerelease {
        return None;
    }
    let version = release.tag_name.trim_start_matches(['v', 'V']).to_string();
    is_newer(&version, current).then_some(Release {
        version,
        url: release.html_url,
    })
}

/// Asks GitHub (10 s timeout) whether a newer release exists. Blocks.
pub fn check_for_update_blocking() -> Result<Option<Release>, String> {
    // curl ships with macOS; no TLS stack in the binary.
    let output = Command::new("/usr/bin/curl")
        .args(["-fsSL", "--max-time", "10"])
        .args(["-H", "Accept: application/vnd.github+json"])
        .args(["-A", &format!("Vitrail/{CURRENT_VERSION}")])
        .arg(latest_release_api_url())
        .output()
        .map_err(|e| format!("could not run curl: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "update check failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(parse_latest_release(
        &String::from_utf8_lossy(&output.stdout),
        CURRENT_VERSION,
    ))
}

/// [`check_for_update_blocking`] on a background thread; `completion` runs
/// on that thread with the newer release, or `None` (up to date or failed).
pub fn check_for_update(
    completion: impl FnOnce(Option<Release>) + Send + 'static,
) -> JoinHandle<()> {
    thread::Builder::new()
        .name("vitrail-update-check".into())
        .spawn(move || completion(check_for_update_blocking().ok().flatten()))
        .expect("spawn update check thread")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_matches_release() {
        assert_eq!(CURRENT_VERSION, "3.0.0");
    }

    #[test]
    fn semver_comparison() {
        assert!(is_newer("3.0.1", "3.0.0"));
        assert!(is_newer("3.1", "3.0.9"));
        assert!(is_newer("v4.0.0", "3.9.9"));
        assert!(is_newer("10.0.0", "9.0.0"));
        assert!(is_newer("3.0.0.1", "3.0.0"));
        assert!(!is_newer("3.0.0", "3.0.0"));
        assert!(!is_newer("3.0", "3.0.0"));
        assert!(!is_newer("2.3.1", "3.0.0"));
        assert!(!is_newer("3.0.0", "3.0.1"));
        assert!(!is_newer("garbage", "3.0.0"));
    }

    #[test]
    fn parses_github_response() {
        let json = r#"{"tag_name":"v3.2.0","html_url":"https://github.com/0xtlt/vitrail/releases/tag/v3.2.0","draft":false}"#;
        assert_eq!(
            parse_latest_release(json, "3.0.0"),
            Some(Release {
                version: "3.2.0".into(),
                url: "https://github.com/0xtlt/vitrail/releases/tag/v3.2.0".into()
            })
        );
        assert_eq!(parse_latest_release(json, "3.2.0"), None);
        let pre = r#"{"tag_name":"v9.0.0","html_url":"x","prerelease":true}"#;
        assert_eq!(parse_latest_release(pre, "3.0.0"), None);
        assert_eq!(parse_latest_release("{}", "3.0.0"), None);
        assert_eq!(parse_latest_release("not json", "3.0.0"), None);
    }

    #[test]
    fn api_url() {
        assert_eq!(
            latest_release_api_url(),
            "https://api.github.com/repos/0xtlt/vitrail/releases/latest"
        );
    }
}
