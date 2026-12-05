//! Asking Clone Hero to rescan its songs, through the FST mod ("Faster Scanning Thing").
//!
//! FST makes a named event, `Local\FST.Rescan`, while Clone Hero is running with it. Setting
//! that event asks for a rescan, which FST treats like an F9 press (with all of F9's rules:
//! main menu or song select offline, the lobby screen online, no scan already running).
//! FST writes how it went to `FST.status` next to its dll, in Clone Hero's folder:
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
    unsafe {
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
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            let name = String::from_utf16_lossy(&e.szExeFile[..len]);
            if name.eq_ignore_ascii_case("Clone Hero.exe") {
                if let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, e.th32ProcessID) {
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

/// `FST.status`: beside the running Clone Hero that has FST, else in the Clone Hero folder
/// Truss knows (Settings > Clone Hero folder, or found automatically).
pub fn status_path() -> Option<PathBuf> {
    let has_fst = |d: &Path| d.join("winhttp.dll").is_file() || d.join("FST.status").is_file();
    running_game_folders()
        .into_iter()
        .find(|d| has_fst(d))
        .or_else(crate::ch_sprites::find_install)
        .map(|d| d.join("FST.status"))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_fst_status() {
        let dir = std::env::temp_dir().join(format!("truss-fst-test-{}", std::process::id()));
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
