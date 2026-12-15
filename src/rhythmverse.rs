//! RhythmVerse (experimental source).
//!
//! RhythmVerse has no public API yet, so this uses the JSON endpoint its own website uses, as
//! lightly and openly as possible:
//! - only live searches you start (one request per search, or per page as you scroll), never a
//!   copy of the whole catalogue;
//! - requests say they come from Truss (no pretending to be a web browser);
//! - only charts hosted on RhythmVerse itself are downloaded in the app. Charts that RhythmVerse
//!   only links to (mostly Google Drive) open in your browser instead.

use crate::api::{CLIENT, Chart, Sort, SortDir, SortKey};
use crate::packs::percent_decode;
use futures::{SinkExt, StreamExt, channel::mpsc::Sender};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const BASE: &str = "https://rhythmverse.co";
const PER_PAGE: u32 = 25;

/// RhythmVerse-specific details of a search result.
#[derive(Debug, Clone, Default)]
pub struct RvFile {
    /// Direct download (hosted on RhythmVerse), if any.
    pub download_url: Option<String>,
    /// Where the chart is hosted when RhythmVerse only links to it (e.g. Google Drive).
    pub external_url: Option<String>,
    /// The chart's page on RhythmVerse.
    pub page_url: String,
    /// The song title, for finding the file again when only the page is known.
    pub title: Option<String>,
}

#[derive(Debug)]
pub struct RvPage {
    pub charts: Vec<Arc<Chart>>,
    pub total: u64,
}

fn absolute(u: &str) -> String {
    if u.starts_with("http://") || u.starts_with("https://") { u.to_string() } else { format!("{BASE}{}", if u.starts_with('/') { u.to_string() } else { format!("/{u}") }) }
}

fn s(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn int(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// RhythmVerse difficulty tiers: 1-6 charted, 0/missing = not charted.
fn diff(file: &Value, data: &Value, key: &str) -> Option<i32> {
    let v = int(&file[key]).or_else(|| int(&data[key]))?;
    (v > 0).then_some(v.min(6) as i32)
}

/// Formats Clone Hero can't load without converting (Rock Band / Guitar Hero console files).
fn needs_conversion(format: &str) -> bool {
    let f = format.to_ascii_lowercase();
    f.starts_with("rb") || f.starts_with("gh") || f.contains("con") || f.contains("xbox") || f.contains("ps3") || f.contains("wii")
}

fn to_chart(song: &Value) -> Option<Chart> {
    let (data, file) = (&song["data"], &song["file"]);
    let format = s(&file["gameformat"]).unwrap_or_default();
    if needs_conversion(&format) {
        return None;
    }
    let file_id = s(&file["file_id"])?;
    let download = s(&file["download_url"]).filter(|u| !u.eq_ignore_ascii_case("none"));
    let mut external = s(&file["external_url"]);
    // Some charters set the "external" link to the chart's own RhythmVerse page; the file is
    // still on RhythmVerse, at download_file/<uploader>/<id>/<file name>.
    let self_link = external.as_deref().is_some_and(|u| host_kind(u) == Host::RvPage);
    if self_link {
        external = None;
    }
    let direct = || {
        let folder = s(&file["user_folder"]).or_else(|| s(&file["user"]))?;
        let name = s(&file["file_name"])?;
        Some(format!("{BASE}/download_file/{folder}/{file_id}/{name}"))
    };
    // Hosted on RhythmVerse = a download link on rhythmverse.co and no outside host.
    let hosted = download
        .as_deref()
        .map(absolute)
        .filter(|u| u.starts_with(BASE) && external.is_none() && (!self_link || u.contains("/download_file/")))
        .or_else(|| if self_link { direct() } else { None });
    let page = s(&file["file_url_full"]).or_else(|| s(&file["file_url"]).map(|u| absolute(&u))).unwrap_or_else(|| BASE.into());
    let art = s(&file["album_art"]).or_else(|| s(&data["album_art"])).map(|u| absolute(&u));
    let charter = s(&file["charter"]).or_else(|| s(&file["author"]["name"]));
    // A stable id that can't collide with Encore's chart ids.
    let chart_id = 9_000_000_000u64 + file_id.bytes().fold(0u64, |h, b| h.wrapping_mul(131).wrapping_add(b as u64)) % 1_000_000_000;
    let length = int(&data["song_length"]).or_else(|| int(&file["file_song_length"])).filter(|l| *l > 0).map(|secs| secs * 1000);
    Some(Chart {
        name: s(&data["title"]).or_else(|| s(&file["file_title"])),
        artist: s(&data["artist"]).or_else(|| s(&file["file_artist"])),
        album: s(&data["album"]).or_else(|| s(&file["file_album"])),
        genre: s(&data["genre"]).or_else(|| s(&file["file_genre"])),
        year: s(&data["year"]).or_else(|| s(&file["file_year"])),
        charter,
        chart_id,
        md5: format!("rv-{file_id}"),
        album_art_md5: art,
        song_length: length,
        diff_guitar: diff(file, data, "diff_guitar"),
        diff_guitar_coop: diff(file, data, "diff_guitar_coop"),
        diff_rhythm: diff(file, data, "diff_rhythm"),
        diff_bass: diff(file, data, "diff_bass"),
        diff_drums: diff(file, data, "diff_drums"),
        diff_keys: diff(file, data, "diff_keys"),
        diff_guitarghl: diff(file, data, "diff_guitarghl"),
        diff_bassghl: diff(file, data, "diff_bassghl"),
        diff_vocals: diff(file, data, "diff_vocals"),
        modified_time: s(&file["update_date"]).map(|d| d.replacen(' ', "T", 1)),
        rv: Some(Arc::new(RvFile {
            download_url: hosted,
            external_url: external,
            page_url: page,
            title: s(&data["title"]).or_else(|| s(&file["file_title"])),
        })),
        ..Default::default()
    })
}

/// Charts per catalogue page. RhythmVerse only pages up to ~249 pages, so large pages are
/// needed to cover the whole Clone Hero section (~134k charts → ~192 pages).
pub const CATALOG_PAGE: u32 = 700;

/// One page of the whole Clone Hero section, newest-changed first (for the local catalogue).
pub async fn fetch_catalog_page(page: u32) -> Result<(Vec<Chart>, u64), String> {
    let form: Vec<(String, String)> = vec![
        ("data_type".into(), "full".into()),
        ("records".into(), CATALOG_PAGE.to_string()),
        ("page".into(), page.to_string()),
        ("sort[0][sort_by]".into(), "update_date".into()),
        ("sort[0][sort_order]".into(), "DESC".into()),
    ];
    post_songs("list", &form, 90, "RhythmVerse").await
}

/// Posts a song query to RhythmVerse; returns the charts and how many match in all. `what`
/// starts any error message.
async fn post_songs(endpoint: &str, form: &[(String, String)], timeout_s: u64, what: &str) -> Result<(Vec<Chart>, u64), String> {
    let resp = CLIENT
        .post(format!("{BASE}/api/ch/songfiles/{endpoint}"))
        // Their endpoint only answers requests marked like this (as their own page sends).
        .header("X-Requested-With", "XMLHttpRequest")
        .header("Content-Type", "application/x-www-form-urlencoded; charset=UTF-8")
        .header("Accept", "application/json")
        .timeout(std::time::Duration::from_secs(timeout_s))
        .body(url_encode(form))
        .send()
        .await
        .map_err(|e| format!("{what}: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("{what}: server returned {}", resp.status()));
    }
    let json: Value = resp.json().await.map_err(|_| "RhythmVerse sent an unexpected reply".to_string())?;
    if json["status"] != "success" {
        return Err("RhythmVerse sent an unexpected reply".into());
    }
    let total = int(&json["data"]["records"]["total_filtered"]).unwrap_or(0).max(0) as u64;
    let charts = json["data"]["songs"].as_array().into_iter().flatten().filter_map(to_chart).collect();
    Ok((charts, total))
}

/// Our instrument keys → RhythmVerse's `instrument[]` filter values.
fn rv_instrument(i: &str) -> Option<&'static str> {
    Some(match i {
        "guitar" => "guitar",
        "bass" => "bass",
        "drums" => "drums",
        "keys" => "keys",
        "rhythm" => "rhythm",
        "guitarcoop" => "guitar_coop",
        "guitarghl" => "guitarghl",
        "bassghl" => "bassghl",
        _ => return None,
    })
}

/// One page of RhythmVerse's Clone Hero section: a search, or the newest charts when `query`
/// is empty.
pub async fn search(
    query: String,
    page: u32,
    sort: Option<Sort>,
    instrument: Option<String>,
    difficulty: Option<String>,
) -> Result<RvPage, String> {
    let q = query.trim().to_string();
    let endpoint = if q.is_empty() { "list" } else { "search/live" };
    let mut form: Vec<(String, String)> = vec![
        ("data_type".into(), "full".into()),
        ("records".into(), PER_PAGE.to_string()),
        ("page".into(), page.to_string()),
    ];
    if !q.is_empty() {
        form.push(("text".into(), q));
    }
    if let Some(i) = instrument.as_deref().and_then(rv_instrument) {
        form.push(("instrument[]".into(), i.into()));
    }
    if let Some(d) = difficulty.as_deref() {
        let code = match d {
            "expert" => "x",
            "hard" => "h",
            "medium" => "m",
            _ => "e",
        };
        form.push(("difficulties[]".into(), code.into()));
    }
    if let Some(sort) = sort {
        let field = match sort.key {
            SortKey::Name => Some("title"),
            SortKey::Artist => Some("artist"),
            SortKey::Length => Some("length"),
            _ => None,
        };
        if let Some(f) = field {
            form.push(("sort[0][sort_by]".into(), f.into()));
            form.push(("sort[0][sort_order]".into(), if sort.direction == SortDir::Asc { "ASC" } else { "DESC" }.into()));
        }
    } else {
        // Newest first, so results can be interleaved with Encore's by date.
        form.push(("sort[0][sort_by]".into(), "update_date".into()));
        form.push(("sort[0][sort_order]".into(), "DESC".into()));
    }
    let (charts, total) = post_songs(endpoint, &form, 20, "RhythmVerse search failed").await?;
    Ok(RvPage { charts: charts.into_iter().map(Arc::new).collect(), total })
}

fn url_encode(form: &[(String, String)]) -> String {
    let enc = |s: &str| {
        s.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
                b' ' => "+".into(),
                _ => format!("%{b:02X}"),
            })
            .collect::<String>()
    };
    form.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&")
}

/// Percent-encodes the path of a RhythmVerse download link (file names contain spaces etc.).
fn encode_url(u: &str) -> String {
    u.chars()
        .map(|c| match c {
            ' ' => "%20".to_string(),
            '#' => "%23".to_string(),
            '[' => "%5B".to_string(),
            ']' => "%5D".to_string(),
            c if c.is_ascii() => c.to_string(),
            c => c.to_string().bytes().map(|b| format!("%{b:02X}")).collect(),
        })
        .collect()
}

/// True if Truss can download this chart (hosted on RhythmVerse, Google Drive or MediaFire).
pub fn can_download(rv: &RvFile) -> bool {
    rv.download_url.is_some() || rv.external_url.as_deref().is_some_and(|u| host_kind(u) != Host::Other)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Host {
    DriveFile,
    DriveFolder,
    MediaFire,
    /// The chart's own RhythmVerse page (the file is on RhythmVerse; see `resolve_rv_page`).
    RvPage,
    Other,
}

fn host_kind(u: &str) -> Host {
    let l = u.to_ascii_lowercase();
    if l.contains("drive.google.com") || l.contains("docs.google.com") || l.contains("drive.usercontent.google.com") {
        if l.contains("/folders/") { Host::DriveFolder } else { Host::DriveFile }
    } else if l.contains("mediafire.com") {
        Host::MediaFire
    } else if l.contains("rhythmverse.co/download/") || l.contains("rhythmverse.co/songfile/") {
        Host::RvPage
    } else {
        Host::Other
    }
}

/// True for a link to a chart's own RhythmVerse page (the file is on RhythmVerse).
pub fn is_rv_page(u: &str) -> bool {
    host_kind(u) == Host::RvPage
}

/// The host name shown when a link can't be downloaded in the app.
pub fn host_name(u: &str) -> String {
    u.split("//").nth(1).and_then(|r| r.split('/').next()).unwrap_or(u).trim_start_matches("www.").to_string()
}

fn drive_id(u: &str) -> Option<String> {
    for marker in ["/file/d/", "/folders/", "id="] {
        if let Some(i) = u.find(marker) {
            let id: String = u[i + marker.len()..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
            if !id.is_empty() {
                return Some(id);
            }
        }
    }
    None
}

/// Downloads a chart (from wherever it's hosted) and installs its chart folder at `staged`.
pub async fn download(
    rv: &RvFile,
    staged: &Path,
    library: &Path,
    tag: &str,
    keep_video: bool,
    tx: &mut Sender<crate::download::Progress>,
) -> Result<(), String> {
    use crate::download::{Progress, TempGuard};
    let work = library.join(format!(".truss-tmp-{tag}-{}", std::process::id()));
    let _guard = TempGuard(Some(work.clone()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| format!("Cannot write to library: {e}"))?;
    let unpacked = work.join("chart");

    match (&rv.download_url, rv.external_url.as_deref().map(|u| (u, host_kind(u)))) {
        (Some(url), _) => {
            let _ = tx.send(Progress::Status("Downloading from RhythmVerse...".into())).await;
            get_archive(&encode_url(url), &work, &unpacked, keep_video, "chart.zip", tx).await?;
        }
        (None, Some((u, Host::DriveFile))) => {
            let id = drive_id(u).ok_or("Couldn't read the Google Drive link")?;
            let _ = tx.send(Progress::Status("Downloading from Google Drive...".into())).await;
            let url = format!("https://drive.usercontent.google.com/download?id={id}&export=download&confirm=t");
            get_archive(&url, &work, &unpacked, keep_video, "chart.bin", tx).await?;
        }
        (None, Some((u, Host::DriveFolder))) => {
            let id = drive_id(u).ok_or("Couldn't read the Google Drive link")?;
            let _ = tx.send(Progress::Status("Reading the Google Drive folder...".into())).await;
            download_drive_folder(&id, &unpacked, keep_video, 0, any_file, tx).await?;
            // Some folders hold an archive rather than loose chart files.
            if find_chart_folder(&unpacked).is_none()
                && let Some(archive) = first_archive(&unpacked)
            {
                let inner = work.join("inner");
                unpack_any(archive, &inner, keep_video).await?;
                let _ = std::fs::remove_dir_all(&unpacked);
                std::fs::rename(&inner, &unpacked).map_err(|e| e.to_string())?;
            }
        }
        (None, Some((u, Host::RvPage))) => {
            let _ = tx.send(Progress::Status("Finding the file on RhythmVerse...".into())).await;
            let url = resolve_rv_page(u, rv.title.as_deref()).await?;
            let _ = tx.send(Progress::Status("Downloading from RhythmVerse...".into())).await;
            get_archive(&encode_url(&url), &work, &unpacked, keep_video, "chart.zip", tx).await?;
        }
        (None, Some((u, Host::MediaFire))) => {
            let _ = tx.send(Progress::Status("Finding the MediaFire download...".into())).await;
            let url = mediafire_link(u).await?;
            get_archive(&url, &work, &unpacked, keep_video, "chart.bin", tx).await?;
        }
        (None, Some((u, Host::Other))) => {
            return Err(format!("This chart is hosted on {}, which Truss can't download from. Open the link to get it.", host_name(u)));
        }
        (None, None) => return Err("RhythmVerse has no download for this chart.".into()),
    }

    let folder = find_chart_folder(&unpacked).ok_or("No Clone Hero chart was found in the download.")?;
    let _ = tx.send(Progress::Status("Moving into library...".into())).await;
    crate::download::move_path(&folder, staged)
}

fn any_file(_: &str) -> bool {
    true
}

/// Downloads a chart pack (Packs page) into `unpacked`: an archive from any direct link, a
/// Google Drive file or folder, or a MediaFire file. Archives inside are unpacked by
/// `unpack_nested` afterwards.
pub(crate) async fn fetch_pack(
    url: &str,
    work: &Path,
    unpacked: &Path,
    keep_video: bool,
    tx: &mut Sender<crate::download::Progress>,
) -> Result<(), String> {
    use crate::download::Progress;
    if crate::mega::parse_link(url).is_some() {
        let file = crate::mega::download_to(url, work, tx).await?;
        let _ = tx.send(Progress::Status("Unpacking...".into())).await;
        return unpack_any(file, unpacked, keep_video).await;
    }
    match host_kind(url) {
        Host::DriveFile => {
            let id = drive_id(url).ok_or("Couldn't read the Google Drive link")?;
            let _ = tx.send(Progress::Status("Downloading from Google Drive...".into())).await;
            let u = format!("https://drive.usercontent.google.com/download?id={id}&export=download&confirm=t");
            get_archive(&u, work, unpacked, keep_video, "pack.bin", tx).await
        }
        Host::DriveFolder => {
            let id = drive_id(url).ok_or("Couldn't read the Google Drive link")?;
            let _ = tx.send(Progress::Status("Reading the Google Drive folder...".into())).await;
            download_drive_folder(&id, unpacked, keep_video, 0, any_file, tx).await
        }
        Host::MediaFire => {
            let _ = tx.send(Progress::Status("Finding the MediaFire download...".into())).await;
            let u = mediafire_link(url).await?;
            get_archive(&u, work, unpacked, keep_video, "pack.bin", tx).await
        }
        _ => {
            let _ = tx.send(Progress::Status("Connecting...".into())).await;
            get_archive(&encode_url(url), work, unpacked, keep_video, "pack.bin", tx).await
        }
    }
}

/// True for the hosts `fetch_pack` can download from (anything else opens in the browser).
pub(crate) fn pack_host_ok(url: &str) -> bool {
    if crate::mega::parse_link(url).is_some() {
        return true;
    }
    let l = url.to_ascii_lowercase();
    match host_kind(url) {
        Host::DriveFile | Host::DriveFolder | Host::MediaFire => true,
        _ => {
            let path = l.split(['?', '#']).next().unwrap_or(&l);
            [".zip", ".7z", ".rar"].iter().any(|e| path.ends_with(e)) || l.contains(".b-cdn.net/")
        }
    }
}

/// Unpacks the .zip / .7z / .rar files found under `dir` (a pack can hold one archive per
/// song, or a Drive folder of archives) into folders named after them, deleting the archives.
/// .sng files are left as they are: Clone Hero reads them directly.
pub(crate) async fn unpack_nested(dir: &Path, keep_video: bool) -> Result<(), String> {
    for _ in 0..3 {
        let found = {
            let dir = dir.to_path_buf();
            tokio::task::spawn_blocking(move || {
                let mut out = Vec::new();
                collect_archives(&dir, 0, &mut out);
                out
            })
            .await
            .map_err(|e| e.to_string())?
        };
        if found.is_empty() {
            break;
        }
        for file in found {
            let name = file.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
            // Later parts of a split .rar are read through its first part.
            if rar_part(&name).is_some_and(|n| n > 1) {
                continue;
            }
            let stem = file.file_stem().unwrap_or_default().to_string_lossy().to_string();
            let stem = match rar_part(&name) {
                Some(_) => stem.rsplit_once('.').map(|(a, _)| a.to_string()).unwrap_or(stem),
                None => stem,
            };
            let target = file.with_file_name(stem.trim());
            unpack_any(file.clone(), &target, keep_video).await?;
            let _ = std::fs::remove_file(&file);
        }
        // Remove the split .rar parts that were read through their first part.
        let dir2 = dir.to_path_buf();
        let _ = tokio::task::spawn_blocking(move || {
            let mut out = Vec::new();
            collect_archives(&dir2, 0, &mut out);
            for f in out {
                let n = f.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
                if rar_part(&n).is_some_and(|p| p > 1) {
                    let _ = std::fs::remove_file(f);
                }
            }
        })
        .await;
    }
    Ok(())
}

/// "x.part2.rar" → 2.
fn rar_part(lower: &str) -> Option<u32> {
    let stem = lower.strip_suffix(".rar")?;
    let (_, part) = stem.rsplit_once(".part")?;
    part.parse().ok()
}

fn collect_archives(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    if depth > 6 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            collect_archives(&p, depth + 1, out);
        } else {
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            if [".zip", ".7z", ".rar"].iter().any(|x| n.ends_with(x)) {
                out.push(p);
            }
        }
    }
}

/// Files a chart's leaderboard hashes come from (lowercase file name).
fn is_note_file(name: &str) -> bool {
    let f = name.rsplit(['/', '\\']).next().unwrap_or(name);
    f.ends_with(".chart") || f.ends_with(".mid") || f.ends_with(".ini")
}

fn is_archive(name: &str) -> bool {
    [".zip", ".7z", ".sng", ".rar"].iter().any(|e| name.ends_with(e))
}

/// Gets just a chart's note files (notes.chart / notes.mid and song.ini) from wherever it's
/// hosted, for working out its leaderboard hashes. Zips are read by byte range and Drive
/// folders file by file, so usually only a few hundred KB are fetched; other archives have to
/// come down whole. Nothing is kept on disk.
pub async fn fetch_note_files(rv: &RvFile) -> Result<Vec<(String, Vec<u8>)>, String> {
    use crate::download::TempGuard;
    static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let work = crate::settings::temp_dir().join(format!("notes-{}-{n}", std::process::id()));
    let _guard = TempGuard(Some(work.clone()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let unpacked = work.join("chart");
    // Progress goes nowhere: dropping the receiver makes every send a no-op.
    let (mut tx, _) = futures::channel::mpsc::channel(1);

    let archive = async |url: &str, tx: &mut Sender<crate::download::Progress>| -> Result<(), String> {
        let keep = |n: &str| safe_rel(n, false).filter(|r| is_note_file(&r.to_string_lossy().to_ascii_lowercase()));
        if crate::zip_ranges::fetch_selected(url, &unpacked, keep, tx).await? {
            return Ok(());
        }
        let file = fetch_to_dir(url, &work, "chart.bin", tx).await?;
        unpack_any(file, &unpacked, false).await
    };
    match (&rv.download_url, rv.external_url.as_deref().map(|u| (u, host_kind(u)))) {
        (Some(url), _) => archive(&encode_url(url), &mut tx).await?,
        (None, Some((u, Host::DriveFile))) => {
            let id = drive_id(u).ok_or("Couldn't read the Google Drive link")?;
            archive(&format!("https://drive.usercontent.google.com/download?id={id}&export=download&confirm=t"), &mut tx).await?
        }
        (None, Some((u, Host::DriveFolder))) => {
            let id = drive_id(u).ok_or("Couldn't read the Google Drive link")?;
            download_drive_folder(&id, &unpacked, false, 0, is_note_file, &mut tx).await?;
            // Some folders hold an archive rather than loose chart files.
            if find_chart_folder(&unpacked).is_none() {
                let _ = std::fs::remove_dir_all(&unpacked);
                let stash = work.join("archive");
                download_drive_folder(&id, &stash, false, 0, is_archive, &mut tx).await?;
                let a = first_archive(&stash).ok_or("No Clone Hero chart was found in the Google Drive folder.")?;
                unpack_any(a, &unpacked, false).await?;
            }
        }
        (None, Some((u, Host::MediaFire))) => archive(&mediafire_link(u).await?, &mut tx).await?,
        (None, Some((u, Host::RvPage))) => archive(&encode_url(&resolve_rv_page(u, rv.title.as_deref()).await?), &mut tx).await?,
        (None, Some((u, Host::Other))) => return Err(format!("This chart is hosted on {}, which Truss can't read.", host_name(u))),
        (None, None) => return Err("RhythmVerse has no download for this chart.".into()),
    }
    let folder = find_chart_folder(&unpacked).ok_or("No Clone Hero chart was found in the download.")?;
    let mut files = Vec::new();
    for e in std::fs::read_dir(&folder).map_err(|e| e.to_string())?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if e.file_type().is_ok_and(|t| t.is_file()) && is_note_file(&name.to_ascii_lowercase()) {
            files.push((name, std::fs::read(e.path()).map_err(|e| e.to_string())?));
        }
    }
    Ok(files)
}

/// Gets a chart archive into `unpacked`. With videos off, a .zip is fetched without its video
/// (only the needed byte ranges); anything else is downloaded whole and unpacked.
async fn get_archive(
    url: &str,
    work: &Path,
    unpacked: &Path,
    keep_video: bool,
    fallback_name: &str,
    tx: &mut Sender<crate::download::Progress>,
) -> Result<(), String> {
    if !keep_video && crate::zip_ranges::fetch_selected(url, unpacked, |n| safe_rel(n, false), tx).await? {
        return Ok(());
    }
    let file = fetch_to_dir(url, work, fallback_name, tx).await?;
    unpack_any(file, unpacked, keep_video).await
}

/// Streams `url` into `dir`, named from the server's file name (or `fallback`). Returns the file.
async fn fetch_to_dir(url: &str, dir: &Path, fallback: &str, tx: &mut Sender<crate::download::Progress>) -> Result<PathBuf, String> {
    use crate::download::Progress;
    use std::io::Write;
    let resp = CLIENT
        .get(url)
        .timeout(std::time::Duration::from_secs(60 * 30))
        .send()
        .await
        .map_err(|e| format!("Download failed: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(match status.as_u16() {
            404 | 410 => "This chart is no longer available: its download link is dead (the file was deleted or moved). Try another version of this song.".into(),
            401 | 403 => "The host refused the download (the file may be private). Open the link in your browser.".into(),
            429 => "The host is limiting downloads right now. Wait a bit and try again.".into(),
            c => format!("Download failed: the host returned {c}"),
        });
    }
    if resp.headers().get("content-type").and_then(|v| v.to_str().ok()).is_some_and(|t| t.starts_with("text/html")) {
        let body = resp.text().await.unwrap_or_default();
        if crate::game_setlists::is_quota_page(&body) {
            return Err("Google Drive's download limit for this file has been reached: too many people downloaded it recently. Try again later (it can take up to a day).".into());
        }
        return Err("Google Drive didn't hand over the file (it may be over its download limit or need a sign-in). Open the link in your browser.".into());
    }
    let headers = resp.headers();
    let name = headers
        .get("content-disposition")
        .and_then(|v| v.to_str().ok())
        .and_then(file_name_from_disposition)
        .map(|n| crate::download::sanitize_filename(&n))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| fallback.to_string());
    let total = resp.content_length();
    let path = dir.join(name);
    let mut out = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(&path).map_err(|e| format!("Cannot write to library: {e}"))?);
    let done = crate::download::read_body(resp, 0, total, tx, |chunk| out.write_all(chunk).map_err(|e| format!("Write failed: {e}"))).await?;
    let _ = tx.send(Progress::Bytes { done, total }).await;
    out.flush().map_err(|e| format!("Write failed: {e}"))?;
    if let Some(t) = total
        && done < t
    {
        return Err(format!(
            "The download was cut off by the server ({:.0} of {:.0} MB). Try again.",
            done as f64 / 1_048_576.0,
            t as f64 / 1_048_576.0
        ));
    }
    Ok(path)
}

fn file_name_from_disposition(cd: &str) -> Option<String> {
    if let Some(i) = cd.find("filename*=") {
        let v = cd[i + 10..].split(';').next()?.trim().trim_matches('"');
        let v = v.strip_prefix("UTF-8''").or_else(|| v.strip_prefix("utf-8''")).unwrap_or(v);
        return Some(percent_decode(v));
    }
    let i = cd.find("filename=")?;
    Some(cd[i + 9..].split(';').next()?.trim().trim_matches('"').to_string())
}

/// Lists a public Google Drive folder by reading its web page (there's no other way without a
/// Google API key). Files are matched to their names by order on the page.
async fn list_drive_folder(id: &str) -> Result<Vec<(String, String, bool)>, String> {
    let html = CLIENT
        .get(format!("https://drive.google.com/drive/folders/{id}"))
        .header("Accept-Language", "en-US,en;q=0.9")
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| host_error(&e, "Google Drive"))?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    // Positions of each distinct data-id="..." in page order.
    let mut groups: Vec<(String, usize)> = Vec::new();
    let mut at = 0;
    while let Some(i) = html[at..].find("data-id=\"") {
        let start = at + i + 9;
        let Some(len) = html[start..].find('"') else { break };
        let found = &html[start..start + len];
        if found != "_gd" && groups.last().is_none_or(|g| g.0 != found) {
            groups.push((found.to_string(), at + i));
        }
        at = start + len;
    }
    let mut entries = Vec::new();
    for (n, (fid, pos)) in groups.iter().enumerate() {
        let end = groups.get(n + 1).map(|g| g.1).unwrap_or(html.len());
        let slice = &html[*pos..end];
        let label = slice.find("aria-label=\"").and_then(|i| {
            let s = &slice[i + 12..];
            s.find('"').map(|e| html_unescape(&s[..e]))
        });
        let label = label.unwrap_or_else(|| fid.clone());
        // Google Docs, Sheets and the like (a pack's credits, say) aren't files to download.
        if GOOGLE_DOCS.iter().any(|d| label.contains(d)) {
            continue;
        }
        // Labels look like "song.ini Text Shared", "Tier 1 Shared folder".
        let name = label
            .split_whitespace()
            .scan(String::new(), |acc, w| {
                if !acc.is_empty() {
                    acc.push(' ');
                }
                acc.push_str(w);
                Some(acc.clone())
            })
            .filter(|cand| has_extension(cand))
            .last()
            .unwrap_or(label.clone());
        // Drive labels folders "... Shared folder" / "... Folder"; files carry their type.
        let is_folder = label.to_ascii_lowercase().ends_with(" folder");
        let name = if is_folder {
            label.trim_end_matches(" Shared folder").trim_end_matches(" Folder").to_string()
        } else {
            name
        };
        entries.push((fid.clone(), crate::download::sanitize_filename(&name), is_folder));
    }
    if entries.is_empty() {
        return Err("The Google Drive folder is empty or not public. Open the link in your browser.".into());
    }
    Ok(entries)
}

/// How Drive labels its own document types (these can't be downloaded as files).
const GOOGLE_DOCS: &[&str] = &[
    " Google Docs",
    " Google Sheets",
    " Google Slides",
    " Google Forms",
    " Google Drawings",
    " Google Sites",
    " Google My Maps",
    " Google Jamboard",
    " Google Apps Script",
];

/// Every file in a public Drive folder and its subfolders: (file id, path inside the folder).
#[cfg_attr(not(test), allow(dead_code))] // used by the pack index builder
pub(crate) async fn drive_tree(url: &str) -> Result<Vec<(String, String)>, String> {
    let id = drive_id(url).ok_or("Couldn't read the Google Drive link")?;
    walk_drive(id, 0, |_| {}).await
}

/// Lists a public Drive folder and its subfolders, down to `DRIVE_MAX_DEPTH` (counting from
/// `depth`): every file as (file id, path inside the folder). `progress` hears how many folders
/// have been read so far.
async fn walk_drive(id: String, depth: u32, mut progress: impl FnMut(usize)) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    let mut folders = vec![(id, String::new(), depth)];
    let mut listed = 0;
    while let Some((fid, rel, d)) = folders.pop() {
        if d > DRIVE_MAX_DEPTH {
            continue;
        }
        let entries = match list_drive_folder(&fid).await {
            Ok(e) => e,
            // An empty subfolder is fine; only the folder itself has to have something in it.
            Err(e) if listed > 0 && e.starts_with("The Google Drive folder is empty") => Vec::new(),
            Err(e) => return Err(e),
        };
        listed += 1;
        progress(listed);
        for (eid, name, is_folder) in entries {
            let path = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            if is_folder {
                folders.push((eid, path, d + 1));
            } else {
                out.push((eid, path));
            }
        }
    }
    Ok(out)
}

fn has_extension(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && (2..=8).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()))
}

fn html_unescape(s: &str) -> String {
    s.replace("&amp;", "&").replace("&#39;", "'").replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">")
}

/// Files fetched from a Google Drive folder at the same time.
const DRIVE_PARALLEL: usize = 4;
/// How deep into a Drive folder's subfolders (a pack's tier folders, say) files are fetched.
const DRIVE_MAX_DEPTH: u32 = 6;

/// Downloads a public Google Drive folder into `dest`, keeping its subfolders as they are. The
/// whole tree is listed first, then the files are fetched a few at a time.
fn download_drive_folder<'a>(
    id: &'a str,
    dest: &'a Path,
    keep_video: bool,
    depth: u32,
    want: fn(&str) -> bool,
    tx: &'a mut Sender<crate::download::Progress>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + 'a>> {
    Box::pin(async move {
        use crate::download::Progress;
        use std::sync::atomic::{AtomicU64, Ordering};
        let listing = walk_drive(id.to_string(), depth, |listed| {
            if listed > 1 {
                let _ = tx.try_send(Progress::Status(format!("Reading the Google Drive folder ({listed} folders)...")));
            }
        })
        .await?;
        std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
        let mut files: Vec<(String, PathBuf)> = Vec::new();
        for (eid, rel) in listing {
            let lower = rel.rsplit('/').next().unwrap_or(&rel).to_ascii_lowercase();
            if lower == "desktop.ini" || (!keep_video && lower.starts_with("video.")) || !want(&lower) {
                continue;
            }
            let path = dest.join(&rel);
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            files.push((eid, path));
        }

        let total = files.len();
        let bytes = Arc::new(AtomicU64::new(0));
        let status = |done: usize, b: u64| {
            Progress::Status(format!("Downloading from Google Drive: {done} of {total} files, {}...", size_text(b)))
        };
        let _ = tx.send(status(0, 0)).await;
        let mut jobs = futures::stream::iter(files.into_iter().map(|(fid, path)| {
            let bytes = bytes.clone();
            async move { fetch_drive_file(&fid, &path, &bytes).await }
        }))
        .buffer_unordered(DRIVE_PARALLEL);
        let mut done = 0;
        let mut tick = tokio::time::interval(std::time::Duration::from_millis(400));
        loop {
            tokio::select! {
                r = jobs.next() => match r {
                    Some(r) => {
                        r?;
                        done += 1;
                        let _ = tx.send(status(done, bytes.load(Ordering::Relaxed))).await;
                    }
                    None => break,
                },
                _ = tick.tick() => {
                    let _ = tx.try_send(status(done, bytes.load(Ordering::Relaxed)));
                }
            }
        }
        Ok(())
    })
}

/// Fetches one file of a Drive folder to `path`, adding what arrives to `bytes`. Drive turns
/// away bursts of requests now and then (503 or 429), so those are tried again after a wait.
async fn fetch_drive_file(fid: &str, path: &Path, bytes: &std::sync::atomic::AtomicU64) -> Result<(), String> {
    let mut wait = 2;
    for attempt in 1.. {
        match fetch_drive_file_once(fid, path, bytes).await {
            Err(e) if attempt < 6 && is_busy(&e) => {
                tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
                wait *= 2;
            }
            r => return r,
        }
    }
    unreachable!()
}

/// A host turning requests away for now (worth trying again), not a missing or private file.
fn is_busy(e: &str) -> bool {
    e.contains("returned 503") || e.contains("returned 500") || e.contains("returned 502") || e.contains("limiting downloads") || e.starts_with("Connection lost") || e.contains("didn't hand over the file")
}

async fn fetch_drive_file_once(fid: &str, path: &Path, bytes: &std::sync::atomic::AtomicU64) -> Result<(), String> {
    use crate::download::Progress;
    let dir = path.parent().ok_or("Bad download path")?;
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let url = format!("https://drive.usercontent.google.com/download?id={fid}&export=download&confirm=t");
    let (ftx, mut frx) = futures::channel::mpsc::channel::<Progress>(8);
    let fetch = async move {
        let mut ftx = ftx;
        fetch_to_dir(&url, dir, &name, &mut ftx).await
    };
    let count = async move {
        let mut last = 0;
        while let Some(p) = frx.next().await {
            if let Progress::Bytes { done, .. } = p {
                bytes.fetch_add(done.saturating_sub(last), std::sync::atomic::Ordering::Relaxed);
                last = done;
            }
        }
    };
    let (got, ()) = futures::join!(fetch, count);
    let got = got?;
    // Keep Drive's listed name (the server's may differ in case/characters).
    if got != path {
        let _ = std::fs::rename(&got, path);
    }
    Ok(())
}

fn size_text(n: u64) -> String {
    if n >= 1_000_000_000 { format!("{:.1} GB", n as f64 / 1e9) } else { format!("{:.0} MB", n as f64 / 1e6) }
}

/// A plain message for a failed request to a chart's host: a missing file means the chart is
/// gone, not that something went wrong in Truss.
fn host_error(e: &reqwest::Error, host: &str) -> String {
    match e.status().map(|s| s.as_u16()) {
        Some(404 | 410) => format!(
            "This chart is no longer available: its {host} link is dead (the files were deleted or moved). Try another version of this song."
        ),
        Some(401 | 403) => format!(
            "This chart isn't available: its {host} files are private or were removed. Open the link in your browser to check."
        ),
        Some(429) => format!("{host} is limiting downloads right now. Wait a bit and try again."),
        Some(code) => format!("{host} returned an error ({code}). Try again later."),
        None => format!("Couldn't reach {host}. Check your connection and try again."),
    }
}

/// The direct download link of a chart whose link is its own RhythmVerse page: RhythmVerse's
/// search (by title) has the uploader folder and file name, matched on the file ID in the link.
async fn resolve_rv_page(page: &str, title: Option<&str>) -> Result<String, String> {
    let id: String = page
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect();
    let not_found = || "Couldn't find this chart's file on RhythmVerse. Open its RhythmVerse page to download it.".to_string();
    let title = title.filter(|t| !t.trim().is_empty()).ok_or_else(not_found)?;
    let body = url_encode(&[
        ("data_type".into(), "full".into()),
        ("records".into(), "25".into()),
        ("page".into(), "1".into()),
        ("text".into(), title.to_string()),
    ]);
    let v: Value = CLIENT
        .post(format!("{BASE}/api/ch/songfiles/search/live"))
        .header("X-Requested-With", "XMLHttpRequest")
        .header("Content-Type", "application/x-www-form-urlencoded; charset=UTF-8")
        .header("Accept", "application/json")
        .timeout(std::time::Duration::from_secs(20))
        .body(body)
        .send()
        .await
        .map_err(|_| "Couldn't reach RhythmVerse. Check your connection and try again.".to_string())?
        .json()
        .await
        .map_err(|_| not_found())?;
    let songs = v["data"]["songs"].as_array().cloned().unwrap_or_default();
    let file = songs.iter().map(|s| &s["file"]).find(|f| s(&f["file_id"]).as_deref() == Some(id.as_str())).ok_or_else(not_found)?;
    let folder = s(&file["user_folder"]).or_else(|| s(&file["user"])).ok_or_else(not_found)?;
    let name = s(&file["file_name"]).ok_or_else(not_found)?;
    Ok(format!("{BASE}/download_file/{folder}/{id}/{name}"))
}

/// MediaFire shows a page with the real download link on it.
async fn mediafire_link(page: &str) -> Result<String, String> {
    let html = CLIENT
        .get(page)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| host_error(&e, "MediaFire"))?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    let mut at = 0;
    while let Some(i) = html[at..].find("download") {
        let pos = at + i;
        // Look for "https://downloadNNNN.mediafire.com/..." around here.
        let start = html[..pos].rfind("https://").filter(|s| pos - s < 12);
        if let Some(s) = start {
            let end = html[s..].find(['"', '\'', ' ', '<']).map(|e| s + e).unwrap_or(html.len());
            let link = html_unescape(&html[s..end]);
            if link.contains(".mediafire.com/") && link.split('/').nth(2).is_some_and(|h| h.starts_with("download")) {
                return Ok(link);
            }
        }
        at = pos + 8;
    }
    Err("Couldn't find the MediaFire download link. Open the link in your browser.".into())
}

fn first_archive(dir: &Path) -> Option<PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    rd.flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| ["zip", "7z", "sng"].contains(&e.to_string_lossy().to_ascii_lowercase().as_str())))
}

/// Unpacks a downloaded .zip / .7z (or places a .sng's files) into `dest`.
pub(crate) async fn unpack_any(file: PathBuf, dest: &Path, keep_video: bool) -> Result<(), String> {
    let dest = dest.to_path_buf();
    tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
        let mut magic = [0u8; 6];
        {
            use std::io::Read;
            let _ = std::fs::File::open(&file).and_then(|mut f| f.read(&mut magic));
        }
        // The file's first bytes decide; the name is only a fallback (a download saved under a
        // made-up name like "chart.zip" can really be a .7z).
        let ext = file.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        let kind = if magic.starts_with(b"PK") {
            "zip"
        } else if magic.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) {
            "7z"
        } else if magic.starts_with(b"SNGPKG") {
            "sng"
        } else if magic.starts_with(b"Rar!") {
            "rar"
        } else {
            ext.as_str()
        };
        match kind {
            "zip" => unzip(&file, &dest, keep_video),
            "7z" => un7z(&file, &dest, keep_video),
            "sng" => unsng(&file, &dest),
            "rar" => unrar_all(&file, &dest, keep_video),
            _ => Err(format!("Truss doesn't know how to open \"{}\".", file.file_name().unwrap_or_default().to_string_lossy())),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A safe relative path for an archive entry (no "..", no absolute paths), or `None` to skip it.
fn safe_rel(name: &str, keep_video: bool) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in name.split(['/', '\\']) {
        match part {
            "" | "." => continue,
            ".." => return None,
            p if p.contains(':') => return None,
            "__MACOSX" => return None,
            p => out.push(p),
        }
    }
    let file = out.file_name()?.to_string_lossy().to_ascii_lowercase();
    if file == "desktop.ini" || (!keep_video && file.starts_with("video.")) {
        return None;
    }
    Some(out)
}

fn write_entry(dest: &Path, rel: &Path, reader: &mut dyn std::io::Read) -> Result<(), String> {
    let out = dest.join(rel);
    if let Some(p) = out.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    let mut w = std::io::BufWriter::new(std::fs::File::create(&out).map_err(|e| format!("Couldn't unpack: {e}"))?);
    std::io::copy(reader, &mut w).map_err(|e| format!("Couldn't unpack: {e}"))?;
    Ok(())
}

/// Shown for an archive that's encrypted (there's nowhere to get its password from).
const NEEDS_PASSWORD: &str = "This archive needs a password, so Truss can't unpack it. If its page has another download, try that one.";

fn zip_error(what: &str, e: zip::result::ZipError) -> String {
    use zip::result::ZipError as Z;
    match e {
        Z::InvalidPassword | Z::UnsupportedArchive(Z::PASSWORD_REQUIRED) => NEEDS_PASSWORD.into(),
        e => format!("{what}: {e}"),
    }
}

/// Truss reads .7z files without the decryption feature, so an encrypted one shows up as an
/// unsupported "compression method" called AES.
fn sevenz_error(what: &str, e: sevenz_rust2::Error) -> String {
    use sevenz_rust2::Error as S;
    match e {
        S::PasswordRequired => NEEDS_PASSWORD.into(),
        S::UnsupportedCompressionMethod(m) if m.starts_with("AES") => NEEDS_PASSWORD.into(),
        e => format!("{what}: {e}"),
    }
}

fn rar_error(what: &str, e: unrar::error::UnrarError) -> String {
    use unrar::error::Code;
    match e.code {
        Code::MissingPassword | Code::BadPassword => NEEDS_PASSWORD.into(),
        _ => format!("{what}: {e}"),
    }
}

fn unzip(file: &Path, dest: &Path, keep_video: bool) -> Result<(), String> {
    let f = std::fs::File::open(file).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|e| zip_error("The download isn't a valid .zip", e))?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| zip_error("Damaged .zip", e))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().map(|n| n.into_owned()).unwrap_or_default();
        let Some(rel) = safe_rel(&name, keep_video) else { continue };
        write_entry(dest, &rel, &mut entry)?;
    }
    Ok(())
}

fn un7z(file: &Path, dest: &Path, keep_video: bool) -> Result<(), String> {
    let mut reader = sevenz_rust2::ArchiveReader::open(file, sevenz_rust2::Password::empty())
        .map_err(|e| sevenz_error("The download isn't a valid .7z", e))?;
    let mut err = None;
    reader
        .for_each_entries(|entry, data| {
            if entry.is_directory() {
                return Ok(true);
            }
            if let Some(rel) = safe_rel(entry.name(), keep_video)
                && let Err(e) = write_entry(dest, &rel, data)
            {
                err = Some(e);
                return Ok(false);
            }
            Ok(true)
        })
        .map_err(|e| sevenz_error("Couldn't unpack the .7z", e))?;
    err.map_or(Ok(()), Err)
}

fn unrar_all(file: &Path, dest: &Path, keep_video: bool) -> Result<(), String> {
    let mut archive = unrar::Archive::new(file)
        .open_for_processing()
        .map_err(|e| rar_error("The download isn't a valid .rar", e))?;
    while let Some(header) = archive.read_header().map_err(|e| rar_error("Couldn't unpack the .rar", e))? {
        let (is_file, name) = {
            let entry = header.entry();
            (entry.is_file(), entry.filename.to_string_lossy().into_owned())
        };
        archive = match safe_rel(&name, keep_video).filter(|_| is_file) {
            Some(rel) => {
                let (data, rest) = header.read().map_err(|e| rar_error("Couldn't unpack the .rar", e))?;
                write_entry(dest, &rel, &mut data.as_slice())?;
                rest
            }
            None => header.skip().map_err(|e| rar_error("Couldn't unpack the .rar", e))?,
        };
    }
    Ok(())
}

fn unsng(file: &Path, dest: &Path) -> Result<(), String> {
    use std::io::Read;
    let mut x = crate::sng::SngExtractor::new(dest);
    let mut f = std::fs::File::open(file).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        x.feed(&buf[..n])?;
    }
    if x.is_done() { Ok(()) } else { Err("The .sng file is incomplete".into()) }
}

fn find_chart_folder(dir: &Path) -> Option<PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    let mut subdirs = Vec::new();
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().to_ascii_lowercase();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            subdirs.push(e.path());
        } else if n == "song.ini" || n == "notes.chart" || n == "notes.mid" {
            return Some(dir.to_path_buf());
        }
    }
    subdirs.into_iter().find_map(|d| find_chart_folder(&d))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Somewhere to send download progress that nobody reads.
    fn progress_sink() -> Sender<crate::download::Progress> {
        let (tx, mut rx) = futures::channel::mpsc::channel(256);
        tokio::spawn(async move { while rx.next().await.is_some() {} });
        tx
    }

    /// Tiny encrypted archives: a .7z and a .rar whose file lists are encrypted, and a .zip with
    /// an encrypted file.
    #[test]
    fn encrypted_archives_say_they_need_a_password() {
        let dir = crate::test_dir().join(format!("truss-encrypted-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let crc = |b: &[u8]| crc32fast::hash(b).to_le_bytes();

        // .7z: 16 bytes of data, then an encoded header whose one coder is AES-256.
        let head = [
            0x17, 0x06, 0x00, 0x01, 0x09, 0x10, 0x00, // one packed stream of 16 bytes
            0x07, 0x0b, 0x01, 0x00, 0x01, 0x24, 0x06, 0xf1, 0x07, 0x01, 0x02, 0x13, 0x00, // the AES coder
            0x0c, 0x10, 0x00, 0x00, // unpacks to 16 bytes
        ];
        let mut start = Vec::new();
        start.extend(16u64.to_le_bytes());
        start.extend((head.len() as u64).to_le_bytes());
        start.extend(crc(&head));
        let mut sevenz = vec![0x37, 0x7a, 0xbc, 0xaf, 0x27, 0x1c, 0, 4];
        sevenz.extend(crc(&start));
        sevenz.extend(start);
        sevenz.extend([0u8; 16]);
        sevenz.extend(head);

        // .rar (RAR5): an archive encryption header, then encrypted headers.
        let mut enc = vec![0x15, 0x04, 0x00, 0x00, 0x00, 0x0f];
        enc.extend([7u8; 16]);
        let mut rar = b"Rar!\x1a\x07\x01\x00".to_vec();
        rar.extend(crc(&enc));
        rar.extend(enc);
        rar.extend([9u8; 64]);

        // .zip: an ordinary one, with its file then marked encrypted (in both its headers).
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        w.start_file("Song/song.ini", zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)).unwrap();
        std::io::Write::write_all(&mut w, b"[song]").unwrap();
        let mut z = w.finish().unwrap().into_inner();
        z[6] |= 1;
        let central = z.windows(4).position(|b| b == b"PK\x01\x02").unwrap();
        z[central + 8] |= 1;

        type Unpack = fn(&Path, &Path, bool) -> Result<(), String>;
        for (name, bytes, unpack) in [("a.7z", sevenz, un7z as Unpack), ("a.rar", rar, unrar_all), ("a.zip", z, unzip)] {
            let f = dir.join(name);
            std::fs::write(&f, bytes).unwrap();
            assert_eq!(unpack(&f, &dir.join("out"), false), Err(NEEDS_PASSWORD.to_string()), "{name}");
            // A file that's just broken still says so.
            std::fs::write(&f, b"not an archive").unwrap();
            assert!(unpack(&f, &dir.join("out"), false).is_err_and(|e| e != NEEDS_PASSWORD), "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn maps_results() {
        let song: Value = serde_json::from_str(r#"{
            "data": {"title": "Home", "artist": "Hue", "album": "A", "year": 2026, "song_length": 205, "diff_guitar": "3", "diff_keys": "0"},
            "file": {"file_id": "12e0e0a7", "gameformat": "rv", "download_url": "/download_file/x/12e0e0a7/HUE - Home.zip",
                     "file_url_full": "https://rhythmverse.co/songfile/12e0e0a7", "album_art": "/assets/album_art/x/a.png",
                     "author": {"name": "Miggy_RG"}, "diff_drums": 5, "update_date": "2026-11-08 01:33:03"}
        }"#).unwrap();
        let c = to_chart(&song).unwrap();
        assert_eq!(c.name.as_deref(), Some("Home"));
        assert_eq!(c.charter.as_deref(), Some("Miggy_RG"));
        assert_eq!(c.song_length, Some(205_000));
        assert_eq!((c.diff_guitar, c.diff_drums, c.diff_keys), (Some(3), Some(5), None));
        assert_eq!(c.album_art_md5.as_deref(), Some("https://rhythmverse.co/assets/album_art/x/a.png"));
        let rv = c.rv.unwrap();
        assert_eq!(rv.download_url.as_deref(), Some("https://rhythmverse.co/download_file/x/12e0e0a7/HUE - Home.zip"));
        assert_eq!(encode_url(rv.download_url.as_deref().unwrap()), "https://rhythmverse.co/download_file/x/12e0e0a7/HUE%20-%20Home.zip");

        // Linked-only charts aren't downloaded in the app; Rock Band files are skipped.
        let ext: Value = serde_json::from_str(r#"{"data": {"title": "T"}, "file": {"file_id": "1", "gameformat": "ch", "download_url": "https://drive.google.com/file/d/x", "external_url": "https://drive.google.com/file/d/x"}}"#).unwrap();
        let e = to_chart(&ext).unwrap();
        assert!(e.rv.as_ref().unwrap().download_url.is_none() && e.rv.as_ref().unwrap().external_url.is_some());
        let con: Value = serde_json::from_str(r#"{"data": {}, "file": {"file_id": "2", "gameformat": "rb3xbox"}}"#).unwrap();
        assert!(to_chart(&con).is_none());

        // A chart whose "external" link is its own RhythmVerse page is hosted on RhythmVerse.
        let own: Value = serde_json::from_str(r#"{"data": {"title": "Shared Trauma"}, "file": {"file_id": "e0178", "gameformat": "ch",
            "download_url": "https://rhythmverse.co/download/e0178", "external_url": "https://rhythmverse.co/download/e0178",
            "user_folder": "someone", "file_name": "Pierce The Veil - Shared Trauma.zip"}}"#).unwrap();
        let rv = to_chart(&own).unwrap().rv.unwrap();
        assert_eq!(rv.download_url.as_deref(), Some("https://rhythmverse.co/download_file/someone/e0178/Pierce The Veil - Shared Trauma.zip"));
        assert!(rv.external_url.is_none() && can_download(&rv));
    }

    /// TRUSS_TEST_RV_DL=<dir>: download Heikki Silvennoinen - You Run, which links to its own
    /// RhythmVerse song page, the way a saved chart list has it.
    #[test]
    fn live_rv_page_download() {
        let Some(dir) = std::env::var_os("TRUSS_TEST_RV_DL") else { return };
        let dir = PathBuf::from(dir);
        let rv = RvFile {
            external_url: Some("https://rhythmverse.co/songfile/98db0619df804b1fae77e713ee2c7464".into()),
            title: Some("You Run".into()),
            ..Default::default()
        };
        let staged = dir.join("rvpage - You Run");
        let rt = tokio::runtime::Runtime::new().unwrap();
        let r = rt.block_on(async {
            let mut tx = progress_sink();
            download(&rv, &staged, &dir, "rvpage", false, &mut tx).await
        });
        let files: Vec<String> =
            std::fs::read_dir(&staged).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        println!("rvpage: {r:?} {files:?}");
        assert!(r.is_ok() && files.iter().any(|f| f.eq_ignore_ascii_case("song.ini")));
    }

    /// Pierce the Veil - Shared Trauma links to its own RhythmVerse page. Saved chart lists only
    /// have that link and the title; the file is found through RhythmVerse's search.
    #[tokio::test]
    #[ignore = "network"]
    async fn live_rv_page_link() {
        let url = resolve_rv_page("https://rhythmverse.co/download/e017872637fd41dcb77111a59273336e", Some("Shared Trauma")).await.unwrap();
        assert!(url.ends_with("/e017872637fd41dcb77111a59273336e/Pierce The Veil - Shared Trauma.zip"), "{url}");
        let resp = CLIENT.get(encode_url(&url)).header("Range", "bytes=0-15").send().await.unwrap();
        assert!(resp.status().is_success());
        assert_eq!(resp.headers()["content-type"], "application/octet-stream");
    }

    #[test]
    fn links_and_paths() {
        assert_eq!(drive_id("https://drive.google.com/file/d/1QjXY-C_h/view?usp=sharing").as_deref(), Some("1QjXY-C_h"));
        assert_eq!(drive_id("https://drive.google.com/drive/u/0/folders/1b5Bq?usp=x").as_deref(), Some("1b5Bq"));
        assert_eq!(drive_id("https://drive.google.com/open?id=abc_9").as_deref(), Some("abc_9"));
        assert_eq!(host_kind("https://drive.google.com/drive/folders/x"), Host::DriveFolder);
        assert_eq!(host_kind("https://www.mediafire.com/file/x/y.zip/file"), Host::MediaFire);
        assert_eq!(host_kind("https://mega.nz/file/x"), Host::Other);
        assert_eq!(host_name("https://www.mediafire.com/file/x"), "mediafire.com");
        assert_eq!(safe_rel("Song/notes.chart", true), Some(PathBuf::from("Song").join("notes.chart")));
        assert_eq!(safe_rel("../evil.txt", true), None);
        assert_eq!(safe_rel("C:/evil.txt", true), None);
        assert_eq!(safe_rel("Song/video.mp4", false), None);
        assert_eq!(safe_rel("__MACOSX/._x", true), None);
        assert!(has_extension("song.ini") && has_extension("notes.chart") && !has_extension("Everlong (Foo Fighters)"));
        assert_eq!(file_name_from_disposition("attachment; filename=\"Foo - Bar.7z\"").as_deref(), Some("Foo - Bar.7z"));
        assert_eq!(file_name_from_disposition("attachment; filename*=UTF-8''A%20B.zip").as_deref(), Some("A B.zip"));
    }

    /// Network test (TRUSS_TEST_RV_DL=<dir>): a .7z hosted on RhythmVerse downloads and previews.
    #[test]
    fn live_7z_from_rhythmverse() {
        // A .7z on RhythmVerse is saved as "chart.zip" (the server sends no file name); it must
        // still be opened as a .7z, then load as a preview.
        let Some(dir) = std::env::var_os("TRUSS_TEST_RV_DL") else { return };
        let dir = PathBuf::from(dir);
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let p = search("Blvd. Nights".into(), 1, None, None, None).await.unwrap();
            let c = p
                .charts
                .into_iter()
                .find(|c| c.rv.as_ref().and_then(|r| r.download_url.as_deref()).is_some_and(|u| u.ends_with(".7z")))
                .expect("a .7z on RhythmVerse");
            let mut tx = progress_sink();
            let staged = dir.join("7z-test");
            let _ = std::fs::remove_dir_all(&staged);
            download(c.rv.as_ref().unwrap(), &staged, &dir, "7z", false, &mut tx).await.unwrap();
            let files: Vec<String> =
                std::fs::read_dir(&staged).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_lowercase()).collect();
            println!("{files:?}");
            assert!(files.iter().any(|f| f.ends_with(".chart") || f.ends_with(".mid")));
            let loaded = crate::preview::rv_cache::load_folder(&staged, -1.0).unwrap();
            assert!(!loaded.parsed.tracks.is_empty());
        });
    }

    /// Network test: TRUSS_TEST_RV_DL=<dir> downloads the first downloadable "everlong" result
    /// of each kind (RhythmVerse-hosted, Drive file, Drive folder) into that scratch folder.
    #[test]
    fn live_downloads() {
        let Some(dir) = std::env::var_os("TRUSS_TEST_RV_DL") else { return };
        let dir = PathBuf::from(dir);
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let mut picked: Vec<(&str, Arc<Chart>)> = Vec::new();
            for q in ["everlong", "metallica", "the warning"] {
                let p = search(q.into(), 1, None, None, None).await.unwrap();
                for c in p.charts {
                    let rv = c.rv.clone().unwrap();
                    let kind = match (&rv.download_url, rv.external_url.as_deref().map(host_kind)) {
                        (Some(_), _) => "rhythmverse",
                        (None, Some(Host::DriveFile)) => "drive-file",
                        (None, Some(Host::DriveFolder)) => "drive-folder",
                        _ => continue,
                    };
                    if !picked.iter().any(|(k, _)| *k == kind) {
                        picked.push((kind, c));
                    }
                }
            }
            for (kind, c) in picked {
                let mut tx = progress_sink();
                let staged = dir.join(format!("{kind} - {}", crate::download::sanitize_filename(c.name.as_deref().unwrap_or("?"))));
                let t = std::time::Instant::now();
                let r = download(c.rv.as_ref().unwrap(), &staged, &dir, kind, false, &mut tx).await;
                let files: Vec<String> = std::fs::read_dir(&staged)
                    .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
                    .unwrap_or_default();
                println!("{kind}: {:?} in {:?} -> {r:?} {files:?}", c.name, t.elapsed());
            }
        });
    }

    /// Network test: TRUSS_TEST_RV=1 runs one real search.
    /// TRUSS_TEST_RV_HOSTED=1: request a sample of RhythmVerse-hosted files from the local chart
    /// list (first bytes only) and report any that don't come back as a file.
    #[test]
    fn live_hosted_sample() {
        if std::env::var("TRUSS_TEST_RV_HOSTED").is_err() {
            return;
        }
        let db = crate::settings::cache_dir().unwrap().join("rhythmverse.sqlite");
        let con = rusqlite::Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let mut st = con
            .prepare("select name, download_url from charts where download_url != '' order by random() limit 60")
            .unwrap();
        let rows: Vec<(String, String)> =
            st.query_map([], |r| Ok((r.get::<_, Option<String>>(0)?.unwrap_or_default(), r.get(1)?))).unwrap().flatten().collect();
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let (mut ok, mut bad) = (0, 0);
            for (name, url) in rows {
                let r = CLIENT.get(encode_url(&url)).header("Range", "bytes=0-15").send().await;
                match r {
                    Ok(resp) => {
                        let status = resp.status();
                        let ct = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                        if status.is_success() && !ct.starts_with("text/html") {
                            ok += 1;
                        } else {
                            bad += 1;
                            println!("BAD {status} {ct} | {name} | {url}");
                        }
                    }
                    Err(e) => {
                        bad += 1;
                        println!("ERR {e} | {name} | {url}");
                    }
                }
            }
            println!("hosted sample: {ok} ok, {bad} not a file");
        });
    }

    /// Bladee - Be Nice 2 Me: its Google Drive folder was deleted.
    #[tokio::test]
    #[ignore = "network"]
    async fn live_dead_drive_folder() {
        let e = list_drive_folder("1J4GnVBUjqGvalft84HSjq1K_eH0szaaU").await.unwrap_err();
        assert!(e.starts_with("This chart is no longer available"), "{e}");
    }

    /// TRUSS_TEST_RV_DRIVE=<drive url>: fetch just the note files and print their hashes.
    #[test]
    fn live_note_files() {
        let Ok(url) = std::env::var("TRUSS_TEST_RV_DRIVE") else { return };
        let rv = RvFile { external_url: Some(url), ..Default::default() };
        let files = tokio::runtime::Runtime::new().unwrap().block_on(fetch_note_files(&rv)).unwrap();
        for (n, d) in &files {
            println!("{n}: {} bytes", d.len());
        }
        for (i, d, h) in crate::trackhash::hash_files(&files, None).unwrap().tracks {
            println!("{i} {d}: {h}");
        }
    }

    #[test]
    fn live_search() {
        if std::env::var("TRUSS_TEST_RV").is_err() {
            return;
        }
        let rt = tokio::runtime::Runtime::new().unwrap();
        let p = rt.block_on(search("everlong".into(), 1, None, None, None)).unwrap();
        let hosted = p.charts.iter().filter(|c| c.rv.as_ref().unwrap().download_url.is_some()).count();
        println!("{} total, {} on this page, {} hosted on RhythmVerse", p.total, p.charts.len(), hosted);
        assert!(!p.charts.is_empty());
    }
}


