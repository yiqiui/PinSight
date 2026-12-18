//! In-app updater.
//!
//! Queries the GitHub Releases API for `yiqiui/PinSight`, compares the newest
//! published version with the running build, and picks the asset whose name
//! matches this machine's OS/architecture (the release workflow names them
//! `PinSight-<version>-<platform>.zip|tar.gz`). The user can then download the
//! archive with live progress; on Windows we can hand off to a tiny script that
//! swaps the executable once the app has exited.
//!
//! Everything network-facing runs on a worker thread — the UI only polls a
//! channel and an atomic byte counter, so a slow or blocked GitHub never freezes
//! the window.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use serde::Deserialize;

use crate::config::{Config, ProxyMode};

/// GitHub repository that publishes releases.
pub const REPO: &str = "yiqiui/PinSight";
/// Human-facing releases page (also the fallback when the API is unreachable).
pub const RELEASES_URL: &str = "https://github.com/yiqiui/PinSight/releases";

#[derive(Debug, Clone)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Debug, Clone)]
pub struct Release {
    /// Version without the leading `v`, e.g. `1.2.3`.
    pub version: String,
    pub notes: String,
    pub html_url: String,
    /// ISO-8601 publish timestamp as returned by GitHub (may be empty).
    pub published_at: String,
    pub prerelease: bool,
    /// The asset matching this OS/architecture, if the release shipped one.
    pub asset: Option<Asset>,
    /// The `PinSight-<version>-sha256.txt` manifest shipped with the release,
    /// if present. The updater verifies the downloaded asset's hash against it
    /// before installing. `None` for older releases that did not ship one.
    pub checksums: Option<Asset>,
}

/// Everything one check returns: the running version plus every published
/// release (newest first), which the Updates tab renders as a changelog.
#[derive(Debug, Clone)]
pub struct Report {
    pub current: String,
    pub releases: Vec<Release>,
}

impl Report {
    /// The newest release, if any.
    pub fn newest(&self) -> Option<&Release> {
        self.releases.first()
    }

    /// The newest release that is strictly newer than the running build.
    pub fn available(&self) -> Option<&Release> {
        self.releases
            .iter()
            .find(|r| is_newer(&r.version, &self.current))
    }
}

#[derive(Deserialize, Clone)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    body: String,
    html_url: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize, Clone)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// The `platform` slug the release workflow uses for this machine, e.g.
/// `windows-x64` or `aarch64-apple-darwin`.
pub fn platform_key() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "windows-x64",
        ("windows", "aarch64") => "windows-arm64",
        ("macos", "x86_64") => "x86_64-apple-darwin",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        ("linux", "x86_64") => "linux-x86_64",
        ("linux", "aarch64") => "linux-arm64",
        _ => "unknown",
    }
}

/// Proxy URL derived from the settings, or `None` for a direct connection.
/// No credentials are embedded. The password used to be interpolated into
/// this string, which could leak into error chains/logs; it is now passed to
/// reqwest via `Proxy::basic_auth` instead (see `client`).
pub(crate) fn proxy_url(cfg: &Config) -> Option<String> {
    match cfg.proxy_mode {
        ProxyMode::None => None,
        ProxyMode::System => ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy"]
            .iter()
            .find_map(|k| std::env::var(k).ok())
            .filter(|v| !v.trim().is_empty()),
        ProxyMode::Http | ProxyMode::Manual => {
            let server = cfg.proxy_server.trim();
            if server.is_empty() {
                None
            } else {
                Some(format!("http://{server}:{}", cfg.proxy_port))
            }
        }
        ProxyMode::Socks5 => {
            let server = cfg.proxy_server.trim();
            if server.is_empty() {
                None
            } else {
                Some(format!("socks5://{server}:{}", cfg.proxy_port))
            }
        }
    }
}

fn client(cfg: &Config, total_timeout: Option<Duration>) -> reqwest::blocking::Client {
    let mut b = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .user_agent(concat!("PinSight/", env!("CARGO_PKG_VERSION")));
    if let Some(t) = total_timeout {
        b = b.timeout(t);
    }
    match cfg.proxy_mode {
        ProxyMode::None => {
            b = b.no_proxy();
        }
        _ => {
            if let Some(url) = proxy_url(cfg) {
                let mut p = reqwest::Proxy::all(&url);
                // Credentials travel in a header, not in the URL, so they
                // cannot surface in a `reqwest` error's Display output.
                if !cfg.proxy_user.trim().is_empty() {
                    if let Ok(proxy) = p.as_mut() {
                        *proxy = proxy
                            .clone()
                            .basic_auth(cfg.proxy_user.trim(), cfg.proxy_password.trim());
                    }
                }
                if let Ok(p) = p {
                    b = b.proxy(p);
                }
            }
        }
    }
    b.build()
        .unwrap_or_else(|_| reqwest::blocking::Client::new())
}

fn parse_version(s: &str) -> Vec<u64> {
    s.trim()
        .trim_start_matches('v')
        .split(|c: char| !c.is_ascii_digit())
        .filter(|p| !p.is_empty())
        .filter_map(|p| p.parse::<u64>().ok())
        .collect()
}

/// True when `remote` is a strictly higher version than `current`.
fn is_newer(remote: &str, current: &str) -> bool {
    let a = parse_version(remote);
    let b = parse_version(current);
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    false
}

/// Score how well an asset name matches this machine. Higher is better; names
/// for a different OS/architecture score below zero so they are never chosen
/// when anything else exists.
///
/// Two naming schemes exist in the wild: the CI workflow uses
/// `PinSight-<v>-windows-x64.zip`, while `scripts/package.ps1` publishes the
/// Windows x64 build as `PinSight-<v>-portable.zip`. Both are handled.
fn asset_score(name: &str) -> Option<i32> {
    let lower = name.to_ascii_lowercase();
    let ext = if cfg!(windows) { ".zip" } else { ".tar.gz" };
    if !lower.ends_with(ext) {
        return None;
    }
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let key = platform_key();

    let mut score = 0;
    if lower.contains(key) {
        score += 100;
    }

    let os_hit = match os {
        "windows" => lower.contains("windows"),
        "macos" => lower.contains("apple-darwin") || lower.contains("macos"),
        "linux" => lower.contains("linux"),
        _ => false,
    };
    // `portable.zip` is the Windows x64 build from package.ps1.
    let portable_windows = os == "windows" && lower.contains("portable");
    if os_hit || portable_windows {
        score += 30;
    }

    let arch_hit = match arch {
        "x86_64" => lower.contains("x64") || lower.contains("x86_64") || lower.contains("amd64"),
        "aarch64" => lower.contains("arm64") || lower.contains("aarch64"),
        _ => false,
    };
    if arch_hit {
        score += 20;
    }

    // A name for the *other* architecture must never win on a tie.
    let other_arch = match arch {
        "x86_64" => lower.contains("arm64") || lower.contains("aarch64"),
        "aarch64" => lower.contains("x64") || lower.contains("x86_64"),
        _ => false,
    };
    if other_arch {
        score -= 60;
    }

    // Prefer the plain build over the UPX-compressed one (antivirus noise).
    if lower.contains("upx") {
        score -= 10;
    }

    Some(score)
}

fn pick_asset(assets: &[ApiAsset]) -> Option<Asset> {
    assets
        .iter()
        .filter_map(|a| asset_score(&a.name).map(|s| (s, a)))
        .filter(|(s, _)| *s > 0)
        .max_by_key(|(s, _)| *s)
        .map(|(_, a)| Asset {
            name: a.name.clone(),
            url: a.browser_download_url.clone(),
            size: a.size,
        })
}

/// Fetch every published release (newest first) plus the running version.
pub fn fetch(cfg: &Config) -> Result<Report, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases?per_page=20");
    let resp = client(cfg, Some(Duration::from_secs(30)))
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|e| format!("network: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub API {}", resp.status()));
    }
    let list: Vec<ApiRelease> = resp.json().map_err(|e| format!("bad response: {e}"))?;

    let mut releases: Vec<Release> = list
        .iter()
        .filter(|r| !r.draft)
        .filter(|r| !r.prerelease || cfg.update_beta)
        .map(to_release)
        .collect();
    // Newest first (the API already sorts this way, but be explicit).
    releases.sort_by(|a, b| {
        if is_newer(&a.version, &b.version) {
            std::cmp::Ordering::Less
        } else if is_newer(&b.version, &a.version) {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });

    Ok(Report {
        current: env!("CARGO_PKG_VERSION").to_string(),
        releases,
    })
}

fn to_release(r: &ApiRelease) -> Release {
    let version = r.tag_name.trim_start_matches('v').to_string();
    let version_lc = version.to_ascii_lowercase();
    // Locate the SHA-256 manifest shipped alongside the binaries. Its name is
    // `PinSight-<version>-sha256.txt`; older releases simply have none.
    let checksums = r
        .assets
        .iter()
        .find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.starts_with("pinsight-") && n.ends_with("-sha256.txt") && n.contains(&version_lc)
        })
        .map(|a| Asset {
            name: a.name.clone(),
            url: a.browser_download_url.clone(),
            size: a.size,
        });
    Release {
        version,
        notes: clean_notes(if r.body.trim().is_empty() {
            &r.name
        } else {
            &r.body
        }),
        html_url: r.html_url.clone(),
        published_at: r.published_at.clone().unwrap_or_default(),
        prerelease: r.prerelease,
        asset: pick_asset(&r.assets),
        checksums,
    }
}

/// Strip the most common Markdown markers so release notes read cleanly in a
/// plain label (the UI has no Markdown renderer).
pub fn clean_notes(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    for line in body.lines() {
        let trimmed = line.trim_end();
        let without_hashes = trimmed.trim_start_matches('#').trim_start();
        let without_bullet = without_hashes
            .strip_prefix("- ")
            .or_else(|| without_hashes.strip_prefix("* "))
            .or_else(|| without_hashes.strip_prefix("+ "))
            .unwrap_or(without_hashes);
        let cleaned = without_bullet
            .replace("**", "")
            .replace("__", "")
            .replace('`', "");
        out.push_str(&cleaned);
        out.push('\n');
    }
    out.trim_end().to_string()
}

/// A download running on a worker thread.
pub struct DownloadJob {
    pub rx: mpsc::Receiver<Result<PathBuf, String>>,
    pub progress: Arc<AtomicU64>,
    pub total: u64,
    pub cancel: Arc<AtomicBool>,
}

impl DownloadJob {
    /// Bytes downloaded so far.
    pub fn done(&self) -> u64 {
        self.progress.load(Ordering::Relaxed)
    }
}

/// Start downloading `asset` into `dir` on a background thread.
///
/// If `checksums` is supplied (a release that ships a `PinSight-<version>-sha256.txt`
/// manifest), the downloaded file is verified against it before the job reports
/// success. Verification fails closed: a missing manifest fetch, a missing entry,
/// or a hash mismatch all abort the download with an error.
pub fn start_download(
    cfg: Config,
    asset: Asset,
    checksums: Option<Asset>,
    dir: PathBuf,
) -> DownloadJob {
    let (tx, rx) = mpsc::channel();
    let progress = Arc::new(AtomicU64::new(0));
    let cancel = Arc::new(AtomicBool::new(false));
    let p = Arc::clone(&progress);
    let c = Arc::clone(&cancel);
    let total = asset.size;

    // Download to a sibling `*.part` file, then atomically rename it onto the
    // final name once it is complete and (when available) verified. A crash,
    // cancellation, truncation or hash mismatch leaves no half-written file
    // bearing the final name for the next launch to trip over.
    let part_name = format!("{}.part", asset.name);
    // Clone the sender for the worker thread; the original must stay free for
    // the spawn-failure path below.
    let tx_thread = tx.clone();
    let handle = std::thread::Builder::new()
        .name("pinsight-update-dl".into())
        .spawn(move || {
            let result = (|| -> Result<PathBuf, String> {
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let part = dir.join(&part_name);
                // Start clean: a stale/corrupt partial from a previous
                // interrupted run must not be appended to.
                let _ = std::fs::remove_file(&part);
                let mut resp = client(&cfg, None)
                    .get(&asset.url)
                    .send()
                    .map_err(|e| format!("network: {e}"))?;
                if !resp.status().is_success() {
                    let _ = std::fs::remove_file(&part);
                    return Err(format!("download {}", resp.status()));
                }
                let mut file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
                let mut written: u64 = 0;
                let mut buf = vec![0u8; 64 * 1024];
                loop {
                    if c.load(Ordering::Relaxed) {
                        let _ = std::fs::remove_file(&part);
                        return Err("cancelled".into());
                    }
                    let n = resp.read(&mut buf).map_err(|e| e.to_string())?;
                    if n == 0 {
                        break;
                    }
                    file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                    written += n as u64;
                    p.fetch_add(n as u64, Ordering::Relaxed);
                }
                file.flush().map_err(|e| e.to_string())?;
                drop(file);
                // Size integrity: catches a truncated/corrupt download even for
                // releases that never shipped a checksum manifest (previously
                // fail-open), since GitHub reports the expected byte length. A
                // size of 0 means the API did not report one, in which case we
                // fall back to the hash check below when a manifest is present.
                if asset.size > 0 && written != asset.size {
                    let _ = std::fs::remove_file(&part);
                    return Err(format!(
                        "download incomplete: received {written} bytes, expected {}",
                        asset.size
                    ));
                }
                // Verify integrity against the release checksum manifest (if the
                // release ships one) before publishing. Fails closed: a missing
                // or mismatched hash blocks installation.
                if let Some(cs) = &checksums {
                    if let Err(e) = verify_asset(&part, &asset.name, cs, &cfg) {
                        let _ = std::fs::remove_file(&part);
                        return Err(e);
                    }
                }
                let final_path = dir.join(&asset.name);
                std::fs::rename(&part, &final_path).map_err(|e| e.to_string())?;
                Ok(final_path)
            })();
            let _ = tx_thread.send(result);
        });
    match handle {
        Ok(_) => {}
        Err(e) => {
            // Thread creation failed: without a worker the channel would never
            // receive, which would block the UI's poll forever. Surface the
            // failure immediately instead.
            let _ = tx.send(Err(format!(
                "could not start the update download thread: {e}"
            )));
        }
    }

    DownloadJob {
        rx,
        progress,
        total,
        cancel,
    }
}

/// Human-readable byte size, e.g. `12.4 MB`.
pub fn human_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Show `path` in the OS file manager (selecting it where supported).
pub fn reveal(path: &Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer")
            .arg("/select,")
            .arg(path)
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target = path.parent().unwrap_or(path);
        let _ = std::process::Command::new("xdg-open").arg(target).spawn();
    }
}

/// Where downloads land: `Downloads/PinSight` when known, else the temp dir.
pub fn download_dir() -> PathBuf {
    dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join("PinSight")
}

/// Extract the archive with the OS `tar` (Windows 10+ ships bsdtar, which reads
/// zip; macOS/Linux read tar.gz natively). Returns the folder holding the app
/// binary, so the caller can offer to install from it.
pub fn extract(archive: &Path, dest: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    // Reject archives containing `..`, absolute paths or drive prefixes
    // *before* extracting: the sha256 check only guarantees the bytes match
    // the release manifest, not that the manifest itself is trustworthy.
    let list = std::process::Command::new("tar")
        .arg("-tf")
        .arg(archive)
        .output()
        .map_err(|e| format!("tar not available: {e}"))?;
    if !list.status.success() {
        return Err(format!(
            "cannot list archive: {}",
            String::from_utf8_lossy(&list.stderr)
        ));
    }
    let names = String::from_utf8_lossy(&list.stdout);
    if let Some(bad) = names
        .lines()
        .find(|n| crate::security::path_escapes_dest(n, dest))
    {
        return Err(format!("archive contains an unsafe path: {bad}"));
    }
    let status = std::process::Command::new("tar")
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(dest)
        .status()
        .map_err(|e| format!("tar not available: {e}"))?;
    if !status.success() {
        return Err(format!("tar exited with {status}"));
    }
    // The archive wraps everything in one `pinsight-<platform>/` folder; find
    // the binary so we know which folder to copy from.
    let bin_name = if cfg!(windows) {
        "pinsight.exe"
    } else {
        "pinsight"
    };
    find_file(dest, bin_name)
        .and_then(|bin| bin.parent().map(Path::to_path_buf))
        .ok_or_else(|| format!("no {bin_name} inside the archive"))
}

fn find_file(root: &Path, name: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_file(&path, name) {
                return Some(found);
            }
        } else if path.file_name().and_then(|n| n.to_str()) == Some(name) {
            return Some(path);
        }
    }
    None
}

/// Compute the lower-case hex SHA-256 of a file, streaming it in 64 KiB chunks.
fn sha256_of_file(path: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Extract the expected lower-case hex digest for `asset_name` from a
/// `sha256sum`-style manifest (lines of `<hash>  <filename>`). Returns `None`
/// if no line names that file.
fn parse_expected_hash(text: &str, asset_name: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let name = parts.last()?;
        (name == asset_name).then(|| hash.to_ascii_lowercase())
    })
}

/// Download the release's `PinSight-<version>-sha256.txt` manifest and confirm
/// the downloaded `asset_name`'s hash matches.
///
/// Fail-closed: if the manifest cannot be fetched, the asset is missing from it,
/// or the hash differs, this returns an error and the updater refuses to
/// install. Releases that never shipped a manifest are handled by the caller
/// (it simply does not pass `checksums`), so updates from older versions still
/// work unchanged.
fn verify_asset(
    path: &Path,
    asset_name: &str,
    manifest: &Asset,
    cfg: &Config,
) -> Result<(), String> {
    let text = client(cfg, Some(Duration::from_secs(30)))
        .get(&manifest.url)
        .send()
        .and_then(|r| r.text())
        .map_err(|e| format!("download checksum manifest failed: {e}"))?;
    let expected = parse_expected_hash(&text, asset_name)
        .ok_or_else(|| format!("checksum manifest is missing an entry for {asset_name}"))?;
    let actual = sha256_of_file(path)?;
    if actual.eq_ignore_ascii_case(&expected) {
        Ok(())
    } else {
        Err(format!(
            "checksum mismatch: expected {expected}, got {actual} (the file may be corrupted or tampered with)"
        ))
    }
}

/// Make a path safe to embed inside `set "VAR=<value>"` in a batch file.
/// Windows paths cannot contain these characters in real files anyway, so
/// dropping them cannot break a legitimate update.
#[cfg(windows)]
fn sanitize_bat_path(path: &std::path::Path) -> String {
    path.display()
        .to_string()
        .chars()
        .filter(|c| !matches!(c, '"' | '%' | '&' | '|' | '<' | '>' | '^'))
        .collect()
}

/// Replace the running executable with the freshly extracted build and restart.
///
/// Windows refuses to overwrite a running image, so a detached batch file waits
/// for this process to exit, copies the new files over the install folder,
/// relaunches, and deletes itself. The caller must quit right after this returns.
#[cfg(windows)]
pub fn install_and_restart(source_dir: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    let current = std::env::current_exe().map_err(|e| e.to_string())?;
    let install_dir = current
        .parent()
        .ok_or_else(|| "cannot find install directory".to_string())?
        .to_path_buf();

    let bat = std::env::temp_dir().join("pinsight-update.bat");
    let script = format!(
        "@echo off\r\n\
         setlocal\r\n\
         set \"SRC={src}\"\r\n\
         set \"DST={dst}\"\r\n\
         set WAIT=0\r\n\
         :wait\r\n\
         tasklist /FI \"IMAGENAME eq pinsight.exe\" 2>nul | find /I \"pinsight.exe\" >nul\r\n\
         if errorlevel 1 goto copy\r\n\
         set /A WAIT+=1\r\n\
         if %WAIT% GEQ 30 goto copy\r\n\
         timeout /t 1 /nobreak >nul\r\n\
         goto wait\r\n\
         :copy\r\n\
         xcopy /Y /E /I \"%SRC%\\*\" \"%DST%\\\" >nul\r\n\
         if errorlevel 1 goto cleanup\r\n\
         start \"\" \"%DST%\\pinsight.exe\"\r\n\
         :cleanup\r\n\
         rmdir /S /Q \"%SRC%\"\r\n\
         (goto) 2>nul & del \"%~f0\"\r\n",
        // A path containing `"` would break out of the `set "SRC=..."`
        // assignment and inject arbitrary batch commands. Strip characters
        // cmd treats specially inside a quoted assignment.
        src = sanitize_bat_path(source_dir),
        dst = sanitize_bat_path(&install_dir)
    );
    std::fs::write(&bat, script).map_err(|e| e.to_string())?;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    std::process::Command::new("cmd")
        .arg("/C")
        .arg(&bat)
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
        .spawn()
        .map_err(|e| format!("cannot start updater: {e}"))?;
    Ok(())
}

/// Non-Windows builds cannot reliably hot-swap a running binary (and macOS apps
/// live in a bundle), so we only reveal the extracted build.
#[cfg(not(windows))]
pub fn install_and_restart(_source_dir: &Path) -> Result<(), String> {
    Err("automatic install is not supported on this platform".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_versions() {
        assert_eq!(parse_version("v1.2.3"), vec![1, 2, 3]);
        assert_eq!(parse_version("1.0"), vec![1, 0]);
        assert_eq!(parse_version("v0.1.0-beta.2"), vec![0, 1, 0, 2]);
    }

    #[test]
    fn newer_only_when_strictly_higher() {
        assert!(is_newer("v1.2.3", "1.2.2"));
        assert!(is_newer("1.0.1", "1.0"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("v0.9.9", "1.0.0"));
        assert!(is_newer("2.0.0", "1.99.99"));
    }

    #[test]
    fn platform_key_is_known() {
        // The test host is one of the supported targets.
        assert_ne!(platform_key(), "unknown");
    }

    #[test]
    fn picks_the_platform_asset() {
        let key = platform_key();
        let ext = if cfg!(windows) { "zip" } else { "tar.gz" };
        let assets = vec![
            ApiAsset {
                name: format!("PinSight-1.2.3-other-platform.{ext}"),
                browser_download_url: "https://example.com/other".into(),
                size: 1,
            },
            ApiAsset {
                name: format!("PinSight-1.2.3-{key}.{ext}"),
                browser_download_url: "https://example.com/mine".into(),
                size: 42,
            },
        ];
        let picked = pick_asset(&assets).expect("an asset");
        assert_eq!(picked.url, "https://example.com/mine");
        assert_eq!(picked.size, 42);
    }

    fn rel(version: &str) -> Release {
        Release {
            version: version.into(),
            notes: String::new(),
            html_url: String::new(),
            published_at: String::new(),
            prerelease: false,
            asset: None,
            checksums: None,
        }
    }

    #[test]
    fn report_finds_newer_and_newest() {
        let report = Report {
            current: "1.0.0".into(),
            releases: vec![rel("1.2.0"), rel("1.0.0"), rel("0.9.0")],
        };
        assert_eq!(report.newest().map(|r| r.version.as_str()), Some("1.2.0"));
        assert_eq!(
            report.available().map(|r| r.version.as_str()),
            Some("1.2.0")
        );
    }

    #[test]
    fn report_without_newer_is_up_to_date() {
        let report = Report {
            current: "1.2.0".into(),
            releases: vec![rel("1.2.0"), rel("1.0.0")],
        };
        assert!(report.available().is_none());
        assert_eq!(report.newest().map(|r| r.version.as_str()), Some("1.2.0"));
    }

    #[test]
    fn sha256_of_empty_file_is_known_constant() {
        let dir = std::env::temp_dir().join("pinsight_test_sha");
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("empty.bin");
        std::fs::write(&p, []).unwrap();
        let h = sha256_of_file(&p).unwrap();
        assert_eq!(
            h,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn parses_checksum_manifest_entries() {
        let manifest =
            "abc123  PinSight-1.0.0-windows-x64.zip\ndef456  PinSight-1.0.0-sha256.txt\n";
        assert_eq!(
            parse_expected_hash(manifest, "PinSight-1.0.0-windows-x64.zip").as_deref(),
            Some("abc123")
        );
        // Missing file has no entry.
        assert_eq!(parse_expected_hash(manifest, "nope.zip"), None);
        // The hash is normalised to lower case for case-insensitive compares.
        assert_eq!(
            parse_expected_hash(
                "ABC123  PinSight-1.0.0-windows-x64.zip",
                "PinSight-1.0.0-windows-x64.zip"
            )
            .as_deref(),
            Some("abc123")
        );
    }

    #[test]
    fn clean_notes_strips_markdown_markers() {
        let out = clean_notes("## New\n- **Add** `thing`\n* Fix bug");
        assert!(!out.contains('#'));
        assert!(!out.contains("**"));
        assert!(!out.contains('`'));
        assert!(out.contains("Add thing"));
        assert!(out.contains("Fix bug"));
    }

    #[test]
    fn windows_x64_prefers_plain_portable_over_upx_and_arm64() {
        if !(cfg!(windows) && std::env::consts::ARCH == "x86_64") {
            return;
        }
        let assets = vec![
            ApiAsset {
                name: "PinSight-0.1.0-portable-upx.zip".into(),
                browser_download_url: "https://example.com/upx".into(),
                size: 1,
            },
            ApiAsset {
                name: "PinSight-0.1.0-portable.zip".into(),
                browser_download_url: "https://example.com/portable".into(),
                size: 2,
            },
            ApiAsset {
                name: "PinSight-0.1.0-windows-arm64.zip".into(),
                browser_download_url: "https://example.com/arm".into(),
                size: 3,
            },
        ];
        let picked = pick_asset(&assets).expect("an asset");
        assert_eq!(picked.url, "https://example.com/portable");
    }
}
