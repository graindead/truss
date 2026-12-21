//! Installing charts dropped on the window (privately shared ones, say). A .zip / .7z / .rar
//! with one chart goes into the Songs folder as a download would; one with several is a pack,
//! and goes into the pack folder whole, laid out exactly as its author made it (tier folders
//! and all: nothing inside is moved or renamed). A .sng is copied in as it is (Clone Hero reads
//! those directly), and a folder like an archive. The dropped file itself is never changed.

use std::path::{Path, PathBuf};

/// Whether `dir` holds a chart itself (its song.ini or notes file).
fn is_chart_folder(dir: &Path) -> bool {
    ["song.ini", "notes.chart", "notes.mid"].iter().any(|f| dir.join(f).is_file())
        || std::fs::read_dir(dir).is_ok_and(|rd| {
            rd.flatten().any(|e| {
                let n = e.file_name().to_string_lossy().to_ascii_lowercase();
                n == "song.ini" || n == "notes.chart" || n == "notes.mid"
            })
        })
}

/// Every chart under `dir`: chart folders (not looking inside one) and loose .sng files.
fn find_charts(dir: &Path, out: &mut Vec<PathBuf>) {
    if is_chart_folder(dir) {
        out.push(dir.to_path_buf());
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            find_charts(&p, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("sng")) {
            out.push(p);
        }
    }
}

/// `name` in `dir`, or "name (2)", "name (3)"… when that's taken, so nothing is overwritten.
/// For a file, the number goes before its extension.
fn unique(dir: &Path, name: &str, is_file: bool) -> PathBuf {
    let name = crate::download::sanitize_filename(name);
    let first = dir.join(&name);
    if !first.exists() {
        return first;
    }
    let p = Path::new(&name);
    let (stem, ext) = match (p.file_stem(), p.extension()) {
        (Some(s), Some(e)) if is_file => (s.to_string_lossy().to_string(), format!(".{}", e.to_string_lossy())),
        _ => (name.clone(), String::new()),
    };
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|c| !c.exists())
        .expect("a free name")
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let dest = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &dest)?;
        } else {
            std::fs::copy(e.path(), dest)?;
        }
    }
    Ok(())
}

/// The name a found chart gets in the Songs folder: its own folder or file name, or (for a
/// chart lying loose at the top of an archive) the archive's name.
fn name_for(chart: &Path, top: &Path, archive: &Path) -> String {
    if chart == top {
        archive.file_stem().map_or_else(|| "Chart".to_string(), |s| s.to_string_lossy().to_string())
    } else {
        chart.file_name().map_or_else(|| "Chart".to_string(), |s| s.to_string_lossy().to_string())
    }
}

/// What a drop installed.
#[derive(Debug, Clone, PartialEq)]
pub enum Installed {
    /// Single charts, at these paths.
    Charts(Vec<PathBuf>),
    /// A pack: its folder, and how many charts are in it.
    Pack(PathBuf, usize),
}

/// The folder a pack lands as: its own single top folder if it has one (part of the pack, so
/// kept, not unwrapped). None: wrap everything in a folder named after the archive.
fn pack_root(top: &Path) -> Option<PathBuf> {
    let entries: Vec<PathBuf> = std::fs::read_dir(top).ok()?.flatten().map(|e| e.path()).collect();
    match entries.as_slice() {
        [one] if one.is_dir() && !is_chart_folder(one) => Some(one.clone()),
        _ => None,
    }
}

/// Installs what was dropped (`file`): one chart into the Songs folder `library`, several (a
/// pack) into `packs` as they are laid out.
pub async fn install(file: PathBuf, library: PathBuf, packs: PathBuf, keep_video: bool) -> Result<Installed, String> {
    let shown = file.file_name().map_or_else(|| file.display().to_string(), |n| n.to_string_lossy().to_string());
    if !library.is_dir() {
        return Err("Choose your Songs folder in Settings first.".into());
    }
    if file.starts_with(&library) || file.starts_with(&packs) {
        return Err(format!("\"{shown}\" is already in your Songs folder."));
    }
    // A folder: copied in (it stays where it is). Several charts in it make it a pack, copied
    // whole into the pack folder.
    if file.is_dir() {
        let mut found = Vec::new();
        find_charts(&file, &mut found);
        let copy = |from: &Path, to: &Path| -> Result<(), String> {
            if from.is_dir() { copy_dir(from, to) } else { std::fs::copy(from, to).map(|_| ()) }.map_err(|e| format!("Couldn't copy \"{shown}\": {e}"))
        };
        return match found.as_slice() {
            [] => Err(format!("No Clone Hero chart was found in \"{shown}\".")),
            [one] => {
                let dest = unique(&library, &name_for(one, &PathBuf::new(), &file), one.is_file());
                copy(one, &dest)?;
                Ok(Installed::Charts(vec![dest]))
            }
            many => {
                std::fs::create_dir_all(&packs).map_err(|e| e.to_string())?;
                let dest = unique(&packs, &shown, false);
                copy(&file, &dest)?;
                Ok(Installed::Pack(dest, many.len()))
            }
        };
    }
    let ext = file.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if ext == "sng" {
        let dest = unique(&library, &shown, true);
        std::fs::copy(&file, &dest).map_err(|e| format!("Couldn't copy \"{shown}\": {e}"))?;
        return Ok(Installed::Charts(vec![dest]));
    }
    unpack_and_place(&file, &shown, &library, &packs, keep_video).await
}

#[cfg(feature = "rhythmverse")]
async fn unpack_and_place(file: &Path, shown: &str, library: &Path, packs: &Path, keep_video: bool) -> Result<Installed, String> {
    // Unpacked next to the library (same drive, so moving the charts in is a rename), and
    // cleared away afterwards whatever happens.
    let work = library.join(format!(".truss-tmp-drop-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis())));
    let _guard = crate::download::TempGuard(Some(work.clone()));
    let top = work.join("x");
    crate::rhythmverse::unpack_any(file.to_path_buf(), &top, keep_video)
        .await
        .map_err(|e| format!("Couldn't open \"{shown}\": {e}"))?;
    // Archives inside the archive (a pack of zips, say) are unpacked where they sit, into
    // folders named after them, as the Packs page does.
    crate::rhythmverse::unpack_nested(&top, keep_video).await?;
    let mut found = Vec::new();
    find_charts(&top, &mut found);
    match found.as_slice() {
        [] => Err(format!("No Clone Hero chart was found in \"{shown}\".")),
        [one] => {
            let dest = unique(library, &name_for(one, &top, file), one.is_file());
            crate::download::move_path(one, &dest)?;
            Ok(Installed::Charts(vec![dest]))
        }
        // A pack: moved in whole, its layout untouched (its own top folder if it has one,
        // else wrapped in one named after the archive).
        many => {
            std::fs::create_dir_all(packs).map_err(|e| format!("Couldn't make the pack folder: {e}"))?;
            let (from, name) = match pack_root(&top) {
                Some(root) => {
                    let name = root.file_name().map_or_else(|| name_for(&top, &top, file), |n| n.to_string_lossy().to_string());
                    (root, name)
                }
                None => (top.clone(), name_for(&top, &top, file)),
            };
            let dest = unique(packs, &name, false);
            crate::download::move_path(&from, &dest)?;
            Ok(Installed::Pack(dest, many.len()))
        }
    }
}

#[cfg(not(feature = "rhythmverse"))]
async fn unpack_and_place(_: &Path, shown: &str, _: &Path, _: &Path, _: bool) -> Result<Installed, String> {
    Err(format!("This build of Truss can't open archives like \"{shown}\"; drop a .sng or a chart folder."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("truss-drop-{name}-{}", std::process::id())); // nosemgrep: test scratch folder, never in the app
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn zip(path: &Path, files: &[(&str, &str)]) {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (p, body) in files {
            z.start_file(*p, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(body.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn single_charts_go_in_without_overwriting() {
        let base = scratch("single");
        let (songs, packs, src) = (base.join("Songs"), base.join("Packs"), base.join("src"));
        for d in [&songs, &src] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::create_dir_all(songs.join("Band - One")).unwrap();
        std::fs::write(songs.join("Band - One").join("song.ini"), "[song]\nname = old\n").unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let run = |f: PathBuf| rt.block_on(install(f, songs.clone(), packs.clone(), false));

        zip(&src.join("one.zip"), &[("Band - One/song.ini", "[song]\nname = One\n"), ("Band - One/notes.chart", "x")]);
        assert_eq!(run(src.join("one.zip")).unwrap(), Installed::Charts(vec![songs.join("Band - One (2)")]));
        assert_eq!(std::fs::read_to_string(songs.join("Band - One").join("song.ini")).unwrap(), "[song]\nname = old\n", "the old chart is untouched");
        assert!(src.join("one.zip").is_file(), "the dropped file stays");

        // A loose chart at the top of an archive is named after the archive; a .sng is copied.
        zip(&src.join("Solo Thing.zip"), &[("song.ini", "[song]\n")]);
        assert_eq!(run(src.join("Solo Thing.zip")).unwrap(), Installed::Charts(vec![songs.join("Solo Thing")]));
        std::fs::write(src.join("a.sng"), b"SNGPKG").unwrap();
        assert_eq!(run(src.join("a.sng")).unwrap(), Installed::Charts(vec![songs.join("a.sng")]));
        assert_eq!(run(src.join("a.sng")).unwrap(), Installed::Charts(vec![songs.join("a (2).sng")]));
        std::fs::write(src.join("notes.txt"), b"hello").unwrap();
        assert!(run(src.join("notes.txt")).is_err());
        assert!(!packs.exists(), "single charts never go to the pack folder");
        assert!(std::fs::read_dir(&songs).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with(".truss-tmp")), "nothing left over");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_pack_keeps_its_tier_folders() {
        let base = scratch("pack");
        let (songs, packs, src) = (base.join("Songs"), base.join("Packs"), base.join("src"));
        for d in [&songs, &src] {
            std::fs::create_dir_all(d).unwrap();
        }
        let rt = tokio::runtime::Runtime::new().unwrap();
        let run = |f: PathBuf| rt.block_on(install(f, songs.clone(), packs.clone(), false));

        // With its own top folder: that folder is the pack, tiers inside untouched.
        zip(
            &src.join("download.zip"),
            &[
                ("Cool Pack/- Tier 1 -/Song A/notes.chart", "x"),
                ("Cool Pack/- Tier 1 -/Song B/notes.mid", "x"),
                ("Cool Pack/- Tier 2 -/Song C/song.ini", "[song]\n"),
            ],
        );
        assert_eq!(run(src.join("download.zip")).unwrap(), Installed::Pack(packs.join("Cool Pack"), 3));
        for p in ["- Tier 1 -/Song A/notes.chart", "- Tier 1 -/Song B/notes.mid", "- Tier 2 -/Song C/song.ini"] {
            assert!(packs.join("Cool Pack").join(p).is_file(), "{p}");
        }
        // Without one: wrapped in a folder named after the archive, layout as it was.
        zip(&src.join("Loose Pack.zip"), &[("Tier 1/Song A/notes.chart", "x"), ("Tier 2/Song B/notes.chart", "x")]);
        assert_eq!(run(src.join("Loose Pack.zip")).unwrap(), Installed::Pack(packs.join("Loose Pack"), 2));
        assert!(packs.join("Loose Pack/Tier 1/Song A/notes.chart").is_file() && packs.join("Loose Pack/Tier 2/Song B/notes.chart").is_file());
        assert!(std::fs::read_dir(&songs).unwrap().next().is_none(), "nothing loose in Songs");
        let _ = std::fs::remove_dir_all(&base);
    }
}
