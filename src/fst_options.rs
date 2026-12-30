//! FST's own options, in `FST.ini` next to its dll. FST reads them as Clone Hero starts (newer ones
//! also whenever the file changes), and F8 in a song writes the highway layouts, so each change here
//! rewrites only its own line.

use std::path::{Path, PathBuf};

/// The highway layouts, by the number FST keeps them as.
pub const LAYOUTS: [&str; 5] = [
    "Game's layout",
    "Centered, two stacked on the left",
    "Centered, two stacked on the right",
    "Centered, two side by side on the left",
    "Centered, two side by side on the right",
];

/// A highway layout in the list for songs with `players` players.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub players: u8,
    pub value: u8,
}

impl Layout {
    /// The layouts that differ with this many players: with two, only the side the other
    /// highway is on; with three, there's one on each side in all of them.
    pub fn all(players: u8) -> Vec<Layout> {
        let n = match players {
            2 => 3,
            3 => 2,
            _ => 5,
        };
        (0..n).map(|value| Layout { players, value }).collect()
    }

    /// The one in `all` that looks like `value` does.
    pub fn shown(players: u8, value: u8) -> Layout {
        let value = match (players, value) {
            (_, 0) => 0,
            (2, v) => 2 - v % 2,
            (3, _) => 1,
            (_, v) => v,
        };
        Layout { players, value }
    }
}

impl std::fmt::Display for Layout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match (self.players, self.value) {
            (2, 1) => "Centered, other on the left",
            (2, 2) => "Centered, other on the right",
            (3, 1) => "Centered, one on each side",
            (_, v) => LAYOUTS[usize::from(v).min(4)],
        })
    }
}

/// One of FST's plain on/off options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    /// The mouse in the server browser.
    Mouse,
    PlayHistory,
    BackgroundCap,
    LongPaths,
    EscapePause,
    /// The mouse in the game's other menus. Experimental.
    MenuMouse,
    /// Reading many files at a time in a scan, however busy the computer is.
    FastScans,
}

impl Switch {
    const ALL: [Switch; 7] = [Switch::Mouse, Switch::PlayHistory, Switch::BackgroundCap, Switch::LongPaths, Switch::EscapePause, Switch::MenuMouse, Switch::FastScans];

    fn key(self) -> (&'static str, &'static str) {
        match self {
            Switch::Mouse => ("serverlist", "mouse"),
            Switch::PlayHistory => ("options", "play_history"),
            Switch::BackgroundCap => ("options", "background_cap"),
            Switch::LongPaths => ("options", "long_paths"),
            Switch::EscapePause => ("options", "escape_pause"),
            Switch::MenuMouse => ("options", "menu_mouse"),
            Switch::FastScans => ("options", "fast_scans"),
        }
    }

    /// Whether it's on when FST.ini doesn't say.
    fn unless_set(self) -> bool {
        !matches!(self, Switch::MenuMouse | Switch::FastScans)
    }

    /// A name FST's dll only has in it when it reads this option.
    fn mark(self) -> &'static str {
        match self {
            Switch::Mouse => "serverlist",
            s => s.key().1,
        }
    }
}

const LIVE_MARK: &[u8] = b"FST.ini changed: ";

/// What `FST.ini` says (FST's defaults where it says nothing).
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// Clone Hero's folder, where the file is.
    folder: PathBuf,
    /// For songs with 2, 3 and 4 players.
    pub layouts: [u8; 3],
    /// Whether this FST keeps a layout for each number of players.
    pub has_layouts: bool,
    /// Whether this FST takes changes while Clone Hero runs.
    pub live: bool,
    /// The switches this FST has, and whether they're on.
    switches: Vec<(Switch, bool)>,
}

/// A change to one option.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Change {
    Layout(Layout),
    Switch(Switch, bool),
}

impl Options {
    pub fn read(folder: &Path) -> Options {
        let bytes = std::fs::read(folder.join("FST.ini")).unwrap_or_default();
        let int = |section: &str, key: &str| get(&bytes, section, key).and_then(|v| v.parse::<u8>().ok());
        let layout = |key: &str| int("highways", key).filter(|v| *v < 5);
        // Up to v2.3.0 one choice was for every number of players.
        let all = layout("layout").unwrap_or(0);
        // Which options there are is read from the dll itself (it has their names in it, as
        // UTF-16), not from its version: a build of someone's own has the version it came from.
        let dll = std::fs::read(folder.join("winhttp.dll")).unwrap_or_default();
        let knows = |name: &str| {
            let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            dll.windows(name.len()).any(|w| w == name)
        };
        Options {
            folder: folder.to_path_buf(),
            layouts: ["layout2", "layout3", "layout4"].map(|k| layout(k).unwrap_or(all)),
            has_layouts: knows("layout4"),
            // What it writes in its log when it takes one, which isn't UTF-16.
            live: dll.windows(LIVE_MARK.len()).any(|w| w == LIVE_MARK),
            switches: Switch::ALL.into_iter().filter(|s| knows(s.mark())).map(|s| (s, int(s.key().0, s.key().1).map_or(s.unless_set(), |v| v != 0))).collect(),
        }
    }

    /// Whether a switch is on (none: this FST doesn't have it).
    pub fn switch(&self, s: Switch) -> Option<bool> {
        self.switches.iter().find(|(x, _)| *x == s).map(|(_, on)| *on)
    }

    /// Writes one option, leaving the rest of the file as it is now.
    pub fn save(&mut self, change: Change) -> Result<(), String> {
        let (section, key, value) = match change {
            Change::Layout(l) => ("highways", format!("layout{}", l.players), l.value.to_string()),
            Change::Switch(s, on) => (s.key().0, s.key().1.to_string(), u8::from(on).to_string()),
        };
        let path = self.folder.join("FST.ini");
        let old = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(format!("Couldn't read FST.ini: {e}")),
        };
        if old.contains(&0) {
            return Err("FST.ini isn't plain text, so Truss left it alone.".into());
        }
        // Written beside it first, so a failure can't leave half a file.
        let tmp = self.folder.join("FST.ini.truss-tmp");
        std::fs::write(&tmp, set(&old, section, &key, &value)).and_then(|()| std::fs::rename(&tmp, &path)).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("Couldn't save FST.ini: {e}")
        })?;
        *self = Options::read(&self.folder);
        Ok(())
    }
}

/// The section a line starts, if it does.
fn section_of(line: &[u8]) -> Option<&[u8]> {
    let l = line.trim_ascii();
    l.strip_prefix(b"[").and_then(|l| l.split(|b| *b == b']').next()).map(<[u8]>::trim_ascii)
}

/// Where `key`'s line is in `section` (none: not there), and where a new one would go (none: the
/// section isn't there either). As Windows does: any case, the first one counts.
fn find(lines: &[&[u8]], section: &str, key: &str) -> (Option<usize>, Option<usize>) {
    let Some(start) = lines.iter().position(|l| section_of(l).is_some_and(|s| s.eq_ignore_ascii_case(section.as_bytes()))) else {
        return (None, None);
    };
    let mut end = start + 1;
    for (i, l) in lines.iter().enumerate().skip(start + 1) {
        if section_of(l).is_some() {
            break;
        }
        if l.split(|b| *b == b'=').next().is_some_and(|k| k.len() < l.len() && k.trim_ascii().eq_ignore_ascii_case(key.as_bytes())) {
            return (Some(i), None);
        }
        // After the section's last line that says something.
        if !l.trim_ascii().is_empty() {
            end = i + 1;
        }
    }
    (None, Some(end))
}

fn get(bytes: &[u8], section: &str, key: &str) -> Option<String> {
    let lines: Vec<&[u8]> = bytes.split_inclusive(|b| *b == b'\n').collect();
    let line = lines[find(&lines, section, key).0?];
    let value = &line[line.iter().position(|b| *b == b'=')? + 1..];
    Some(String::from_utf8_lossy(value).trim().to_string())
}

fn set(bytes: &[u8], section: &str, key: &str, value: &str) -> Vec<u8> {
    let lines: Vec<&[u8]> = bytes.split_inclusive(|b| *b == b'\n').collect();
    let new = format!("{key}={value}\r\n").into_bytes();
    let (before, middle, after) = match find(&lines, section, key) {
        (Some(i), _) => (&lines[..i], new, &lines[i + 1..]),
        (None, Some(i)) => (&lines[..i], new, &lines[i..]),
        (None, None) => (&lines[..], [format!("[{section}]\r\n").into_bytes(), new].concat(), &lines[lines.len()..]),
    };
    let mut out = before.concat();
    if out.last().is_some_and(|b| *b != b'\n') {
        out.extend(b"\r\n");
    }
    out.extend(middle);
    out.extend(after.concat());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_only_its_own_line() {
        let old = b"; mine \xe9\r\n[highways]\r\nlayout=0\r\nLayout4 = 3\r\n\r\n[other]\r\nmouse=7";
        assert_eq!(set(old, "highways", "layout4", "1"), b"; mine \xe9\r\n[highways]\r\nlayout=0\r\nlayout4=1\r\n\r\n[other]\r\nmouse=7");
        assert_eq!(set(old, "highways", "layout2", "1"), b"; mine \xe9\r\n[highways]\r\nlayout=0\r\nLayout4 = 3\r\nlayout2=1\r\n\r\n[other]\r\nmouse=7");
        assert_eq!(set(old, "serverlist", "mouse", "0"), [&old[..], b"\r\n[serverlist]\r\nmouse=0\r\n"].concat());
        assert_eq!(set(b"", "serverlist", "mouse", "0"), b"[serverlist]\r\nmouse=0\r\n");
    }

    #[test]
    fn reads_what_fst_reads() {
        let dir = std::env::temp_dir().join(format!("truss-fst-options-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A dll with some of the options' names in it: only those are offered.
        let dll = |names: &[&str]| std::fs::write(dir.join("winhttp.dll"), names.iter().flat_map(|n| n.encode_utf16().flat_map(u16::to_le_bytes).chain([0, 0])).collect::<Vec<u8>>()).unwrap();
        dll(&["layout4"]);
        let mut o = Options::read(&dir);
        assert_eq!((o.layouts, o.has_layouts, o.switch(Switch::Mouse), o.switch(Switch::BackgroundCap)), ([0; 3], true, None, None));
        assert!(!o.live);
        std::fs::write(dir.join("winhttp.dll"), [b"..", LIVE_MARK, b"%ls %s\0"].concat()).unwrap();
        assert!(Options::read(&dir).live);
        dll(&["layout4", "serverlist", "background_cap", "play_history", "long_paths", "escape_pause", "menu_mouse", "fast_scans"]);
        o = Options::read(&dir);
        assert!(Switch::ALL.iter().all(|s| o.switch(*s) == Some(!matches!(s, Switch::MenuMouse | Switch::FastScans))));
        std::fs::write(dir.join("FST.ini"), "[highways]\r\nlayout=2\r\nlayout3=0\r\nlayout4=9\r\n").unwrap();
        o = Options::read(&dir);
        assert_eq!(o.layouts, [2, 0, 2]);
        o.save(Change::Switch(Switch::Mouse, false)).unwrap();
        o.save(Change::Switch(Switch::BackgroundCap, false)).unwrap();
        o.save(Change::Switch(Switch::BackgroundCap, true)).unwrap();
        o.save(Change::Switch(Switch::LongPaths, false)).unwrap();
        o.save(Change::Switch(Switch::MenuMouse, true)).unwrap();
        o.save(Change::Layout(Layout { players: 4, value: 3 })).unwrap();
        assert_eq!((o.layouts, Switch::ALL.map(|s| o.switch(s))), ([2, 0, 3], [Some(false), Some(true), Some(true), Some(false), Some(true), Some(true), Some(false)]));
        // Windows' own reader, which is what FST uses, agrees.
        #[cfg(windows)]
        {
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn GetPrivateProfileIntW(section: *const u16, key: *const u16, default: i32, file: *const u16) -> u32;
            }
            let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
            let file = w(dir.join("FST.ini").to_str().unwrap());
            // SAFETY: the three strings end in a zero and outlive the call.
            let int = |s: &str, k: &str| unsafe { GetPrivateProfileIntW(w(s).as_ptr(), w(k).as_ptr(), 42, file.as_ptr()) };
            assert_eq!([int("highways", "layout"), int("highways", "layout3"), int("highways", "layout4"), int("serverlist", "mouse"), int("highways", "layout2"), int("options", "background_cap"), int("options", "long_paths")], [2, 0, 3, 0, 42, 1, 0]);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn layouts_that_look_the_same_show_as_one() {
        for players in 2..=4 {
            for value in 0..5 {
                assert!(Layout::all(players).contains(&Layout::shown(players, value)));
            }
        }
        assert_eq!([1, 2, 3, 4].map(|v| Layout::shown(2, v).value), [1, 2, 1, 2]);
    }
}
