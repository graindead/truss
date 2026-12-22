//! What differs between Windows and Linux: where Clone Hero keeps its files, whether it's
//! running, how secrets are stored, and what the system calls its bin.

use std::path::PathBuf;

/// The system's name for where deleted files go.
pub const BIN: &str = if cfg!(windows) { "Recycle Bin" } else { "Trash" };

/// Clone Hero's data folder names, beside its program (Windows', then Linux's).
pub const DATA_FOLDERS: [&str; 2] = ["Clone Hero_Data", "clonehero_Data"];

/// Truss rounds its window's corners itself: on Linux, under Wayland. (Windows does its own, and a
/// see-through window can come out all black under X11.)
pub fn rounds_corners() -> bool {
    cfg!(target_os = "linux") && ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"].iter().any(|v| std::env::var_os(v).is_some_and(|v| !v.is_empty()))
}

/// Folders holding what Windows' PlayerData does (Songs, Custom, profiles.ini), first choice
/// first. None on Windows, where they're found from Documents and the install.
#[cfg(windows)]
pub fn game_homes() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(not(windows))]
pub fn game_homes() -> Vec<PathBuf> {
    let Some(user) = directories::UserDirs::new() else { return Vec::new() };
    let home = user.home_dir();
    let mut homes = vec![home.join(".clonehero")];
    // TODO(human): add the other places Linux players may keep Songs, Custom and profiles.ini,
    // best first (the first one that has the file wins). Missing folders are dropped below.
    homes.retain(|h| h.is_dir());
    homes
}

/// Where Clone Hero is usually unpacked on Linux (it has no installer).
#[cfg(not(windows))]
pub fn game_installs() -> Vec<PathBuf> {
    let mut tries = running_game_folders();
    if let Some(u) = directories::UserDirs::new() {
        let home = u.home_dir();
        for top in [home.to_path_buf(), home.join("Games"), home.join(".local/share"), home.join("Downloads")] {
            tries.extend(["clonehero", "Clone Hero", "clonehero-linux"].map(|n| top.join(n)));
        }
    }
    tries.extend(["/opt/clonehero", "/usr/share/clonehero", "/usr/lib/clonehero"].map(PathBuf::from));
    tries
}

/// Folders of every running Clone Hero, from /proc. One run through Wine or Proton counts too:
/// its program is Wine's, so the game is found in its command line.
#[cfg(not(windows))]
pub fn running_game_folders() -> Vec<PathBuf> {
    game_processes().into_iter().filter_map(|p| p.parent().map(PathBuf::from)).filter(|p| p.is_dir()).collect()
}

/// Clone Hero is running.
#[cfg(not(windows))]
pub fn game_running() -> bool {
    !game_processes().is_empty()
}

#[cfg(not(windows))]
fn game_processes() -> Vec<PathBuf> {
    let procs = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    procs
        .filter(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
        .filter_map(|e| {
            let exe = std::fs::read_link(e.path().join("exe")).ok();
            let args = std::fs::read(e.path().join("cmdline")).unwrap_or_default();
            exe.filter(|p| is_game(&p.to_string_lossy())).or_else(|| {
                let first = args.split(|b| *b == 0).next()?;
                let first = String::from_utf8_lossy(first).into_owned();
                is_game(&first).then(|| PathBuf::from(first))
            })
        })
        .collect()
}

/// A program's path is Clone Hero's (either system's build).
#[cfg(not(windows))]
fn is_game(program: &str) -> bool {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program).to_ascii_lowercase();
    matches!(name.as_str(), "clonehero" | "clone hero" | "clone hero.exe" | "clonehero.x86_64")
}

/// `path` spelled as it is on disk, whatever its capitals (Clone Hero lowercases paths in
/// badsongs.txt, and Linux tells capitals apart). None if there's no such file.
#[cfg(not(windows))]
pub fn any_case(path: &std::path::Path) -> Option<PathBuf> {
    let mut at = PathBuf::new();
    for part in path.components() {
        let next = at.join(part);
        if next.exists() {
            at = next;
            continue;
        }
        let want = part.as_os_str().to_string_lossy().to_lowercase();
        at = std::fs::read_dir(&at).ok()?.flatten().find(|e| e.file_name().to_string_lossy().to_lowercase() == want)?.path();
    }
    Some(at)
}

/// A blank PulseAudio cookie for the preview's sound, when this user has none (None if they do).
/// The sound server hangs up on a client that sends no cookie at all, which is what cpal does
/// without one; PulseAudio's own library sends zeros, as this does.
#[cfg(target_os = "linux")]
pub fn blank_sound_cookie() -> Option<PathBuf> {
    let home = directories::BaseDirs::new()?.home_dir().to_path_buf();
    if std::env::var_os("PULSE_COOKIE").is_some() || [".config/pulse/cookie", ".pulse-cookie"].iter().any(|f| home.join(f).exists()) {
        return None;
    }
    let dir = crate::settings::cache_dir()?;
    std::fs::create_dir_all(&dir).ok()?;
    let file = dir.join("sound-cookie");
    std::fs::write(&file, [0u8; 256]).ok()?;
    Some(file)
}

/// Secrets in a settings file. Windows encrypts them for this Windows user only (DPAPI; user
/// scope, no extra entropy, so values saved by earlier versions still decrypt).
#[cfg(windows)]
pub mod secret {
    use base64::{Engine, engine::general_purpose::STANDARD as B64};
    use windows_dpapi::{Scope, decrypt_data, encrypt_data};

    pub const PREFIX: &str = "dpapi:";

    pub fn encrypt(s: &str) -> Option<String> {
        encrypt_data(s.as_bytes(), Scope::User, None).ok().map(|e| B64.encode(e))
    }

    pub fn decrypt(b64: &str) -> Option<String> {
        let bin = B64.decode(b64.trim()).ok()?;
        decrypt_data(&bin, Scope::User, None).ok().map(|d| String::from_utf8_lossy(&d).into_owned())
    }
}

/// Linux has no DPAPI: secrets are only encoded, NOT encrypted. What protects them is that the
/// file can be read by this user alone (`write_private`).
#[cfg(not(windows))]
pub mod secret {
    use base64::{Engine, engine::general_purpose::STANDARD as B64};

    pub const PREFIX: &str = "base64:";

    pub fn encrypt(s: &str) -> Option<String> {
        Some(B64.encode(s))
    }

    pub fn decrypt(b64: &str) -> Option<String> {
        String::from_utf8(B64.decode(b64.trim()).ok()?).ok()
    }
}

/// Writes a new file that only this user can read (on Windows, the user's folders already are).
pub fn write_private(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    // An old copy would keep its own permissions.
    let _ = std::fs::remove_file(path);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path)?.write_all(text.as_bytes())
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    #[test]
    fn knows_the_game() {
        assert!(is_game("/opt/clonehero/clonehero"));
        assert!(is_game(r"Z:\games\Clone Hero.exe"));
        assert!(!is_game("/usr/bin/clonehero-helper"));
        assert!(!is_game("/usr/bin/truss"));
    }

    #[test]
    fn finds_any_case() {
        let dir = crate::test_dir().join(format!("truss-case-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Songs/My Song")).unwrap();
        assert_eq!(any_case(&dir.join("songs/my song")), Some(dir.join("Songs/My Song")));
        assert_eq!(any_case(&dir.join("songs/other")), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn private_files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let f = crate::test_dir().join(format!("truss-private-{}", std::process::id()));
        write_private(&f, "secret").unwrap();
        assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::remove_file(&f).unwrap();
    }
}
