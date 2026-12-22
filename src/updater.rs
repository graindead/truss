//! Updates from GitHub: Truss checks the latest release of graindead/truss, and can download
//! its truss.exe, check it against the release's SHA-256, swap it in and restart.
//!
//! Releases are built by GitHub Actions (.github/workflows/release.yml) when a version tag such
//! as `v0.2.0` is pushed. Each one has `truss.exe` and `truss.exe.sha256`.

use futures::{SinkExt, Stream, StreamExt, channel::mpsc::Sender};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

const REPO: &str = "graindead/truss";
const EXE_ASSET: &str = if cfg!(windows) { "truss.exe" } else { "truss-linux-x86_64" };

/// This program's own path, found when Truss starts: on Linux, asking after an update has moved
/// the running one aside gives the old version's new name.
static EXE: LazyLock<Option<PathBuf>> = LazyLock::new(|| std::env::current_exe().ok()); // nosemgrep: the updater finds its own exe to replace it

pub fn remember_exe() {
    LazyLock::force(&EXE);
}

static HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .user_agent(concat!("truss/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .build()
        .expect("http client")
});

/// This build's version. TRUSS_FAKE_VERSION pretends to be another one (for testing updates).
pub fn current_version() -> String {
    std::env::var("TRUSS_FAKE_VERSION").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").to_string())
}

#[derive(Debug, Clone)]
pub struct Release {
    pub version: String,
    pub page_url: String,
    exe_url: String,
    sha: Checksum,
    pub size: u64,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    assets: Vec<GhAsset>,
    /// The release notes (markdown).
    #[serde(default)]
    body: Option<String>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    size: u64,
    /// "sha256:<hex>", which GitHub works out for every file it holds (releases since mid-2025).
    #[serde(default)]
    digest: Option<String>,
}

/// Where a release file's SHA-256 comes from.
#[derive(Debug, Clone)]
pub enum Checksum {
    /// GitHub's own, from the release listing.
    Known(String),
    /// A `<file>.sha256` uploaded beside it (older releases).
    File(String),
}

impl Checksum {
    /// The SHA-256 as lowercase hex (reading the `.sha256` file if that's where it is).
    pub async fn get(&self) -> Result<String, String> {
        match self {
            Checksum::Known(h) => Ok(h.clone()),
            Checksum::File(url) => checksum(url).await,
        }
    }
}

/// "v1.2.3" / "1.2.3" -> (1, 2, 3). Anything after a '-' or '+' is ignored.
fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let core = v.split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u64>().ok());
    Some((it.next()??, it.next().flatten().unwrap_or(0), it.next().flatten().unwrap_or(0)))
}

fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((parse_version(candidate), parse_version(current)), (Some(a), Some(b)) if a > b)
}

/// The latest release if it's newer than this build (None when up to date or there are no
/// releases yet).
pub async fn check() -> Result<Option<Release>, String> {
    check_against(&current_version()).await
}

/// The same, as if this were version `current`.
async fn check_against(current: &str) -> Result<Option<Release>, String> {
    let Some(l) = latest(REPO, EXE_ASSET).await? else { return Ok(None) };
    if !is_newer(&l.version, current) {
        return Ok(None);
    }
    Ok(Some(Release { version: l.version, page_url: l.page_url, exe_url: l.file_url, sha: l.sha, size: l.size }))
}

/// A GitHub repository's latest published release: its version and one of its files, with where
/// that file's SHA-256 comes from.
#[derive(Debug, Clone)]
pub struct Latest {
    /// Without a leading "v".
    pub version: String,
    pub page_url: String,
    pub file_url: String,
    pub sha: Checksum,
    pub size: u64,
}

/// The latest release of `repo` ("owner/name") and its `file`; None if it has no releases.
pub async fn latest(repo: &str, file: &str) -> Result<Option<Latest>, String> {
    let r = HTTP
        .get(format!("https://api.github.com/repos/{repo}/releases/latest"))
        .header("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| format!("Couldn't reach GitHub: {e}"))?;
    if r.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None); // no releases yet
    }
    if !r.status().is_success() {
        return Err(format!("GitHub returned {}", r.status()));
    }
    let rel: GhRelease = r.json().await.map_err(|e| format!("Unexpected answer from GitHub: {e}"))?;
    if rel.draft || rel.prerelease {
        return Ok(None);
    }
    release_file(&rel, file).map(Some)
}

/// Every published release of `repo` (newest first, at most 50) that has `file` with a checksum,
/// with its release notes. Drafts, pre-releases and releases still building are left out.
pub async fn releases(repo: &str, file: &str) -> Result<Vec<(Latest, String)>, String> {
    let r = HTTP
        .get(format!("https://api.github.com/repos/{repo}/releases?per_page=50"))
        .header("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| format!("Couldn't reach GitHub: {e}"))?;
    if !r.status().is_success() {
        return Err(format!("GitHub returned {}", r.status()));
    }
    let all: Vec<GhRelease> = r.json().await.map_err(|e| format!("Unexpected answer from GitHub: {e}"))?;
    Ok(all
        .iter()
        .filter(|r| !r.draft && !r.prerelease)
        .filter_map(|r| Some((release_file(r, file).ok()?, r.body.clone().unwrap_or_default())))
        .collect())
}

/// A release's `file`: where it is and how to check it.
fn release_file(rel: &GhRelease, file: &str) -> Result<Latest, String> {
    let asset = |n: &str| rel.assets.iter().find(|a| a.name.eq_ignore_ascii_case(n));
    let Some(f) = asset(file) else {
        return Err(format!("Release {} has no {file} yet (it may still be building).", rel.tag_name));
    };
    // GitHub's own checksum, else the .sha256 uploaded beside it; with neither it isn't trusted.
    let known = f.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")).map(str::to_ascii_lowercase).filter(|h| is_sha256(h));
    let sha = match (known, asset(&format!("{file}.sha256"))) {
        (Some(h), _) => Checksum::Known(h),
        (None, Some(s)) => Checksum::File(s.browser_download_url.clone()),
        (None, None) => return Err(format!("Release {} has no checksum for {file}, so it can't be checked.", rel.tag_name)),
    };
    Ok(Latest {
        version: rel.tag_name.trim_start_matches(['v', 'V']).to_string(),
        page_url: rel.html_url.clone(),
        file_url: f.browser_download_url.clone(),
        sha,
        size: f.size,
    })
}

/// A release file's SHA-256 (lowercase hex), from its `.sha256` file.
pub async fn checksum(sha_url: &str) -> Result<String, String> {
    let want = crate::api::send_ok(HTTP.get(sha_url).timeout(Duration::from_secs(30)))
        .await
        .map_err(|e| format!("Couldn't get the checksum: {e}"))?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    let want = want.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    if !is_sha256(&want) {
        return Err("The release's checksum file is malformed.".into());
    }
    Ok(want)
}

fn is_sha256(h: &str) -> bool {
    h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Downloads `url` (at most `max` bytes) and checks it against `sha256`.
pub async fn download_checked(url: &str, sha256: &str, max: u64) -> Result<Vec<u8>, String> {
    let resp = crate::api::send_ok(HTTP.get(url).timeout(Duration::from_secs(120))).await.map_err(|e| format!("Download failed: {e}"))?;
    let mut out = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("Connection lost: {e}"))?;
        if out.len() as u64 + chunk.len() as u64 > max {
            return Err("The download is much bigger than expected, so it wasn't installed.".into());
        }
        out.extend_from_slice(&chunk);
    }
    if sha256_hex(&out) != sha256 {
        return Err("The download didn't match the release's checksum, so it wasn't installed.".into());
    }
    Ok(out)
}

/// SHA-256 as lowercase hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Debug, Clone)]
pub enum InstallEvent {
    Progress(f32),
    /// The new version is in place; restarting runs it.
    Done(Result<(), String>),
}

/// Downloads and installs a release in place of the running exe.
pub fn install(rel: Release) -> impl Stream<Item = InstallEvent> {
    iced::stream::channel(16, async move |mut tx: Sender<InstallEvent>| {
        let r = install_inner(&rel, &mut tx).await;
        let _ = tx.send(InstallEvent::Done(r)).await;
    })
}

fn old_path(exe: &Path) -> PathBuf {
    exe.with_extension("exe.old")
}

async fn install_inner(rel: &Release, tx: &mut Sender<InstallEvent>) -> Result<(), String> {
    let exe = EXE.clone().ok_or("Couldn't find Truss's own file")?;
    // Next to the exe, so the swap is a rename on the same drive.
    let new = exe.with_extension("exe.new");

    let want = rel.sha.get().await?;

    let resp = crate::api::send_ok(HTTP.get(&rel.exe_url).timeout(Duration::from_secs(30 * 60)))
        .await
        .map_err(|e| format!("Download failed: {e}"))?;
    let total = resp.content_length().unwrap_or(rel.size).max(1);
    let mut hasher = Sha256::new();
    {
        use std::io::Write;
        let file = std::fs::File::create(&new).map_err(|e| format!("Can't write next to Truss's own file: {e}"))?;
        let mut out = std::io::BufWriter::with_capacity(1 << 20, file);
        let mut stream = resp.bytes_stream();
        let mut done = 0u64;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| {
                let _ = std::fs::remove_file(&new);
                format!("Connection lost: {e}")
            })?;
            hasher.update(&chunk);
            out.write_all(&chunk).map_err(|e| e.to_string())?;
            done += chunk.len() as u64;
            let _ = tx.try_send(InstallEvent::Progress(done as f32 / total as f32));
        }
        out.flush().map_err(|e| e.to_string())?;
    }
    let got: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != want {
        let _ = std::fs::remove_file(&new);
        return Err("The download didn't match the release's checksum, so it wasn't installed.".into());
    }
    // A downloaded file can't be run on Linux until it's marked as a program.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    swap(&exe, &new)
}

/// Puts `new` in place of the running exe. Windows lets a running exe be renamed (not
/// deleted), so the old one is moved aside and deleted on the next start.
fn swap(exe: &Path, new: &Path) -> Result<(), String> {
    let old = old_path(exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).map_err(|e| {
        let _ = std::fs::remove_file(new);
        format!("Couldn't replace Truss's own file (is it in a protected folder?): {e}")
    })?;
    if let Err(e) = std::fs::rename(new, exe) {
        let _ = std::fs::rename(&old, exe); // put the old version back
        let _ = std::fs::remove_file(new);
        return Err(format!("Couldn't install the update: {e}"));
    }
    Ok(())
}

/// Starts the (updated) exe and exits this one.
pub fn restart() -> ! {
    if let Some(exe) = EXE.as_ref() {
        let _ = std::process::Command::new(exe).spawn();
    }
    std::process::exit(0)
}

/// Deletes the previous version left by an update (it may still be closing for a moment).
pub fn cleanup_old() {
    let Some(exe) = EXE.as_ref() else { return };
    let old = old_path(exe);
    let new = exe.with_extension("exe.new");
    std::thread::spawn(move || {
        for _ in 0..20 {
            let _ = std::fs::remove_file(&new);
            if !old.exists() || std::fs::remove_file(&old).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_newer("v0.1.1", "0.1.0"));
        assert!(is_newer("v0.2.0", "0.1.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("v0.0.9", "0.1.0"));
        assert!(!is_newer("nightly", "0.1.0"));
        assert_eq!(parse_version("v1.2.3-beta"), Some((1, 2, 3)));
    }

    #[test]
    fn swaps_and_keeps_old() {
        let dir = crate::test_dir().join(format!("truss-upd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("truss.exe");
        let new = dir.join("truss.exe.new");
        std::fs::write(&exe, "old").unwrap();
        std::fs::write(&new, "new").unwrap();
        swap(&exe, &new).unwrap();
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(old_path(&exe)).unwrap(), "old");
        assert!(!new.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Network test: TRUSS_TEST_UPDATE=1 checks GitHub for a release newer than 0.0.1.
    #[test]
    fn live_check() {
        if std::env::var("TRUSS_TEST_UPDATE").is_err() {
            return;
        }
        let _ = rustls::crypto::ring::default_provider().install_default();
        let r = tokio::runtime::Runtime::new().unwrap().block_on(check_against("0.0.1"));
        println!("{r:?}");
        assert!(r.unwrap().is_some());
    }
}
