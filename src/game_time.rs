//! How long Clone Hero has been open, from its session logs: one per launch, named after when it
//! started and last written to around when it closed. What they say is kept, so it still counts
//! once the game (or you) clears old ones out. The logs are only listed, never opened.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A session longer than this isn't counted: a log that was copied or restored has the time of
/// that, not of the game closing.
const LONGEST: i64 = 24 * 3600;

/// How long the game has been open (ms), and the day of the first session known (YYYY-MM-DD).
#[derive(Debug, Clone, PartialEq)]
pub struct OpenTime {
    pub ms: u64,
    pub since: String,
}

/// When the session of a log started: "Session-2026-12-16_20-07-45.log" (no leading zeros in
/// some), in local time.
fn started(name: &str) -> Option<chrono::NaiveDateTime> {
    let (date, time) = name.strip_prefix("Session-")?.strip_suffix(".log")?.split_once('_')?;
    let numbers = |s: &str| s.split('-').map(|n| n.parse::<u32>().ok()).collect::<Option<Vec<u32>>>();
    let ([y, mo, d], [h, mi, s]) = (numbers(date)?.try_into().ok()?, numbers(time)?.try_into().ok()?);
    chrono::NaiveDate::from_ymd_opt(i32::try_from(y).ok()?, mo, d)?.and_hms_opt(h, mi, s)
}

/// Seconds each log's session lasted, by the log's name.
fn sessions(logs: &Path) -> BTreeMap<String, i64> {
    let length = |e: std::fs::DirEntry| {
        let name = e.file_name().into_string().ok()?;
        let closed: chrono::DateTime<chrono::Local> = e.metadata().ok()?.modified().ok()?.into();
        let secs = (closed.naive_local() - started(&name)?).num_seconds();
        (0..=LONGEST).contains(&secs).then_some((name, secs))
    };
    std::fs::read_dir(logs).into_iter().flatten().flatten().filter_map(length).collect()
}

/// The folder a copy of the game was last run from, as its own log (Player.log) says near the
/// start: "…at path D:/Games/Clone Hero/Clone Hero_Data/…".
fn run_from(log: &str) -> Option<PathBuf> {
    log.lines().take(40).find_map(|l| {
        let before = &l[..crate::platform::DATA_FOLDERS.iter().find_map(|n| l.find(n))?];
        // Linux: "…at path /home/me/clonehero/clonehero_Data/…".
        if cfg!(not(windows)) {
            return Some(PathBuf::from(&before[before.find('/')?..]));
        }
        let drive = before.find(":/").or_else(|| before.find(":\\"))?;
        Some(PathBuf::from(before.get(drive.checked_sub(1)?..)?))
    })
}

/// Where each copy of the game was last run from. (A second copy running keeps its log in a
/// folder of its own: "Clone Hero1".)
fn run_folders() -> Vec<PathBuf> {
    let Some(all) = crate::scores::game_data_dir().and_then(|d| d.parent().map(PathBuf::from)) else { return Vec::new() };
    let games = std::fs::read_dir(all).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("Clone Hero"));
    games
        .flat_map(|e| ["Player.log", "Player-prev.log"].map(|n| e.path().join(n)))
        .filter_map(|p| run_from(&String::from_utf8_lossy(&std::fs::read(p).ok()?)))
        .collect()
}

fn named_after_the_game(p: &Path) -> bool {
    p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().replace([' ', '-', '_'], "").contains("clonehero"))
}

/// The folders in `dir` (links aren't followed).
fn inside(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect()
}

/// Folders named after the game in `top` or one folder further in, and what's directly in those.
fn look_in(top: &Path) -> Vec<PathBuf> {
    let first = inside(top);
    let second = first.iter().filter(|d| !named_after_the_game(d) && !d.ends_with("Windows")).flat_map(|d| inside(d));
    let found: Vec<PathBuf> = first.iter().cloned().chain(second).filter(|d| named_after_the_game(d)).collect();
    found.iter().flat_map(|d| inside(d)).chain(found.iter().cloned()).collect()
}

/// Copies of the game near the top of this computer's own drives, and in the usual places in
/// your own folder. Looked for once each time Truss runs.
fn installs() -> &'static [PathBuf] {
    static FOUND: std::sync::OnceLock<Vec<PathBuf>> = std::sync::OnceLock::new();
    FOUND.get_or_init(|| {
        let mut tops = fixed_drives();
        if let Some(u) = directories::UserDirs::new() {
            tops.extend([u.desktop_dir(), u.download_dir(), u.document_dir(), Some(u.home_dir())].into_iter().flatten().map(PathBuf::from));
        }
        tops.extend(std::env::var_os("LOCALAPPDATA").map(PathBuf::from));
        tops.iter().flat_map(|t| look_in(t)).collect()
    })
}

/// The drives in this computer: not network ones or discs, which can be slow to answer.
fn fixed_drives() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        use windows::Win32::Storage::FileSystem::GetDriveTypeW;
        use windows::core::HSTRING;
        const DRIVE_FIXED: u32 = 3;
        let roots = ('A'..='Z').map(|c| format!("{c}:\\"));
        // SAFETY: the string lives through the call, which only reads it.
        roots.filter(|r| unsafe { GetDriveTypeW(&HSTRING::from(r.as_str())) } == DRIVE_FIXED).map(PathBuf::from).collect() // nosemgrep: a Windows API call (Rust requires unsafe for these)
    }
    #[cfg(not(windows))]
    Vec::new()
}

/// Where the game may keep its logs: beside the game (as it does when it's carried around in one
/// folder), or in Documents, with or without a PlayerData folder. Every copy of the game found
/// counts.
fn folders() -> Vec<PathBuf> {
    let user = directories::UserDirs::new();
    let documents = user.as_ref().and_then(|u| u.document_dir()).map(|d| d.join("Clone Hero"));
    let onedrive = user.as_ref().map(|u| u.home_dir().join("OneDrive").join("Documents").join("Clone Hero"));
    // Where the colour profiles are: PlayerData\Custom\Colors.
    let colors = crate::color_profile::folder().and_then(|c| c.ancestors().nth(2).map(PathBuf::from));
    let mut all: Vec<PathBuf> = [crate::ch_sprites::find_install(), documents, onedrive]
        .into_iter()
        .flatten()
        .chain(run_folders())
        .chain(installs().iter().cloned())
        .chain(crate::platform::game_homes())
        .flat_map(|d| [d.join("PlayerData").join("Logs"), d.join("Logs")])
        .chain(colors.map(|d| d.join("Logs")))
        .filter(|d| d.is_dir())
        .collect();
    all.sort();
    all.dedup();
    all
}

/// The sessions in these folders, with the ones kept in `cache` whose logs are gone. None when
/// there are none. (A folder listed twice counts once: sessions go by their logs' names.)
fn add_up(folders: &[PathBuf], cache: Option<&Path>) -> Option<OpenTime> {
    let kept: BTreeMap<String, i64> = cache.and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut all = kept.clone();
    all.extend(folders.iter().flat_map(|d| sessions(d)));
    if all != kept
        && let (Some(p), Ok(b)) = (cache, serde_json::to_vec(&all))
    {
        let tmp = p.with_extension("json.tmp");
        if p.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::write(&tmp, b).is_ok() {
            let _ = std::fs::rename(&tmp, p);
        }
    }
    let mut times: Vec<(i64, i64)> = all.iter().filter_map(|(n, secs)| Some((started(n)?.and_utc().timestamp(), *secs))).collect();
    times.sort_unstable();
    let since = chrono::DateTime::from_timestamp(times.first()?.0, 0)?.format("%Y-%m-%d").to_string();
    Some(OpenTime { ms: covered(&times).unsigned_abs() * 1000, since })
}

/// How long some (start, length) stretches cover, in order of start: where two copies of the
/// game were open at once, that time counts once.
fn covered(times: &[(i64, i64)]) -> i64 {
    let (mut total, mut until) = (0, i64::MIN);
    for &(start, length) in times {
        let end = start + length;
        total += (end - start.max(until)).max(0);
        until = until.max(end);
    }
    total
}

/// How long the game has been open on this computer.
pub async fn read() -> Option<OpenTime> {
    tokio::task::spawn_blocking(|| add_up(&folders(), crate::settings::cache_dir().map(|d| d.join("game-sessions.json")).as_deref()))
    .await
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_when_a_session_started() {
        let at = |n: &str| started(n).map(|t| t.to_string());
        assert_eq!(at("Session-2026-6-22_21-33-01.log").as_deref(), Some("2026-06-22 21:33:01"));
        assert_eq!(at("Session-2026-12-16_20-07-45.log").as_deref(), Some("2026-12-16 20:07:45"));
        for n in ["HitDetection-Standard.log", "Session-2026-13-40_1-1-1.log", "Session-2026-12_1-1-1.log", "Session-.log"] {
            assert_eq!(at(n), None, "{n}");
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn finds_where_the_game_was_run_from() {
        let log = |l: &str| run_from(&format!("Initialize engine version\n{l}\nother"));
        assert_eq!(log("Discovering subsystems at path /home/me/clonehero/clonehero_Data/UnitySubsystems"), Some("/home/me/clonehero/".into()));
        assert_eq!(log("nothing about clonehero_Data's folder"), None);
    }

    #[cfg(windows)]
    #[test]
    fn finds_where_the_game_was_run_from() {
        let log = |l: &str| run_from(&format!("Initialize engine version\n{l}\nother"));
        assert_eq!(log("[Subsystems] Discovering subsystems at path D:/Games/Clone Hero/Clone Hero_Data/UnitySubsystems"), Some("D:/Games/Clone Hero/".into()));
        assert_eq!(log(r"Loading 'C:\Users\Me\CH\Clone Hero_Data\x'"), Some(r"C:\Users\Me\CH\".into()));
        assert_eq!(log("nothing about Clone Hero_Data's folder"), None);
        assert_eq!(log("nothing"), None);
    }

    #[test]
    fn finds_copies_of_the_game_a_folder_or_two_in() {
        let top = crate::test_dir().join(format!("truss-installs-{}", std::process::id()));
        for d in ["Games/CloneHero-win64/PlayerData", "Clone Hero/v1.1/PlayerData", "a/b/Clone Hero", "Music"] {
            std::fs::create_dir_all(top.join(d)).unwrap();
        }
        let found = look_in(&top);
        assert!(found.contains(&top.join("Games").join("CloneHero-win64")));
        assert!(found.contains(&top.join("Clone Hero").join("v1.1")));
        assert!(!found.iter().any(|d| d.starts_with(top.join("a")) || d.ends_with("Music")), "{found:?}");
        let _ = std::fs::remove_dir_all(&top);
    }

    /// Not a check: where this computer's logs are found, and how long that takes.
    #[test]
    #[ignore]
    fn real_logs() {
        let t = std::time::Instant::now();
        let all = folders();
        println!("{:?} in {:?}; run from {:?}", all, t.elapsed(), run_folders());
        println!("{:?}", add_up(&all, None));
    }

    #[test]
    fn time_with_two_copies_open_counts_once() {
        assert_eq!(covered(&[(0, 10), (20, 5)]), 15);
        // Overlapping, then one inside another.
        assert_eq!(covered(&[(0, 10), (5, 10), (6, 2), (30, 1)]), 16);
    }

    #[test]
    fn adds_up_sessions_and_remembers_cleared_logs() {
        let dir = crate::test_dir().join(format!("truss-game-time-{}", std::process::id()));
        let (logs, cache) = (dir.join("Logs"), dir.join("cache").join("s.json"));
        std::fs::create_dir_all(&logs).unwrap();
        // Written just now, so each lasted since its name's time.
        let log = |hours: i64| {
            let start = chrono::Local::now().naive_local() - chrono::Duration::hours(hours);
            let p = logs.join(start.format("Session-%Y-%-m-%-d_%-H-%-M-%-S.log").to_string());
            std::fs::write(&p, "x").unwrap();
            p
        };
        let first = log(2);
        // Copied here long after it was made: not counted.
        log(24 * 40);
        std::fs::write(logs.join("HitDetection-Standard.log"), "x").unwrap();
        let hours = |t: &OpenTime| (t.ms as f64 / 3.6e6).round();
        assert_eq!(hours(&add_up(&[logs.clone(), logs.clone()], Some(&cache)).unwrap()), 2.0);
        std::fs::remove_file(first).unwrap();
        // Started before it and still going: three hours between them, not five.
        log(3);
        assert_eq!(hours(&add_up(&[logs.clone(), logs.clone()], Some(&cache)).unwrap()), 3.0);
        // Its log is gone too, and what's kept still counts.
        std::fs::remove_dir_all(&logs).unwrap();
        assert_eq!(hours(&add_up(&[logs], Some(&cache)).unwrap()), 3.0);
        assert_eq!(add_up(&[dir.join("none")], None), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
