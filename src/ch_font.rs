//! Clone Hero's own font (Lato), so player names are shown as the game shows them. The game
//! keeps Lato in its asset files as whole TrueType fonts; the faces needed are read from there
//! when Truss starts, on this computer, from the user's own install, and handed to iced.
//! Nothing is copied out or saved. Without an install, names stay in Truss's own font.

use iced::Font;
use iced::font::{Family, Weight};
use std::sync::atomic::{AtomicBool, Ordering};

static LOADED: AtomicBool = AtomicBool::new(false);

/// Lato, regular weight, as Clone Hero shows player names (`<b>` makes it Lato Bold).
const LATO: Font = Font { family: Family::Name("Lato"), weight: Weight::Normal, ..Font::DEFAULT };

/// The faces wanted, by subfamily name: regular, and bold for names in `<b>` tags.
const FACES: [&str; 2] = ["Regular", "Bold"];

/// The font player names are shown in: Clone Hero's once it's loaded, else Truss's own.
pub fn names() -> Font {
    if LOADED.load(Ordering::Relaxed) { LATO } else { Font::DEFAULT }
}

/// A face was handed to iced.
pub fn loaded() {
    LOADED.store(true, Ordering::Relaxed);
}

/// Lato's faces out of the Clone Hero install, if it can be found (empty if not).
pub async fn read() -> Vec<Vec<u8>> {
    tokio::task::spawn_blocking(|| {
        let Some(data) = crate::ch_sprites::find_install().and_then(|i| crate::unity_assets::data_folder(&i)) else { return Vec::new() };
        let mut files: Vec<_> = std::fs::read_dir(&data)
            .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "assets")).collect())
            .unwrap_or_default();
        // Lato is in sharedassets0 in today's game; the others are looked through only if not.
        files.sort_by_key(|p| !p.file_name().is_some_and(|n| n == "sharedassets0.assets"));
        let mut found: Vec<(String, Vec<u8>)> = Vec::new();
        for f in files {
            let Ok(bytes) = std::fs::read(&f) else { continue };
            for (family, sub, font) in fonts_in(&bytes) {
                if family == "Lato" && FACES.contains(&sub.as_str()) && !found.iter().any(|(s, _)| *s == sub) {
                    found.push((sub, font.to_vec()));
                }
            }
            if found.len() == FACES.len() {
                break;
            }
        }
        found.into_iter().map(|(_, f)| f).collect()
    })
    .await
    .unwrap_or_default()
}

fn be16(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn be32(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// A TrueType font's family and subfamily names (name IDs 1 and 2), from its name table.
fn font_names(font: &[u8]) -> Option<(String, String)> {
    let tables = be16(font, 4)?;
    let name = (0..tables).find(|&i| font.get(12 + 16 * i..16 + 16 * i) == Some(b"name"))?;
    let (off, len) = (be32(font, 20 + 16 * name)?, be32(font, 24 + 16 * name)?);
    let t = font.get(off..off + len)?;
    let (count, strings) = (be16(t, 2)?, be16(t, 4)?);
    let mut got: [Option<String>; 2] = [None, None];
    for j in 0..count {
        let r = 6 + 12 * j;
        let (platform, id, l, o) = (be16(t, r)?, be16(t, r + 6)?, be16(t, r + 8)?, be16(t, r + 10)?);
        let Some(slot) = id.checked_sub(1).and_then(|i| got.get_mut(i)).filter(|s| s.is_none()) else { continue };
        let s = t.get(strings + o..strings + o + l)?;
        *slot = Some(match platform {
            // Unicode and Windows names are UTF-16, big-endian.
            0 | 3 => String::from_utf16_lossy(&s.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()),
            _ => s.iter().map(|&c| c as char).collect(),
        });
    }
    let [Some(family), Some(sub)] = got else { return None };
    Some((family, sub))
}

/// The whole TrueType fonts in a Unity asset file: each is kept as a byte array, its length
/// (little-endian) just before it. (family, subfamily, the font)
fn fonts_in(b: &[u8]) -> Vec<(String, String, &[u8])> {
    let mut out = Vec::new();
    let mut i = 4;
    while i + 12 <= b.len() {
        if b[i..i + 4] != [0, 1, 0, 0] {
            i += 1;
            continue;
        }
        let len = u32::from_le_bytes([b[i - 4], b[i - 3], b[i - 2], b[i - 1]]) as usize;
        let font = b.get(i..i + len).filter(|_| (1000..30_000_000).contains(&len));
        // The table directory must fit inside the length, or it's not a font.
        let fits = |f: &[u8]| {
            let n = be16(f, 4).unwrap_or(0);
            (4..=40).contains(&n) && (0..n).all(|k| matches!((be32(f, 20 + 16 * k), be32(f, 24 + 16 * k)), (Some(o), Some(l)) if o + l <= f.len()))
        };
        match font.filter(|f| fits(f)).and_then(|f| Some((font_names(f)?, f))) {
            Some(((family, sub), f)) => {
                out.push((family, sub, f));
                i += len;
            }
            None => i += 1,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Finds Lato in a real install (TRUSS_CH_DIR, the folder with Clone Hero.exe).
    #[test]
    #[ignore]
    fn finds_lato_in_a_real_install() {
        let Some(dir) = std::env::var_os("TRUSS_CH_DIR") else { return };
        let data = crate::unity_assets::data_folder(std::path::Path::new(&dir)).expect("not an install");
        let bytes = std::fs::read(data.join("sharedassets0.assets")).unwrap();
        let fonts = fonts_in(&bytes);
        for f in &fonts {
            eprintln!("{} {} ({} bytes)", f.0, f.1, f.2.len());
        }
        for face in FACES {
            assert!(fonts.iter().any(|f| f.0 == "Lato" && f.1 == face), "no Lato {face}");
        }
    }

    #[test]
    fn not_fooled_by_stray_bytes() {
        // A font-looking start with nothing behind it.
        let mut b = vec![0u8; 64];
        b[4..8].copy_from_slice(&2000u32.to_le_bytes());
        b[8..12].copy_from_slice(&[0, 1, 0, 0]);
        assert!(fonts_in(&b).is_empty());
    }
}
