//! On-demand GitHub Releases updater (uses macOS `/usr/bin/curl`, `shasum`,
//! `ditto`, and `codesign`, keeping the binary free of Rust HTTP crates).

use serde::Serialize;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

const DEFAULT_RELEASES_REPO: &str = "jcamilo33/flowlocal-releases";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallerInfo {
    pub version: String,
    pub app_url: String,
    pub app_sha256: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct UpdateStatus {
    pub current: String,
    pub latest: String,
    pub available: bool,
    pub repo: String,
}

fn valid_repo_slug(repo: &str) -> bool {
    let mut parts = repo.split('/');
    let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let valid_part = |p: &str| {
        !p.is_empty()
            && p != "."
            && p != ".."
            && p.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    valid_part(owner) && valid_part(name)
}

fn releases_repo() -> String {
    std::env::var("FLOWLOCAL_RELEASES_REPO")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| valid_repo_slug(s))
        .unwrap_or_else(|| DEFAULT_RELEASES_REPO.to_string())
}

fn installer_url(repo: &str) -> String {
    format!("https://github.com/{repo}/releases/latest/download/install.sh")
}

fn parse_semver(v: &str) -> Option<(u64, u64, u64)> {
    let trimmed = v.trim().strip_prefix('v').unwrap_or(v.trim());
    let mut parts = trimmed.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_semver(latest), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

fn extract_var<'a>(script: &'a str, key: &str) -> Option<&'a str> {
    let prefix = format!("{key}=\"");
    for line in script.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(&prefix) {
            if let Some(val) = rest.strip_suffix('"') {
                return Some(val);
            }
        }
    }
    None
}

pub fn parse_installer_for_repo_arch(script: &str, repo: &str, arch: &str) -> Result<InstallerInfo, String> {
    if !valid_repo_slug(repo) {
        return Err("invalid releases repository".into());
    }
    let version = extract_var(script, "VERSION")
        .filter(|v| parse_semver(v).is_some())
        .ok_or_else(|| "invalid release version in installer".to_string())?
        .to_string();
    let (url_key, sha_key) = if arch == "x86_64" {
        ("APP_URL_X86_64", "APP_SHA256_X86_64")
    } else {
        ("APP_URL", "APP_SHA256")
    };
    let raw_url = extract_var(script, url_key)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("no {arch} build is published for this release yet"))?;
    let app_url = raw_url.replace("${VERSION}", &version);
    let expected_prefix = format!("https://github.com/{repo}/releases/download/");
    if !app_url.starts_with(&expected_prefix)
        || app_url.contains("..")
        || app_url.contains('?')
        || app_url.contains('#')
        || app_url.bytes().any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return Err("unexpected download URL in installer".into());
    }
    let app_sha256 = extract_var(script, sha_key)
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| format!("invalid or missing sha256 for {arch} in installer"))?
        .to_ascii_lowercase();
    Ok(InstallerInfo { version, app_url, app_sha256 })
}

#[cfg(test)]
pub fn parse_installer_for_arch(script: &str, arch: &str) -> Result<InstallerInfo, String> {
    parse_installer_for_repo_arch(script, DEFAULT_RELEASES_REPO, arch)
}

fn fetch_installer(repo: &str) -> Result<InstallerInfo, String> {
    let url = installer_url(repo);
    let out = Command::new("/usr/bin/curl")
        .args(["-fsSL", "--max-time", "15", "--retry", "2", &url])
        .output()
        .map_err(|e| format!("failed to run curl: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() { "could not reach GitHub".into() } else { err });
    }
    let script = String::from_utf8(out.stdout).map_err(|_| "invalid installer encoding".to_string())?;
    parse_installer_for_repo_arch(&script, repo, std::env::consts::ARCH)
}

static LAST_STATUS: OnceLock<Mutex<Option<UpdateStatus>>> = OnceLock::new();

fn status_cache() -> &'static Mutex<Option<UpdateStatus>> {
    LAST_STATUS.get_or_init(|| Mutex::new(None))
}

pub fn cached_status() -> Option<UpdateStatus> {
    status_cache().lock().ok().and_then(|g| g.clone())
}

pub fn check() -> Result<UpdateStatus, String> {
    let repo = releases_repo();
    let current = env!("CARGO_PKG_VERSION").to_string();
    let info = fetch_installer(&repo)?;
    let available = is_newer(&info.version, &current);
    let status = UpdateStatus {
        current,
        latest: info.version,
        available,
        repo,
    };
    if let Ok(mut guard) = status_cache().lock() {
        *guard = Some(status.clone());
    }
    Ok(status)
}

pub fn check_and_notify(app: &AppHandle) -> Result<UpdateStatus, String> {
    let status = check()?;
    let _ = app.emit("update:status", &status);
    crate::refresh_tray_menu(app);
    Ok(status)
}

pub fn start_periodic_checks(app: AppHandle) {
    std::thread::Builder::new()
        .name("flowlocal-updater".into())
        .spawn(move || {
            std::thread::sleep(Duration::from_secs(5));
            loop {
                let _ = check_and_notify(&app);
                std::thread::sleep(Duration::from_secs(4 * 60 * 60));
            }
        })
        .expect("updater thread");
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let out = Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .arg(path)
        .output()
        .map_err(|e| format!("shasum failed: {e}"))?;
    if !out.status.success() {
        return Err("could not compute archive checksum".into());
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    stdout
        .split_whitespace()
        .next()
        .map(|s| s.to_ascii_lowercase())
        .ok_or_else(|| "empty shasum output".to_string())
}

fn target_app_bundle() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors() {
            if ancestor.extension().and_then(|e| e.to_str()) == Some("app") {
                if let Some(parent) = ancestor.parent() {
                    if parent == Path::new("/Applications") || parent.ends_with("Applications") {
                        return ancestor.to_path_buf();
                    }
                }
            }
        }
    }
    let global = PathBuf::from("/Applications/FlowLocal.app");
    if Path::new("/Applications").metadata().map(|m| !m.permissions().readonly()).unwrap_or(false) {
        return global;
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let user_apps = home.join("Applications");
    let _ = std::fs::create_dir_all(&user_apps);
    user_apps.join("FlowLocal.app")
}

pub fn install(app: &AppHandle) -> Result<String, String> {
    let repo = releases_repo();
    let current = env!("CARGO_PKG_VERSION");
    let info = fetch_installer(&repo)?;
    if !is_newer(&info.version, current) {
        return Err("already_latest".into());
    }

    let work = std::env::temp_dir().join(format!("flowlocal-update-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&work).map_err(|e| format!("failed to prepare staging dir: {e}"))?;
    let _ = std::fs::set_permissions(&work, std::fs::Permissions::from_mode(0o700));
    let cleanup_on_err = |dir: &Path| {
        let _ = std::fs::remove_dir_all(dir);
    };

    let zip = work.join("FlowLocal.zip");
    let dl = Command::new("/usr/bin/curl")
        .args(["-fsSL", "--max-time", "120", "--retry", "2", "-o"])
        .arg(&zip)
        .arg(&info.app_url)
        .output()
        .map_err(|e| {
            cleanup_on_err(&work);
            format!("download failed: {e}")
        })?;
    if !dl.status.success() {
        cleanup_on_err(&work);
        return Err("could not download update archive".into());
    }

    let actual_sha = sha256_file(&zip).inspect_err(|_| cleanup_on_err(&work))?;
    if actual_sha != info.app_sha256 {
        cleanup_on_err(&work);
        return Err("downloaded update failed checksum verification".into());
    }

    let unpack = Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(&zip)
        .arg(&work)
        .status()
        .map_err(|e| {
            cleanup_on_err(&work);
            format!("unpack failed: {e}")
        })?;
    let staged_app = work.join("FlowLocal.app");
    if !unpack.success() || !staged_app.exists() {
        cleanup_on_err(&work);
        return Err("could not unpack FlowLocal.app".into());
    }

    let verify = Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict"])
        .arg(&staged_app)
        .status()
        .map_err(|e| {
            cleanup_on_err(&work);
            format!("signature check failed: {e}")
        })?;
    if !verify.success() {
        cleanup_on_err(&work);
        return Err("update app signature is invalid".into());
    }

    let sh_quote = |p: &Path| -> String {
        format!("'{}'", p.to_string_lossy().replace('\'', "'\\''"))
    };
    let dest = target_app_bundle();
    let pid = std::process::id();
    let swap_script = work.join("swap.sh");
    let dest_q = sh_quote(&dest);
    let staged_q = sh_quote(&staged_app);
    let work_q = sh_quote(&work);
    let script = format!(
        "#!/bin/bash\nset -euo pipefail\ni=0\nwhile kill -0 {pid} 2>/dev/null && [ $i -lt 100 ]; do sleep 0.1; i=$((i+1)); done\nkill -9 {pid} 2>/dev/null || true\npkill -x flowlocal 2>/dev/null || true\nsleep 0.2\nrm -rf {dest_q}\n/usr/bin/ditto {staged_q} {dest_q}\n/usr/bin/xattr -dr com.apple.quarantine {dest_q} 2>/dev/null || true\nrm -rf {work_q}\n/usr/bin/open {dest_q}\n",
    );
    std::fs::write(&swap_script, script).map_err(|e| {
        cleanup_on_err(&work);
        format!("failed to write updater script: {e}")
    })?;
    let _ = std::fs::set_permissions(&swap_script, std::fs::Permissions::from_mode(0o700));

    // Detach into its own session so exiting FlowLocal never interrupts the swap.
    let mut cmd = Command::new("/bin/bash");
    cmd.arg(&swap_script)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    unsafe {
        cmd.pre_exec(|| {
            if libc_setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    cmd.spawn().map_err(|e| {
        cleanup_on_err(&work);
        format!("failed to start updater: {e}")
    })?;

    let app_handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(180));
        app_handle.exit(0);
    });

    Ok(info.version)
}

extern "C" {
    #[link_name = "setsid"]
    fn libc_setsid() -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver() {
        assert!(is_newer("0.1.4", "0.1.3"));
        assert!(is_newer("0.1.10", "0.1.3"));
        assert!(is_newer("v0.2.0", "0.1.9"));
        assert!(!is_newer("0.1.3", "0.1.3"));
        assert!(!is_newer("0.1.2", "0.1.3"));
        assert!(!is_newer("invalid", "0.1.3"));
    }

    #[test]
    fn parses_valid_installer_script() {
        let sha = "b2718de5892b0867b22efeb3fd37f7b8f12ca10c1a443f90f9465d2a376e8bb4";
        let script = format!(
            "#!/bin/bash\nVERSION=\"0.1.4\"\nAPP_URL=\"https://github.com/jcamilo33/flowlocal-releases/releases/download/v${{VERSION}}/FlowLocal-${{VERSION}}.zip\"\nAPP_SHA256=\"{sha}\"\n"
        );
        let parsed = parse_installer_for_arch(&script, "aarch64").unwrap();
        assert_eq!(parsed.version, "0.1.4");
        assert_eq!(
            parsed.app_url,
            "https://github.com/jcamilo33/flowlocal-releases/releases/download/v0.1.4/FlowLocal-0.1.4.zip"
        );
        assert_eq!(parsed.app_sha256, sha);
    }

    #[test]
    fn parses_intel_and_rejects_missing_intel_installer() {
        let sha_arm = "b2718de5892b0867b22efeb3fd37f7b8f12ca10c1a443f90f9465d2a376e8bb4";
        let sha_x86 = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let with_intel = format!(
            r#"#!/bin/bash
VERSION="0.1.6"
APP_URL="https://github.com/jcamilo33/flowlocal-releases/releases/download/v${{VERSION}}/FlowLocal-${{VERSION}}.zip"
APP_SHA256="{sha_arm}"
APP_URL_X86_64="https://github.com/jcamilo33/flowlocal-releases/releases/download/v${{VERSION}}/FlowLocal-${{VERSION}}-x86_64.zip"
APP_SHA256_X86_64="{sha_x86}"
"#
        );
        let parsed = parse_installer_for_arch(&with_intel, "x86_64").unwrap();
        assert_eq!(
            parsed.app_url,
            "https://github.com/jcamilo33/flowlocal-releases/releases/download/v0.1.6/FlowLocal-0.1.6-x86_64.zip"
        );
        assert_eq!(parsed.app_sha256, sha_x86);

        let arm_only = format!(
            r#"VERSION="0.1.6"
APP_URL="https://github.com/jcamilo33/flowlocal-releases/releases/download/v${{VERSION}}/FlowLocal-${{VERSION}}.zip"
APP_SHA256="{sha_arm}"
APP_URL_X86_64=""
APP_SHA256_X86_64=""
"#
        );
        assert!(parse_installer_for_arch(&arm_only, "x86_64").is_err());
    }

    #[test]
    fn rejects_untrusted_or_malformed_installer() {
        let sha = "b2718de5892b0867b22efeb3fd37f7b8f12ca10c1a443f90f9465d2a376e8bb4";
        let bad_host = format!("VERSION=\"0.1.4\"\nAPP_URL=\"https://evil.example/app.zip\"\nAPP_SHA256=\"{sha}\"\n");
        assert!(parse_installer_for_arch(&bad_host, "aarch64").is_err());
        let bad_repo = format!("VERSION=\"0.1.4\"\nAPP_URL=\"https://github.com/other/evil/releases/download/v0.1.4/FlowLocal-0.1.4.zip\"\nAPP_SHA256=\"{sha}\"\n");
        assert!(parse_installer_for_arch(&bad_repo, "aarch64").is_err());
        let bad_traversal = format!("VERSION=\"0.1.4\"\nAPP_URL=\"https://github.com/jcamilo33/flowlocal-releases/releases/download/../../other/evil.zip\"\nAPP_SHA256=\"{sha}\"\n");
        assert!(parse_installer_for_arch(&bad_traversal, "aarch64").is_err());
        let bad_query = format!("VERSION=\"0.1.4\"\nAPP_URL=\"https://github.com/jcamilo33/flowlocal-releases/releases/download/v0.1.4/FlowLocal-0.1.4.zip?x=1\"\nAPP_SHA256=\"{sha}\"\n");
        assert!(parse_installer_for_arch(&bad_query, "aarch64").is_err());
        let bad_sha = "VERSION=\"0.1.4\"\nAPP_URL=\"https://github.com/jcamilo33/flowlocal-releases/releases/download/v0.1.4/FlowLocal-0.1.4.zip\"\nAPP_SHA256=\"short\"\n";
        assert!(parse_installer_for_arch(bad_sha, "aarch64").is_err());
        assert!(valid_repo_slug("jcamilo33/flowlocal-releases"));
        assert!(!valid_repo_slug("../evil"));
        assert!(!valid_repo_slug("a/b/c"));
        assert!(!valid_repo_slug("a/b?x=1"));
    }
}
