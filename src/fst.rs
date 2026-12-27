//! Asking Clone Hero to rescan its songs, through the FST mod ("Faster Scanning Thing").
//!
//! FST makes a named event, `Local\FST.Rescan`, while Clone Hero is running with it. Setting
//! that event asks for a rescan, which FST treats like an F9 press (with all of F9's rules:
//! main menu or song select offline, the lobby screen online, no scan already running).
//! FST writes how it went to `FST.status`, in the `FST` folder next to its dll (up to v2.3.0,
//! right next to the dll), in Clone Hero's folder:
//! `{"state": "idle|scanning|done|refused", "reason", "seconds", "at", "source", "version"}`.
//! Nothing here goes over the network; the event only reaches programs in this Windows session.

use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// FST's answer, as written in `FST.status`.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct Status {
    pub state: String,
    pub reason: String,
    pub seconds: f64,
    pub version: String,
}

/// Where a rescan asked for from Truss has got to.
#[derive(Debug, Clone, PartialEq)]
pub enum Rescan {
    /// Asked; FST hasn't answered yet.
    Asked,
    Scanning,
    /// Finished, in this many seconds.
    Done(f64),
    /// Clone Hero didn't scan, and why (in FST's words, e.g. "Go to the main menu or song select").
    Refused(String),
    /// No answer from FST in time, or the request couldn't be sent.
    Failed(String),
}

impl Rescan {
    pub fn finished(&self) -> bool {
        matches!(self, Rescan::Done(_) | Rescan::Refused(_) | Rescan::Failed(_))
    }

    pub fn label(&self) -> String {
        match self {
            Rescan::Asked => "Asking Clone Hero to rescan…".into(),
            Rescan::Scanning => "Clone Hero is scanning…".into(),
            Rescan::Done(s) => format!("Clone Hero rescanned: done in {s:.1} s"),
            Rescan::Refused(r) => format!("Clone Hero didn't rescan: {r}"),
            Rescan::Failed(e) => e.clone(),
        }
    }
}

/// How long to wait for FST to say it's done.
pub const TIMEOUT: Duration = Duration::from_secs(60);
/// How often to read `FST.status` while waiting.
pub const POLL: Duration = Duration::from_millis(250);

const EVENT_NAME: &str = r"Local\FST.Rescan";

/// Whether Clone Hero is running with FST (its event exists). The handle is closed again
/// straight away, so the event goes when Clone Hero closes.
#[cfg(windows)]
pub fn detected() -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenEventW, EVENT_MODIFY_STATE};
    use windows::core::HSTRING;
    // SAFETY: the event name lives through the call, and the handle is closed after use.
    unsafe { // nosemgrep: a Windows API call (Rust requires unsafe for these)
        match OpenEventW(EVENT_MODIFY_STATE, false, &HSTRING::from(EVENT_NAME)) {
            Ok(h) => {
                let _ = CloseHandle(h);
                true
            }
            Err(_) => false,
        }
    }
}

#[cfg(not(windows))]
pub fn detected() -> bool {
    false
}

/// Asks FST for a rescan (sets its event).
#[cfg(windows)]
pub fn request() -> Result<(), String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE};
    use windows::core::HSTRING;
    // SAFETY: the event name lives through the call, and the handle is closed after use.
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, false, &HSTRING::from(EVENT_NAME))
            .map_err(|_| "Clone Hero isn't running with FST".to_string())?;
        let r = SetEvent(h).map_err(|e| format!("Couldn't ask Clone Hero to rescan: {e}"));
        let _ = CloseHandle(h);
        r
    }
}

#[cfg(not(windows))]
pub fn request() -> Result<(), String> {
    Err("Rescanning from Truss needs Windows".into())
}

/// Folders of every running `Clone Hero.exe`.
#[cfg(windows)]
fn running_game_folders() -> Vec<PathBuf> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::core::PWSTR;
    let mut out = Vec::new();
    // SAFETY: `e` has its dwSize set as Process32FirstW requires; `buf`'s length is passed in
    // `n` and the name is read only up to the `n` written back; both handles are closed.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            let name = String::from_utf16_lossy(&e.szExeFile[..len]);
            if name.eq_ignore_ascii_case("Clone Hero.exe")
                && let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, e.th32ProcessID)
            {
                let mut buf = [0u16; 1024];
                let mut n = buf.len() as u32;
                if QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok() {
                    let exe = PathBuf::from(String::from_utf16_lossy(&buf[..n as usize]));
                    if let Some(dir) = exe.parent() {
                        out.push(dir.to_path_buf());
                    }
                }
                let _ = CloseHandle(p);
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

#[cfg(not(windows))]
fn running_game_folders() -> Vec<PathBuf> {
    Vec::new()
}

/// The folder FST keeps its files in, next to its dll. Up to v2.3.0 they were next to the dll.
pub const FOLDER: &str = "FST";

/// `FST.status` for the Clone Hero folder `ch`: the newer one, if an older FST has left one too.
fn status_in(ch: &Path) -> PathBuf {
    let written = |p: &PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let (own, beside) = (ch.join(FOLDER).join("FST.status"), ch.join("FST.status"));
    if written(&beside) > written(&own) { beside } else { own }
}

/// `FST.status`: from the running Clone Hero that has FST, else in the Clone Hero folder
/// Truss knows (Settings > Clone Hero folder, or found automatically).
pub fn status_path() -> Option<PathBuf> {
    folder().map(|d| status_in(&d))
}

/// The folder FST is in: the running Clone Hero's that has it, else the one Truss knows.
pub fn folder() -> Option<PathBuf> {
    let has_fst = |d: &Path| d.join("winhttp.dll").is_file() || status_in(d).is_file();
    running_game_folders()
        .into_iter()
        .find(|d| has_fst(d))
        .or_else(crate::ch_sprites::find_install)
}

/// Reads `FST.status`, if it was written after `since`.
pub fn read_status(path: &Path, since: SystemTime) -> Option<Status> {
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok()?;
    if modified < since {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

/// Where the rescan is, from FST's latest answer.
pub fn progress(status: Option<&Status>) -> Option<Rescan> {
    let s = status?;
    Some(match s.state.as_str() {
        "scanning" => Rescan::Scanning,
        "done" => Rescan::Done(s.seconds),
        "refused" => Rescan::Refused(if s.reason.is_empty() { "it didn't say why".into() } else { s.reason.clone() }),
        _ => return None,
    })
}

/// The next state of a rescan from FST's latest answer. Once its scan is under way, a refusal
/// is for someone else's request (F9, or a second ask while it runs; FST.status holds one
/// answer), so it keeps waiting for that scan to finish.
pub fn advance(current: &Rescan, status: Option<&Status>) -> Rescan {
    match progress(status) {
        Some(Rescan::Refused(_)) if *current == Rescan::Scanning => Rescan::Scanning,
        Some(next) => next,
        None => current.clone(),
    }
}

// ---------------------------------------------------------------- installing and updating FST

/// FST's GitHub repository; each release has `winhttp.dll` and `winhttp.dll.sha256`.
pub const REPO: &str = "graindead/faster-scanning-thing";
pub const RELEASES: &str = "https://github.com/graindead/faster-scanning-thing/releases";
const DLL: &str = "winhttp.dll";
/// FST is a few hundred KB; anything far bigger isn't it.
const MAX_DLL: u64 = 16 << 20;

/// What's in Clone Hero's folder.
#[derive(Debug, Clone, PartialEq)]
pub enum Installed {
    None,
    /// FST, with its file's SHA-256 and the version it last reported (FST.status), if any.
    Fst { sha256: String, version: Option<String> },
    /// A `winhttp.dll` that isn't FST (another mod uses that name); left alone.
    Other,
}

/// Whether `bytes` are FST's dll: it carries its name.
fn is_fst(bytes: &[u8]) -> bool {
    bytes.windows(21).any(|w| w == b"Faster Scanning Thing")
}

/// What `winhttp.dll` in Clone Hero's folder `ch` is.
pub fn installed(ch: &Path) -> Installed {
    let Ok(bytes) = std::fs::read(ch.join(DLL)) else { return Installed::None };
    if !is_fst(&bytes) {
        return Installed::Other;
    }
    let version = std::fs::read_to_string(status_in(ch))
        .ok()
        .and_then(|t| serde_json::from_str::<Status>(t.trim_start_matches('\u{feff}')).ok())
        .map(|s| s.version)
        .filter(|v| !v.is_empty());
    Installed::Fst { sha256: crate::updater::sha256_hex(&bytes), version }
}

/// One of FST's releases: its dll, that file's SHA-256, and the Clone Hero build it's for.
#[derive(Debug, Clone)]
pub struct Release {
    pub release: crate::updater::Latest,
    pub sha256: String,
    /// As in "1.1.0.6169", from the release notes; None if they don't say.
    pub game: Option<String>,
}

/// FST's releases, newest first. Releases whose checksum can't be read are left out.
pub async fn releases() -> Result<Vec<Release>, String> {
    let all = crate::updater::releases(REPO, DLL).await?;
    let checked = futures::future::join_all(all.into_iter().map(|(release, notes)| async move {
        let sha256 = release.sha.get().await.ok()?;
        Some(Release { release, sha256, game: game_in_notes(&notes) })
    }))
    .await;
    let v: Vec<Release> = checked.into_iter().flatten().collect();
    if v.is_empty() { Err("FST has no releases yet".into()) } else { Ok(v) }
}

/// Whether the FST that's `installed` isn't one of `releases` by its file: a build someone made
/// themselves, whatever version it says it is.
pub fn own_build(releases: &[Release], installed: &Installed) -> bool {
    matches!(installed, Installed::Fst { sha256, .. } if !releases.iter().any(|r| r.sha256 == *sha256))
}

/// The update for the FST that's `installed`: the newest of `releases` (newest first) for the
/// Clone Hero build `game`. None when it's as new, when the game's build isn't known, or when
/// it isn't a release (an own build is never offered a replacement).
pub fn update<'a>(releases: &'a [Release], installed: &Installed, game: Option<&str>) -> Option<&'a Release> {
    let Installed::Fst { sha256, .. } = installed else { return None };
    let have = releases.iter().find(|r| r.sha256 == *sha256)?;
    let newest = releases.iter().find(|r| r.game.is_some() && r.game.as_deref() == game)?;
    crate::updater::is_newer(&newest.release.version, &have.release.version).then_some(newest)
}

/// The Clone Hero build a release's notes say it works with: "Only works with Clone Hero
/// v1.1.0.6169" in its Install part (other builds may be named elsewhere, as one to stay on).
fn game_in_notes(notes: &str) -> Option<String> {
    let after = |marker: &str| -> Option<String> {
        let rest = &notes[notes.find(marker)? + marker.len()..];
        let v: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        let v = v.trim_end_matches('.');
        (v.split('.').count() >= 3).then(|| v.to_string())
    };
    after("Only works with Clone Hero v").or_else(|| after("For Clone Hero v"))
}

/// The build of the Clone Hero in folder `ch` (as in "1.1.0.6169"), from its game settings file,
/// where Unity keeps the game's version.
pub fn game_version(ch: &Path) -> Option<String> {
    let bytes = std::fs::read(crate::unity_assets::data_folder(ch)?.join("globalgamemanagers")).ok()?;
    version_in(&bytes)
}

/// The first "a.b.c.dddd" (four numbers, the last at least four digits) in `bytes`.
fn version_in(bytes: &[u8]) -> Option<String> {
    let num = |b: &[u8], i: usize| -> usize { b[i..].iter().take_while(|c| c.is_ascii_digit()).count() };
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() && (i == 0 || !bytes[i - 1].is_ascii_digit() && bytes[i - 1] != b'.') {
            let (mut j, mut parts) = (i, Vec::new());
            loop {
                let n = num(bytes, j);
                if n == 0 || n > 6 {
                    break;
                }
                parts.push(j..j + n);
                j += n;
                if parts.len() == 4 || bytes.get(j) != Some(&b'.') {
                    break;
                }
                j += 1;
            }
            let ends_clean = bytes.get(j).is_none_or(|c| !c.is_ascii_digit() && *c != b'.');
            if parts.len() == 4 && parts[3].len() >= 4 && ends_clean {
                return Some(String::from_utf8_lossy(&bytes[i..j]).into_owned());
            }
            i = j.max(i + 1);
        } else {
            i += 1;
        }
    }
    None
}

/// Whether a running Clone Hero is using the folder `ch` (its dll is locked while it runs).
fn running_in(ch: &Path) -> bool {
    let same = |a: &Path| a.canonicalize().ok() == ch.canonicalize().ok();
    running_game_folders().iter().any(|d| same(d))
}

/// Clone Hero has to be closed for its dll to be replaced.
pub const CLOSE_FIRST: &str = "Close Clone Hero first (it holds FST's file while it runs).";

/// Installs FST `chosen` in Clone Hero's folder `ch` (any version, newer or older than what's
/// there): downloads the release's dll, checks it
/// against its SHA-256, and swaps it in (the old one is kept as `winhttp.dll.old` until the new
/// one is in place). Never touches a `winhttp.dll` that isn't FST, or the Songs folder.
pub async fn install(ch: PathBuf, chosen: Release) -> Result<String, String> {
    if installed(&ch) == Installed::Other {
        return Err("Clone Hero's folder has a winhttp.dll from another mod, so FST wasn't installed over it.".into());
    }
    if running_in(&ch) {
        return Err(CLOSE_FIRST.into());
    }
    let bytes = crate::updater::download_checked(&chosen.release.file_url, &chosen.sha256, MAX_DLL).await?;
    if !is_fst(&bytes) {
        return Err("The downloaded file doesn't look like FST, so it wasn't installed.".into());
    }
    let (dll, new, old) = (ch.join(DLL), ch.join("winhttp.dll.new"), ch.join("winhttp.dll.old"));
    std::fs::write(&new, &bytes).map_err(|e| format!("Couldn't write to Clone Hero's folder: {e}"))?;
    let had = dll.is_file();
    if had {
        let _ = std::fs::remove_file(&old);
        if let Err(e) = std::fs::rename(&dll, &old) {
            let _ = std::fs::remove_file(&new);
            return Err(format!("Couldn't replace FST's file (is Clone Hero still open?): {e}"));
        }
    }
    if let Err(e) = std::fs::rename(&new, &dll) {
        if had {
            let _ = std::fs::rename(&old, &dll);
        }
        let _ = std::fs::remove_file(&new);
        return Err(format!("Couldn't install FST: {e}"));
    }
    let _ = std::fs::remove_file(&old);
    Ok(format!("{} FST v{}. It starts with Clone Hero.", if had { "Switched to" } else { "Installed" }, chosen.release.version))
}

/// What removing FST takes out of Clone Hero's folder `ch`. The play history stays.
fn own_files(ch: &Path) -> Vec<PathBuf> {
    let written = ["FST.log", "FST.status", "FST.midcheck"];
    std::iter::once(ch.join(DLL))
        .chain([ch.join(FOLDER), ch.to_path_buf()].iter().flat_map(|d| written.map(|f| d.join(f))))
        .filter(|p| p.is_file())
        .collect()
}

/// Removes FST from Clone Hero's folder `ch`: its dll (only if it is FST's), and its log, status
/// and self-check files, to the Recycle Bin.
pub async fn remove(ch: PathBuf) -> Result<String, String> {
    if !matches!(installed(&ch), Installed::Fst { .. }) {
        return Err("FST isn't installed there.".into());
    }
    if running_in(&ch) {
        return Err(CLOSE_FIRST.into());
    }
    crate::library::recycle(own_files(&ch)).await.map_err(|e| format!("Couldn't remove FST: {e}"))?;
    // Only goes if it's empty.
    let _ = std::fs::remove_dir(ch.join(FOLDER));
    Ok("Removed FST (its files are in the Recycle Bin).".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_are_for_the_same_game_build() {
        let release = |v: &str, game: &str| Release {
            release: crate::updater::Latest {
                version: v.into(),
                page_url: String::new(),
                file_url: String::new(),
                sha: crate::updater::Checksum::Known(String::new()),
                size: 0,
            },
            sha256: format!("sha {v}"),
            game: Some(game.into()),
        };
        let all = [release("3.0.0", "1.2.0.7000"), release("2.2.0", "1.1.0.6169"), release("2.1.0", "1.1.0.6169"), release("1.9.0", "1.1.0.6161")];
        let have = |sha: &str, v: Option<&str>| Installed::Fst { sha256: sha.into(), version: v.map(str::to_string) };
        let to = |i: &Installed, game: Option<&str>| update(&all, i, game).map(|r| r.release.version.clone());
        let game = Some("1.1.0.6169");
        assert_eq!(to(&have("sha 2.1.0", None), game).as_deref(), Some("2.2.0"));
        // The file counts, not what an older one said when the game last ran.
        assert_eq!(to(&have("sha 2.2.0", Some("2.1.0")), game), None);
        // Not a release: left alone, even when a newer one than it says it is comes out.
        for v in [Some("2.2.0"), Some("2.0.0"), None] {
            assert!(own_build(&all, &have("own build", v)));
            assert_eq!(to(&have("own build", v), game), None);
        }
        assert!(!own_build(&all, &have("sha 2.1.0", Some("2.0.0"))) && !own_build(&all, &Installed::None) && !own_build(&all, &Installed::Other));
        // The game was updated; or is on the older build; or its build isn't known.
        assert_eq!(to(&have("sha 2.2.0", None), Some("1.2.0.7000")).as_deref(), Some("3.0.0"));
        assert_eq!(to(&have("sha 1.9.0", None), Some("1.1.0.6161")), None);
        assert_eq!(to(&have("sha 2.1.0", None), None), None);
        assert_eq!((to(&Installed::None, game), to(&Installed::Other, game)), (None, None));
    }

    #[test]
    fn game_builds() {
        let v2 = "**For Clone Hero v1.1.0.6169.** If you're still on v1.1.0.6161, keep FST v1.9.0.\n\n## Install\n\nOnly works with Clone Hero v1.1.0.6169 (64-bit Windows).";
        assert_eq!(game_in_notes(v2).as_deref(), Some("1.1.0.6169"));
        assert_eq!(game_in_notes("Only works with Clone Hero v1.1.0.6161.").as_deref(), Some("1.1.0.6161"));
        assert_eq!(game_in_notes("**For Clone Hero v1.2.0.7000.** Nothing else.").as_deref(), Some("1.2.0.7000"));
        assert_eq!(game_in_notes("First release."), None);
        let file = b"\x00\x002022.3.62f2\x00\x0a\x00\x00\x001.1.0.6169\x00\x00 10.0.1 1.2.3.45";
        assert_eq!(version_in(file).as_deref(), Some("1.1.0.6169"));
        assert_eq!(version_in(b"v1.2.3.45 and 3.4.5"), None);
    }

    #[test]
    fn tells_fst_from_other_mods() {
        let dir = std::env::temp_dir().join(format!("truss-fst-install-{}", std::process::id())); // nosemgrep: test scratch folder, never in the app
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(installed(&dir), Installed::None);
        std::fs::write(dir.join(DLL), b"MZ...BepInEx doorstop...").unwrap();
        assert_eq!(installed(&dir), Installed::Other, "another mod's winhttp.dll is never FST");
        std::fs::write(dir.join(DLL), b"MZ...Faster Scanning Thing...").unwrap();
        std::fs::write(dir.join("FST.status"), r#"{"state": "idle", "version": "1.6.0"}"#).unwrap();
        match installed(&dir) {
            Installed::Fst { sha256, version } => {
                assert_eq!(sha256.len(), 64);
                assert_eq!(version.as_deref(), Some("1.6.0"));
            }
            other => panic!("{other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_fst_files_in_both_places() {
        let dir = crate::test_dir().join("fst-folder");
        let _ = std::fs::remove_dir_all(&dir);
        let own = dir.join(FOLDER);
        std::fs::create_dir_all(&own).unwrap();
        assert_eq!(status_in(&dir), own.join("FST.status"), "neither yet");
        let put = |p: PathBuf, ago: u64| {
            let f = std::fs::File::create(p).unwrap();
            f.set_modified(SystemTime::now() - Duration::from_secs(ago)).unwrap();
        };
        put(dir.join("FST.status"), 20);
        assert_eq!(status_in(&dir), dir.join("FST.status"), "FST up to v2.3.0");
        put(own.join("FST.status"), 10);
        assert_eq!(status_in(&dir), own.join("FST.status"));
        put(dir.join("FST.status"), 5);
        assert_eq!(status_in(&dir), dir.join("FST.status"), "went back to an older FST");
        for p in [dir.join(DLL), dir.join("FST.ini"), dir.join("FST.plays"), own.join("FST.plays"), own.join("FST.log")] {
            put(p, 0);
        }
        assert_eq!(own_files(&dir), [dir.join(DLL), own.join("FST.log"), own.join("FST.status"), dir.join("FST.status")]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reads_fst_status() {
        let dir = std::env::temp_dir().join(format!("truss-fst-test-{}", std::process::id())); // nosemgrep: test scratch folder, never in the app
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("FST.status");
        let before = SystemTime::now() - Duration::from_secs(5);
        std::fs::write(&p, "{\"state\": \"done\", \"reason\": \"\", \"seconds\": 3.1, \"at\": \"2026-12-04T10:00:00.000Z\", \"source\": \"request\", \"version\": \"1.6.0\"}\n").unwrap();
        let s = read_status(&p, before).unwrap();
        assert_eq!(progress(Some(&s)), Some(Rescan::Done(3.1)));
        assert!(read_status(&p, SystemTime::now() + Duration::from_secs(60)).is_none());
        std::fs::write(&p, "{\"state\": \"refused\", \"reason\": \"Go to the main menu or song select\", \"seconds\": 0.0}").unwrap();
        let s = read_status(&p, before).unwrap();
        assert_eq!(progress(Some(&s)), Some(Rescan::Refused("Go to the main menu or song select".into())));
        assert_eq!(advance(&Rescan::Scanning, Some(&s)), Rescan::Scanning);
        assert_eq!(advance(&Rescan::Asked, Some(&s)), Rescan::Refused("Go to the main menu or song select".into()));
        std::fs::write(&p, "{\"state\": \"idle\"}").unwrap();
        assert_eq!(progress(read_status(&p, before).as_ref()), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Live install into a scratch folder (never Clone Hero's): `TRUSS_FST_INSTALL_DIR=<empty folder>
/// cargo test fst::live_install -- --ignored --nocapture`. Downloads FST's latest release.
#[cfg(test)]
mod live_install {
    use super::*;

    #[test]
    #[ignore]
    fn live_install() {
        let dir = PathBuf::from(std::env::var("TRUSS_FST_INSTALL_DIR").expect("TRUSS_FST_INSTALL_DIR"));
        // The app sets up TLS at start; a test has to do it itself.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let all = rt.block_on(releases()).unwrap();
        for r in &all {
            println!("v{} for Clone Hero {:?} ({})", r.release.version, r.game, r.sha256);
        }
        let (newest, older) = (all[0].clone(), all[1].clone());
        println!("{}", rt.block_on(install(dir.clone(), newest.clone())).unwrap());
        match installed(&dir) {
            Installed::Fst { sha256, .. } => assert_eq!(sha256, newest.sha256),
            other => panic!("{other:?}"),
        }
        // Going back to an older version works too.
        println!("{}", rt.block_on(install(dir.clone(), older.clone())).unwrap());
        match installed(&dir) {
            Installed::Fst { sha256, .. } => assert_eq!(sha256, older.sha256),
            other => panic!("{other:?}"),
        }
        assert!(!dir.join("winhttp.dll.old").exists() && !dir.join("winhttp.dll.new").exists());
        // And removing it (to the Recycle Bin).
        println!("{}", rt.block_on(remove(dir.clone())).unwrap());
        assert_eq!(installed(&dir), Installed::None);
    }
}

/// Live check against a running Clone Hero with FST: `cargo test fst::live -- --ignored --nocapture`.
/// FST_LIVE_EXPECT=done|refused says which answer to expect.
#[cfg(test)]
mod live {
    use super::*;

    #[test]
    #[ignore]
    fn live() {
        assert!(detected(), "Clone Hero with FST isn't running");
        let path = status_path().expect("no FST.status location");
        println!("status file: {}", path.display());
        let since = SystemTime::now();
        let asked = std::time::Instant::now();
        request().unwrap();
        let mut state = Rescan::Asked;
        while !state.finished() && asked.elapsed() < TIMEOUT {
            std::thread::sleep(POLL);
            let s = advance(&state, read_status(&path, since).as_ref());
            if s != state {
                println!("{:>6} ms  {}", asked.elapsed().as_millis(), s.label());
            }
            state = s;
        }
        match std::env::var("FST_LIVE_EXPECT").as_deref() {
            Ok("done") => assert!(matches!(state, Rescan::Done(_)), "{state:?}"),
            Ok("refused") => assert!(matches!(state, Rescan::Refused(_)), "{state:?}"),
            _ => {}
        }
    }
}
