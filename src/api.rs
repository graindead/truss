//! Client for the Chorus Encore API (api.enchor.us / files.enchor.us).

use serde::{Deserialize, Serialize};
use std::sync::{Arc, LazyLock};

pub const API_URL: &str = "https://api.enchor.us";
/// GETs a URL's whole body (an error status counts as an error).
pub async fn get_bytes(url: &str) -> Result<bytes::Bytes, reqwest::Error> {
    send_ok(CLIENT.get(url)).await?.bytes().await
}

/// Sends a request; an error status counts as an error.
pub async fn send_ok(req: reqwest::RequestBuilder) -> Result<reqwest::Response, reqwest::Error> {
    req.send().await.and_then(|r| r.error_for_status())
}

/// GETs a URL, giving up after `timeout_s` seconds; the response whatever its status.
pub async fn get(url: &str, timeout_s: u64) -> Result<reqwest::Response, String> {
    CLIENT.get(url).timeout(std::time::Duration::from_secs(timeout_s)).send().await.map_err(|e| e.to_string())
}

/// Runs a network test against Encore, only when TRUSS_TEST_ENCORE is set.
#[cfg(test)]
pub(crate) fn encore_test(test: impl std::future::Future<Output = ()>) {
    if std::env::var_os("TRUSS_TEST_ENCORE").is_some() {
        tokio::runtime::Runtime::new().unwrap().block_on(test);
    }
}

/// For network tests against Encore: up to `per` charts found by each (search, instrument),
/// with their .sng files (without video). Charts whose file can't be fetched are left out.
#[cfg(test)]
pub(crate) async fn encore_sample(queries: &[(&str, Option<&str>)], per: usize) -> Vec<(Arc<Chart>, bytes::Bytes)> {
    let mut out = Vec::new();
    for &(query, instrument) in queries {
        let r = search(query.to_string(), Common::new(1, instrument.map(String::from), None, None)).await.unwrap();
        for c in r.data.into_iter().take(per) {
            let url = format!("{FILES_URL}/{}{}.sng", c.md5, if c.has_video_background { "_novideo" } else { "" });
            if let Ok(b) = get_bytes(&url).await {
                out.push((c, b));
            }
        }
    }
    out
}

/// A file kept in the disk cache at `path`, downloaded from `url` when it isn't there yet.
pub async fn cached_get(url: &str, path: Option<std::path::PathBuf>) -> Result<bytes::Bytes, reqwest::Error> {
    if let Some(p) = &path
        && let Ok(b) = tokio::fs::read(p).await
    {
        return Ok(b.into());
    }
    let bytes = get_bytes(url).await?;
    if let Some(p) = path {
        save_quietly(&p, &bytes).await;
    }
    Ok(bytes)
}

/// Writes a cache file, making its folder; a cache that can't be written is just skipped.
pub async fn save_quietly(path: &std::path::Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }
    let _ = tokio::fs::write(path, bytes).await;
}

pub const FILES_URL: &str = "https://files.enchor.us";
pub const PER_PAGE: u32 = 50;

/// One shared HTTP client: keeps TLS sessions and HTTP/2 connections warm.
pub static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .user_agent(concat!("truss/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(std::time::Duration::from_secs(15))
        .pool_max_idle_per_host(8)
        .build()
        .expect("failed to build HTTP client")
});

/// Drum type filter: (API key, display name).
pub const DRUM_TYPES: &[(&str, &str)] =
    &[("fourLane", "Four Lane"), ("fourLanePro", "Four Lane Pro"), ("fiveLane", "Five Lane")];

/// (API key, display name)
pub const INSTRUMENTS: &[(&str, &str)] = &[
    ("guitar", "Lead Guitar"),
    ("guitarcoop", "Co-op Guitar"),
    ("rhythm", "Rhythm Guitar"),
    ("bass", "Bass"),
    ("drums", "Drums"),
    ("keys", "Keys"),
    ("guitarghl", "GHL Guitar"),
    ("guitarcoopghl", "GHL Co-op"),
    ("rhythmghl", "GHL Rhythm"),
    ("bassghl", "GHL Bass"),
];

pub const DIFFICULTIES: &[(&str, &str)] = &[
    ("expert", "Expert"),
    ("hard", "Hard"),
    ("medium", "Medium"),
    ("easy", "Easy"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum SortKey {
    #[serde(rename = "name")]
    Name,
    #[serde(rename = "artist")]
    Artist,
    #[serde(rename = "album")]
    Album,
    #[serde(rename = "charter")]
    Charter,
    #[serde(rename = "length")]
    Length,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SortDir {
    Asc,
    Desc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct Sort {
    #[serde(rename = "type")]
    pub key: SortKey,
    pub direction: SortDir,
}

/// Fields shared by the quick and advanced search requests.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Common {
    #[serde(rename = "per_page")]
    pub per_page: u32,
    pub page: u32,
    pub instrument: Option<String>,
    pub difficulty: Option<String>,
    pub drum_type: Option<String>,
    pub drums_reviewed: bool,
    pub sort: Option<Sort>,
    pub source: &'static str,
}

impl Common {
    pub fn new(page: u32, instrument: Option<String>, difficulty: Option<String>, sort: Option<Sort>) -> Self {
        Self {
            per_page: PER_PAGE,
            page,
            instrument,
            difficulty,
            drum_type: None,
            drums_reviewed: false,
            sort,
            source: "bridge",
        }
    }
}

#[derive(Debug, Serialize)]
struct SearchRequest<'a> {
    search: &'a str,
    #[serde(flatten)]
    common: Common,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct TextFilter {
    pub value: String,
    pub exact: bool,
    pub exclude: bool,
}

/// Body of `POST /search/advanced`. `None` means "don't filter".
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdvancedFilters {
    pub name: TextFilter,
    pub artist: TextFilter,
    pub album: TextFilter,
    pub genre: TextFilter,
    pub year: TextFilter,
    pub charter: TextFilter,
    /// Minutes.
    pub min_length: Option<f64>,
    pub max_length: Option<f64>,
    pub min_intensity: Option<f64>,
    pub max_intensity: Option<f64>,
    #[serde(rename = "minAverageNPS")]
    pub min_average_nps: Option<f64>,
    #[serde(rename = "maxAverageNPS")]
    pub max_average_nps: Option<f64>,
    #[serde(rename = "minMaxNPS")]
    pub min_max_nps: Option<f64>,
    #[serde(rename = "maxMaxNPS")]
    pub max_max_nps: Option<f64>,
    /// YYYY-MM-DD, or empty.
    pub modified_after: String,
    /// Comma separated MD5s, or empty.
    pub hash: String,
    pub has_solo_sections: Option<bool>,
    pub has_forced_notes: Option<bool>,
    pub has_open_notes: Option<bool>,
    pub has_tap_notes: Option<bool>,
    pub has_lyrics: Option<bool>,
    pub has_vocals: Option<bool>,
    pub has_roll_lanes: Option<bool>,
    #[serde(rename = "has2xKick")]
    pub has_2x_kick: Option<bool>,
    pub has_issues: Option<bool>,
    pub has_video_background: Option<bool>,
    pub modchart: Option<bool>,
}

impl AdvancedFilters {
    fn texts_mut(&mut self) -> [&mut TextFilter; 6] {
        [&mut self.name, &mut self.artist, &mut self.album, &mut self.genre, &mut self.year, &mut self.charter]
    }

    /// The first filter RhythmVerse's chart list can't answer (it only has names, length,
    /// difficulties and dates), for "RhythmVerse charts are hidden: … isn't available".
    pub fn rv_unsupported(&self) -> Option<&'static str> {
        let checks: [(bool, &'static str); 5] = [
            (self.min_intensity.is_some() || self.max_intensity.is_some(), "Intensity"),
            (self.min_average_nps.is_some() || self.max_average_nps.is_some(), "Average NPS"),
            (self.min_max_nps.is_some() || self.max_max_nps.is_some(), "Max NPS"),
            (!self.hash.is_empty(), "Hash"),
            (
                [
                    self.has_solo_sections,
                    self.has_forced_notes,
                    self.has_open_notes,
                    self.has_tap_notes,
                    self.has_lyrics,
                    self.has_vocals,
                    self.has_roll_lanes,
                    self.has_2x_kick,
                    self.has_issues,
                    self.has_video_background,
                    self.modchart,
                ]
                .iter()
                .any(|f| f.is_some()),
                "Features",
            ),
        ];
        checks.into_iter().find(|(set, _)| *set).map(|(_, name)| name)
    }
}

#[derive(Debug, Serialize)]
struct AdvancedRequest<'a> {
    #[serde(flatten)]
    filters: &'a AdvancedFilters,
    #[serde(flatten)]
    common: Common,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SearchResponse {
    pub found: u64,
    pub data: Vec<Arc<Chart>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct NotesData {
    pub instruments: Vec<String>,
    pub has_solo_sections: bool,
    pub has_lyrics: bool,
    pub has_vocals: bool,
    pub has_forced_notes: bool,
    pub has_tap_notes: bool,
    pub has_open_notes: bool,
    #[serde(rename = "has2xKick")]
    pub has_2x_kick: bool,
    pub note_counts: Vec<NoteCount>,
    pub track_hashes: Vec<TrackHash>,
    /// 0 four lane, 1 four lane pro, 2 five lane.
    pub drum_type: Option<u8>,
    pub chart_issues: Vec<ChartIssue>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ChartIssue {
    pub instrument: Option<String>,
    pub difficulty: Option<String>,
    pub note_issue: String,
    pub description: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FolderIssue {
    pub folder_issue: String,
    pub description: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MetadataIssue {
    pub metadata_issue: String,
    pub description: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct TrackHash {
    pub instrument: String,
    pub difficulty: String,
    pub hash: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct NoteCount {
    pub instrument: String,
    pub difficulty: String,
    pub count: u64,
}

/// Only the fields this app uses; everything else in the response is skipped by serde.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Chart {
    pub name: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub year: Option<String>,
    pub charter: Option<String>,
    #[serde(rename = "chartId")]
    pub chart_id: u64,
    pub md5: String,
    #[serde(rename = "albumArtMd5")]
    pub album_art_md5: Option<String>,
    pub song_length: Option<i64>,
    pub diff_band: Option<i32>,
    pub diff_guitar: Option<i32>,
    pub diff_guitar_coop: Option<i32>,
    pub diff_rhythm: Option<i32>,
    pub diff_bass: Option<i32>,
    pub diff_drums: Option<i32>,
    pub diff_keys: Option<i32>,
    pub diff_guitarghl: Option<i32>,
    pub diff_guitar_coop_ghl: Option<i32>,
    pub diff_rhythm_ghl: Option<i32>,
    pub diff_bassghl: Option<i32>,
    pub diff_vocals: Option<i32>,
    pub loading_phrase: Option<String>,
    /// Pack/setlist icon code; empty means "use the charter's icon".
    pub icon: Option<String>,
    pub preview_start_time: Option<i64>,
    /// Seconds.
    pub chart_offset: Option<f64>,
    #[serde(rename = "hasVideoBackground")]
    pub has_video_background: bool,
    #[serde(rename = "modifiedTime")]
    pub modified_time: Option<String>,
    #[serde(rename = "notesData")]
    pub notes_data: Option<NotesData>,
    pub modchart: bool,
    #[serde(rename = "songId")]
    pub song_id: Option<i64>,
    #[serde(rename = "chartHash")]
    pub chart_hash: Option<String>,
    #[serde(rename = "folderIssues")]
    pub folder_issues: Vec<FolderIssue>,
    #[serde(rename = "metadataIssues")]
    pub metadata_issues: Vec<MetadataIssue>,
    #[serde(rename = "packName")]
    pub pack_name: Option<String>,
    #[serde(rename = "applicationUsername")]
    pub application_username: Option<String>,
    #[serde(rename = "applicationDriveId")]
    pub application_drive_id: Option<String>,
    #[serde(rename = "parentFolderId")]
    pub parent_folder_id: Option<String>,
    #[serde(rename = "drivePath")]
    pub drive_path: Option<String>,
    /// Set for results from RhythmVerse (experimental source); `None` for Chorus Encore.
    #[cfg(feature = "rhythmverse")]
    #[serde(skip)]
    pub rv: Option<Arc<crate::rhythmverse::RvFile>>,
}

impl Chart {
    pub fn diff_for(&self, instrument: &str) -> Option<i32> {
        let d = match instrument {
            "guitar" => self.diff_guitar,
            "guitarcoop" => self.diff_guitar_coop,
            "rhythm" => self.diff_rhythm,
            "bass" => self.diff_bass,
            "drums" => self.diff_drums,
            "keys" => self.diff_keys,
            "guitarghl" => self.diff_guitarghl,
            "guitarcoopghl" => self.diff_guitar_coop_ghl,
            "rhythmghl" => self.diff_rhythm_ghl,
            "bassghl" => self.diff_bassghl,
            "vocals" => self.diff_vocals,
            "band" => self.diff_band,
            _ => None,
        };
        d.filter(|d| *d >= 0)
    }

    /// True for RhythmVerse results (only possible in the RhythmVerse build).
    pub fn is_rv(&self) -> bool {
        #[cfg(feature = "rhythmverse")]
        return self.rv.is_some();
        #[cfg(not(feature = "rhythmverse"))]
        false
    }

    /// Results with the same key are versions of one song (same grouping as Bridge).
    pub fn group_key(&self) -> i64 {
        self.song_id.unwrap_or(-(self.chart_id as i64))
    }

    /// "artist|name|charter", lowercased: how Bridge matches search results to the library.
    pub fn library_key(&self) -> String {
        library_key(
            self.artist.as_deref().unwrap_or(""),
            self.name.as_deref().unwrap_or(""),
            self.charter.as_deref().unwrap_or(""),
        )
    }

    /// Where this chart lives on Google Drive: (label, folder link).
    pub fn drive_location(&self) -> Option<(String, String)> {
        let id = self.parent_folder_id.as_ref().or(self.application_drive_id.as_ref())?;
        let source = match (&self.pack_name, &self.application_username) {
            (Some(p), _) => p.clone(),
            (None, Some(u)) => format!("{u}'s Charts"),
            _ => "Google Drive".into(),
        };
        let label = match self.drive_path.as_deref().filter(|p| !p.is_empty()) {
            Some(p) if self.parent_folder_id != self.application_drive_id => format!("{source} / {p}"),
            _ => source,
        };
        Some((label, format!("https://drive.google.com/open?id={id}")))
    }

    /// Issue descriptions grouped under headings, filtered and worded like Bridge's sidebar.
    pub fn issue_groups(&self) -> Vec<(String, Vec<String>)> {
        let mut out = Vec::new();
        let meta: Vec<String> = self
            .metadata_issues
            .iter()
            .filter(|i| i.metadata_issue != "extraValue")
            .map(|i| i.description.clone())
            .collect();
        if !meta.is_empty() {
            out.push(("Metadata issues".to_string(), meta));
        }
        let mut folder: Vec<String> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for i in &self.folder_issues {
            if !["albumArtSize", "invalidIni", "multipleVideo", "badIniLine"].contains(&i.folder_issue.as_str())
                && seen.insert(i.folder_issue.clone())
            {
                folder.push(i.description.clone());
            }
        }
        if !folder.is_empty() {
            out.push(("Chart folder issues".to_string(), folder));
        }
        let Some(nd) = &self.notes_data else { return out };
        // (instrument, difficulty) -> [(noteIssue, count, first description)]
        type Group = ((Option<String>, Option<String>), Vec<(String, usize, String)>);
        let mut groups: Vec<Group> = Vec::new();
        for i in &nd.chart_issues {
            let skip = if i.instrument.is_none() {
                i.note_issue == "isDefaultBPM"
            } else {
                ["badEndEvent", "emptyStarPower", "emptySoloSection", "emptyFlexLane", "babySustain"]
                    .contains(&i.note_issue.as_str())
            };
            if skip {
                continue;
            }
            let key = (i.instrument.clone(), i.difficulty.clone());
            let gi = match groups.iter().position(|(k, _)| *k == key) {
                Some(p) => p,
                None => {
                    groups.push((key, Vec::new()));
                    groups.len() - 1
                }
            };
            let list = &mut groups[gi].1;
            match list.iter_mut().find(|(n, _, _)| *n == i.note_issue) {
                Some(e) => e.1 += 1,
                None => list.push((i.note_issue.clone(), 1, i.description.clone())),
            }
        }
        for ((inst, diff), issues) in groups {
            let heading = match inst {
                None => "Chart issues".to_string(),
                Some(inst) => {
                    let name = INSTRUMENTS.iter().find(|(k, _)| *k == inst).map(|(_, l)| l.to_string()).unwrap_or(inst);
                    let d = diff.map(|d| capitalize(&d)).unwrap_or_else(|| "(all difficulties)".into());
                    format!("{name} - {d} issues")
                }
            };
            let lines = issues.into_iter().map(|(kind, n, desc)| issue_text(&kind, n, desc)).collect();
            out.push((heading, lines));
        }
        out
    }

    pub fn length_str(&self) -> String {
        match self.song_length {
            Some(ms) if ms > 0 => clock(ms),
            _ => String::new(),
        }
    }
}

/// A length in ms as "4:05".
pub fn clock(ms: i64) -> String {
    let s = ms / 1000;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Time spent playing: "46 min", "3 h 5 min".
pub fn play_time(ms: u64) -> String {
    let min = (ms + 30_000) / 60_000;
    match (min / 60, min % 60) {
        (0, 0) => "<1 min".into(),
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

#[cfg(test)]
#[test]
fn play_times_read_well() {
    let t = |min: f64| play_time((min * 60_000.0) as u64);
    assert_eq!([t(0.0), t(0.4), t(46.2), t(59.6), t(185.0)], ["<1 min", "<1 min", "46 min", "1 h", "3 h 5 min"]);
}

/// Formatting tags (`<color=#A7CEED>NEVER ENOUGH</color>`) and extra spaces are ignored, since a
/// song.ini often has them where Chorus lists the plain text.
pub fn library_key(artist: &str, name: &str, charter: &str) -> String {
    let norm = |s: &str| strip_tags(s).split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    format!("{}|{}|{}", norm(artist), norm(name), norm(charter))
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// Bridge's summarised wording for repeated issues.
fn issue_text(kind: &str, n: usize, desc: String) -> String {
    let one = n == 1;
    let (is, s) = if one { ("is", "") } else { ("are", "s") };
    match kind {
        "misalignedTimeSignature" => format!("There {is} {n} misaligned time signature marker{s} in this chart."),
        "badEndEvent" => format!("There {is} {n} invalid \"end\" event{s} in this chart."),
        "badStarPower" => {
            format!("There {is} {n} ignored star power event{s} due to the .ini \"multiplier_note\" setting.")
        }
        "difficultyForbiddenNote" => format!("There {is} {n} note{s} that {is}n't allowed on this track's difficulty."),
        "invalidChord" => format!("There {is} {n} chord{s} that {is}n't allowed for this instrument type."),
        "brokenNote" => format!("There {is} {n} broken note{s} on this track."),
        "badSustainGap" if one => "There is 1 note that has a sustain gap that is too small.".into(),
        "badSustainGap" => format!("There are {n} notes that have sustain gaps that are too small."),
        _ => desc,
    }
}

/// The chart a search is asking for by its MD5: a bare hash, or an Encore link to one
/// (`https://www.enchor.us/chart/<md5>`, as Copy link gives). Lowercase.
pub fn chart_hash(query: &str) -> Option<String> {
    let q = query.trim();
    let h = match q.find("/chart/") {
        Some(i) if q.contains("enchor.us") => q[i + "/chart/".len()..].split(['/', '?', '#']).next().unwrap_or(""),
        Some(_) => return None,
        None => q,
    };
    (h.len() == 32 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| h.to_ascii_lowercase())
}

/// Strips Clone Hero rich-text tags like `<color=#FF0000>` or `<b>` for display.
pub fn strip_tags(s: &str) -> String {
    if !s.contains('<') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        match rest[start..].find('>') {
            Some(end) => rest = &rest[start + end + 1..],
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

/// Whether a search is only symbols ("\u{2020}", "???"). Encore drops those when it looks for words,
/// which leaves an empty search that finds every chart.
fn only_symbols(q: &str) -> bool {
    let q = q.trim();
    !q.is_empty() && q != "*" && !q.chars().any(char::is_alphanumeric)
}

/// A search with the crosses people type (\u{271e} \u{271d} \u{271f}) as the dagger charts are listed with (Justice's
/// album \u{2020}); None when it has none.
pub fn with_daggers(q: &str) -> Option<String> {
    const CROSSES: [char; 3] = ['\u{271e}', '\u{271d}', '\u{271f}'];
    q.contains(CROSSES).then(|| q.replace(CROSSES, "\u{2020}"))
}

/// Charts whose name, artist, album or charter is exactly `value` (the only way Encore finds
/// symbols), in that order.
async fn search_exact(value: &str, common: &Common) -> Result<SearchResponse, String> {
    let is = |v: &str| TextFilter { value: v.to_string(), exact: true, exclude: false };
    let fields = [
        AdvancedFilters { name: is(value), ..Default::default() },
        AdvancedFilters { artist: is(value), ..Default::default() },
        AdvancedFilters { album: is(value), ..Default::default() },
        AdvancedFilters { charter: is(value), ..Default::default() },
    ];
    let pages = futures::future::try_join_all(
        fields.iter().map(|f| async move { post_search("search/advanced", &AdvancedRequest { filters: f, common: common.clone() }).await }),
    )
    .await?;
    Ok(merge(pages))
}

/// Pages of several searches as one, each chart once.
fn merge(pages: Vec<SearchResponse>) -> SearchResponse {
    // All of it here: count what's left without the repeats.
    let whole = pages.iter().all(|p| p.found <= p.data.len() as u64);
    let found: u64 = pages.iter().map(|p| p.found).sum();
    let mut seen = std::collections::HashSet::new();
    let data: Vec<Arc<Chart>> = pages.into_iter().flat_map(|p| p.data).filter(|c| seen.insert(c.md5.clone())).collect();
    SearchResponse { found: if whole { data.len() as u64 } else { found }, data }
}

pub async fn search(query: String, common: Common) -> Result<SearchResponse, String> {
    if only_symbols(&query) {
        // (Without the invisible "draw it as text / as an emoji" mark some keyboards add.)
        let q = query.trim().replace(['\u{fe0e}', '\u{fe0f}'], "");
        let r = search_exact(&q, &common).await?;
        return match with_daggers(&q) {
            Some(q) if r.found == 0 => search_exact(&q, &common).await,
            _ => Ok(r),
        };
    }
    let body = SearchRequest { search: if query.trim().is_empty() { "*" } else { query.trim() }, common };
    post_search("search", &body).await
}

pub async fn advanced_search(filters: Arc<AdvancedFilters>, common: Common) -> Result<SearchResponse, String> {
    let mut filters = Arc::unwrap_or_clone(filters);
    // Encore only finds symbols as an exact match (see `only_symbols`).
    let mut daggers = false;
    for f in filters.texts_mut().into_iter().filter(|f| only_symbols(&f.value)) {
        f.exact = true;
        match with_daggers(&f.value) {
            // Left out: the way charts are listed is the one that matters.
            Some(v) if f.exclude => f.value = v,
            v => daggers |= v.is_some(),
        }
    }
    let r = post_search("search/advanced", &AdvancedRequest { filters: &filters, common: common.clone() }).await?;
    if !daggers || r.found > 0 {
        return Ok(r);
    }
    for f in filters.texts_mut().into_iter().filter(|f| only_symbols(&f.value)) {
        f.value = with_daggers(&f.value).unwrap_or_else(|| f.value.clone());
    }
    post_search("search/advanced", &AdvancedRequest { filters: &filters, common }).await
}

async fn post_search(path: &str, body: &impl Serialize) -> Result<SearchResponse, String> {
    let mut last_err = String::new();
    for attempt in 0..3 {
        if attempt > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(800 * attempt)).await;
        }
        let resp = CLIENT.post(format!("{API_URL}/{path}")).json(body).send().await;
        match resp {
            Ok(r) if r.status().is_success() => {
                let bytes = r.bytes().await.map_err(|e| e.to_string())?;
                return serde_json::from_slice(&bytes).map_err(|e| format!("Bad response: {e}"));
            }
            Ok(r) if r.status().as_u16() == 400 => {
                let msg = r.text().await.unwrap_or_default();
                return Err(format!("Invalid search: {}", msg.chars().take(300).collect::<String>()));
            }
            Ok(r) => last_err = format!("Server returned {}", r.status()),
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(last_err)
}

/// Downloads album art and decodes a small thumbnail off the UI thread.
/// The full image is kept compressed (~50-150 KB) and decoded on demand only
/// for the selected chart, instead of holding 1 MB of RGBA per result.
/// The album art error meaning there is no (usable) cover, as opposed to a failed request.
pub const ART_MISSING: &str = "no album art";

pub async fn fetch_album_art(md5: String, thumb_px: u32) -> Result<(DecodedImage, bytes::Bytes), String> {
    // RhythmVerse results carry their album art's full address instead of an Encore hash.
    let url = if md5.starts_with("https://") { md5.clone() } else { format!("{FILES_URL}/{md5}.jpg") };
    let resp = get(&url, 20).await?;
    if matches!(resp.status().as_u16(), 404 | 410) {
        let _ = tokio::task::spawn_blocking(move || crate::art_cache::write_missing(&md5, thumb_px)).await;
        return Err(ART_MISSING.into());
    }
    let bytes = resp.error_for_status().map_err(|e| e.to_string())?.bytes().await.map_err(|e| e.to_string())?;

    tokio::task::spawn_blocking(move || {
        let Ok(img) = image::load_from_memory(&bytes) else {
            crate::art_cache::write_missing(&md5, thumb_px);
            return Err(ART_MISSING.to_string());
        };
        let thumb = img.thumbnail(thumb_px, thumb_px).to_rgba8();
        crate::art_cache::write(&md5, thumb_px, &thumb);
        Ok((DecodedImage { width: thumb.width(), height: thumb.height(), rgba: thumb.into_raw() }, bytes))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Debug, Clone)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[cfg(test)]
mod tests {
    #[test]
    fn library_key_ignores_tags_and_spaces() {
        assert_eq!(
            library_key("Turnstile", "<color=#A7CEED>NEVER ENOUGH</color>", "Pix_"),
            library_key("Turnstile ", "NEVER  ENOUGH", "pix_")
        );
    }

    use super::*;
    #[test]
    fn symbols_are_searched_for_exactly() {
        for q in ["\u{271e}", " \u{2020}\u{2020}\u{2020} ", "???", "\u{2665}\u{fe0f}"] {
            assert!(only_symbols(q), "{q}");
        }
        // Words in any script, with or without symbols, are searched for as before; so is "all".
        for q in ["", "*", "\u{3c9}", "+44", "Justice \u{2020}", "\u{6771}\u{65b9}"] {
            assert!(!only_symbols(q), "{q}");
        }
        assert_eq!(with_daggers("\u{271e}\u{271d} a"), Some("\u{2020}\u{2020} a".into()));
        assert_eq!(with_daggers("\u{2020}"), None);
    }

    #[test]
    fn merged_searches_list_each_chart_once() {
        let page = |found, ids: &[&str]| SearchResponse { found, data: ids.iter().map(|i| Arc::new(Chart { md5: i.to_string(), ..Default::default() })).collect() };
        let r = merge(vec![page(2, &["a", "b"]), page(0, &[]), page(2, &["b", "c"])]);
        assert_eq!((r.found, r.data.iter().map(|c| c.md5.as_str()).collect::<Vec<_>>()), (3, vec!["a", "b", "c"]));
        // More pages to come: what Encore counts.
        assert_eq!(merge(vec![page(60, &["a"]), page(1, &["b"])]).found, 61);
    }

    /// Not a check: the real searches (TRUSS_SEARCH=<text>).
    #[tokio::test]
    #[ignore = "network"]
    async fn live_symbols() {
        let q = std::env::var("TRUSS_SEARCH").unwrap();
        let c = || Common::new(1, None, None, None);
        let show = |r: SearchResponse| (r.found, r.data.iter().take(3).map(|c| format!("{:?} {:?} {:?}", c.name, c.artist, c.album)).collect::<Vec<_>>());
        println!("SEARCH {:?}", show(search(q.clone(), c()).await.unwrap()));
        let f = AdvancedFilters { album: TextFilter { value: q, ..Default::default() }, ..Default::default() };
        println!("ALBUM {:?}", show(advanced_search(Arc::new(f), c()).await.unwrap()));
    }

    #[test]
    fn chart_hash_takes_links_and_bare_hashes() {
        let h = "0123456789abcdef0123456789ABCDEF";
        let want = Some(h.to_ascii_lowercase());
        assert_eq!(chart_hash(h), want);
        assert_eq!(chart_hash(&format!("  https://www.enchor.us/chart/{h}  ")), want);
        assert_eq!(chart_hash(&format!("enchor.us/chart/{h}?x=1")), want);
        assert_eq!(chart_hash("dragonforce"), None);
        assert_eq!(chart_hash(&h[..31]), None);
        assert_eq!(chart_hash(&format!("https://example.com/chart/{h}")), None);
    }

    #[test]
    fn advanced_body_matches_api() {
        let mut f = AdvancedFilters::default();
        f.artist.value = "dragonforce".into();
        f.min_length = Some(6.0);
        f.has_solo_sections = Some(true);
        let c = Common::new(1, None, None, Some(Sort { key: SortKey::Length, direction: SortDir::Desc }));
        let json = serde_json::to_string(&AdvancedRequest { filters: &f, common: c }).unwrap();
        for key in [
            r#""artist":{"value":"dragonforce","exact":false,"exclude":false}"#,
            r#""minLength":6.0"#,
            r#""hasSoloSections":true"#,
            r#""has2xKick":null"#,
            r#""minAverageNPS":null"#,
            r#""per_page":50"#,
            r#""drumsReviewed":false"#,
            r#""sort":{"type":"length","direction":"desc"}"#,
        ] {
            assert!(json.contains(key), "missing {key} in {json}");
        }
    }
}

#[cfg(test)]
mod memory {
    use super::*;

    /// What search results cost in memory as pages load (TRUSS_MEM_TEST=1; uses Chorus).
    #[test]
    #[ignore]
    fn results_memory() {
        if std::env::var_os("TRUSS_MEM_TEST").is_none() {
            return;
        }
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut kept: Vec<Arc<Chart>> = Vec::new();
        let base = crate::library::memory_private_mb();
        for page in 1..=20 {
            let common = Common::new(page, None, None, None);
            let r = rt.block_on(search(String::new(), common)).unwrap();
            kept.extend(r.data);
        }
        let used = crate::library::memory_private_mb() - base;
        let with_notes = kept.iter().filter(|c| c.notes_data.is_some()).count();
        eprintln!("{} results: {:.1} MB, {:.1} KB each ({} with notes data)", kept.len(), used, used * 1024.0 / kept.len() as f64, with_notes);
    }
}
