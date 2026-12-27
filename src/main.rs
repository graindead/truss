#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod advanced;
mod api;
mod title_bar;
mod drop_down;
mod drop_install;
mod art_cache;
mod rich;
mod audio;
mod chart;
mod chopt;
mod curves;
mod graph;
mod download;
mod extras;
mod icons;
mod issues;
mod leaderboard;
mod leaderboard_ui;
mod library;
mod fst;
mod library_tools;
mod repair;
mod library_ui;
mod lyrics;
mod preview;
mod progress;
mod preview_panel;
#[cfg(feature = "rhythmverse")]
mod rhythmverse;
#[cfg(feature = "rhythmverse")]
mod rv_ui;
#[cfg(feature = "rhythmverse")]
mod rv_catalog;
#[cfg(feature = "rhythmverse")]
mod zip_ranges;
mod scenes;
mod scenes_ui;
mod settings;
mod style;
mod updater;
mod setlists;
mod sng;
mod textures;
mod trackhash;
mod taskbar_icon;
mod themes;
mod theme_maker;
mod backdrop;
mod icon_paint;
mod fretwork;
mod fretwork_filter;
mod players;
mod profile_editor;
mod similar;
mod tools_ui;
mod optimal;
mod path_play;
mod path_ui;
mod patterns;
mod packs;
mod game_setlists;
mod ch_sprites;
mod ch_font;
mod unity_assets;
mod color_editor;
mod color_profile;
mod scores;
mod library_fretwork;
mod local_board;
mod local_scores;
mod replays;
mod sections;
mod game_time;

/// A scratch folder for tests (under `target`, not the system's shared temp folder).
#[cfg(test)]
pub fn test_dir() -> std::path::PathBuf {
    let d = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("test-scratch");
    let _ = std::fs::create_dir_all(&d);
    d
}
mod game_sources;
mod patches;
mod pack_index;
#[cfg(feature = "rhythmverse")]
mod mega;
mod variants;
mod vlist;
mod weak;

use api::{Chart, DecodedImage, DIFFICULTIES, DRUM_TYPES, INSTRUMENTS, strip_tags};
use iced::widget::{
    button, center, checkbox, column, container, image, pick_list, progress_bar, row, rule, scrollable, space, text,
    text_input, toggler,
};
use iced::{Alignment, Border, Color, Element, Font, Length, Subscription, Task, Theme};
use extras::{library_mark, other_version_mark, rv_tag};
use settings::Settings;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const SEARCH_ID: &str = "search";
const LIB_DETAILS_ID: &str = "library-details";
const BOLD: Font = Font { weight: iced::font::Weight::Bold, ..Font::DEFAULT };

/// TRUSS_LOG=<level> prints library log messages (e.g. the graphics backend's) to stderr.
struct StderrLog;
impl log::Log for StderrLog {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, r: &log::Record) {
        eprintln!("[{} {}] {}", r.level(), r.target(), r.args());
    }
    fn flush(&self) {}
}

fn main() -> iced::Result {
    // Windows wakes timers every 15.6 ms by default, so a 60 FPS preview (a tick every 16.7 ms)
    // only got one every 31 ms, about 32 FPS. Ask for 1 ms timers while Truss runs.
    // SAFETY: no pointers or handles; Windows drops the request when the process exits.
    #[cfg(windows)]
    unsafe {
        windows::Win32::Media::timeBeginPeriod(1);
    }
    if let Some(level) = std::env::var("TRUSS_LOG").ok().and_then(|l| l.parse::<log::LevelFilter>().ok()) {
        static LOGGER: StderrLog = StderrLog;
        if log::set_logger(&LOGGER).is_ok() {
            log::set_max_level(level);
        }
    }
    settings::migrate_old_data();
    // Pick the renderer before iced starts.
    let settings = Settings::load();
    // SAFETY: set_var races with any other thread reading the environment. None exist yet:
    // nothing above starts one (the first, art_cache::trim, is spawned below), and iced and its
    // async runtime haven't started.
    unsafe {
        // The async runtime otherwise starts one worker per CPU core; this app is network-bound
        // and only ever needs a handful.
        if std::env::var_os("TOKIO_WORKER_THREADS").is_none() {
            std::env::set_var("TOKIO_WORKER_THREADS", "4");
        }
        // DX12 starts faster and uses ~40% less memory than Vulkan/GL on Windows.
        #[cfg(windows)]
        if std::env::var_os("WGPU_BACKEND").is_none() {
            std::env::set_var("WGPU_BACKEND", "dx12");
        }
        // A transparent window needs DX12 to present through a composition visual.
        #[cfg(windows)]
        if active_backdrop(&settings) != backdrop::Backdrop::Off && std::env::var_os("WGPU_DX12_PRESENTATION_SYSTEM").is_none() {
            std::env::set_var("WGPU_DX12_PRESENTATION_SYSTEM", "Visual");
        }
    }
    let transparent = active_backdrop(&settings) != backdrop::Backdrop::Off;
    // Keep the album art cache under its size limit, without holding up start-up.
    std::thread::spawn(art_cache::trim);

    let (initial_size, initial_position) = initial_window();
    iced::application(App::boot, App::update, App::view)
        .title("Truss")
        .theme(App::theme)
        .style(App::app_style)
        .subscription(App::subscription)
        .window(iced::window::Settings {
            size: initial_size,
            // It can't be made smaller than it opens (which is smaller only on small screens).
            min_size: Some(min_window(initial_size)),
            position: initial_position,
            icon: app_icon(&theme_by_name(&settings.theme, &settings.custom_themes))
                .or_else(|| iced::window::icon::from_file_data(include_bytes!("../assets/truss-256.png"), None).ok()),
            transparent,
            // Truss draws its own title bar (title_bar.rs).
            decorations: false,
            // Truss closes it itself, once a playing preview is stopped (Message::TitleBar).
            exit_on_close_request: false,
            ..Default::default()
        })
        .antialiasing(false)
        .run()
}

/// The smallest the window can be made: 860x600, below which Library's columns get crushed
/// (every page was checked down to 700 wide). Smaller only if it opens smaller, on a small screen.
fn min_window(initial: iced::Size) -> iced::Size {
    iced::Size::new(initial.width.min(860.0), initial.height.min(600.0))
}

/// The window's first size and place: 1284x860, shrunk to fit the screen's usable area (not
/// under the taskbar) and centred in it.
fn initial_window() -> (iced::Size, iced::window::Position) {
    let want: iced::Size<f32> = iced::Size::new(1284.0, 860.0);
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::UI::HiDpi::GetDpiForSystem;
        use windows::Win32::UI::WindowsAndMessaging::{SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};
        let mut wa = RECT::default();
        // SAFETY: SPI_GETWORKAREA writes one RECT to the pointer given.
        let ok = unsafe {
            SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut wa as *mut RECT as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_ok()
        };
        if ok && wa.right > wa.left && wa.bottom > wa.top {
            // The work area is in this process's pixels: physical if it's DPI aware yet, else
            // already scaled to 96 DPI. Either way this gives logical units.
            let scale = (unsafe { GetDpiForSystem() }.max(96)) as f32 / 96.0;
            let (left, top) = (wa.left as f32 / scale, wa.top as f32 / scale);
            let (aw, ah) = ((wa.right - wa.left) as f32 / scale, (wa.bottom - wa.top) as f32 / scale);
            // Room for the title bar and borders, plus a small margin.
            const FRAME_W: f32 = 16.0;
            const FRAME_H: f32 = 40.0;
            const MARGIN: f32 = 16.0;
            let size = iced::Size::new(
                want.width.min(aw - FRAME_W - 2.0 * MARGIN).max(640.0),
                want.height.min(ah - FRAME_H - 2.0 * MARGIN).max(480.0),
            );
            let x = left + ((aw - size.width - FRAME_W) / 2.0).max(0.0);
            let y = top + ((ah - size.height - FRAME_H) / 2.0).max(0.0);
            return (size, iced::window::Position::Specific(iced::Point::new(x, y)));
        }
    }
    (want, iced::window::Position::Centered)
}

/// Where the GitHub update is at.
#[derive(Debug, Clone)]
enum UpdateState {
    Idle,
    Checking { manual: bool },
    UpToDate,
    Available(updater::Release),
    Installing(updater::Release, f32),
    /// Installed; takes effect on restart.
    Ready(String),
    Failed(String),
}

// ---------- Filter option wrappers for pick lists ----------

#[derive(Debug, Clone, PartialEq)]
struct Opt {
    key: Option<&'static str>,
    label: &'static str,
}
impl std::fmt::Display for Opt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label)
    }
}

fn instrument_opts() -> Vec<Opt> {
    std::iter::once(Opt { key: None, label: "Any Instrument" })
        .chain(INSTRUMENTS.iter().map(|(k, l)| Opt { key: Some(k), label: l }))
        .collect()
}
fn difficulty_opts() -> Vec<Opt> {
    std::iter::once(Opt { key: None, label: "Any Difficulty" })
        .chain(DIFFICULTIES.iter().map(|(k, l)| Opt { key: Some(k), label: l }))
        .collect()
}
fn drum_type_opts() -> Vec<Opt> {
    std::iter::once(Opt { key: None, label: "Any Drum Type" })
        .chain(DRUM_TYPES.iter().map(|(k, l)| Opt { key: Some(k), label: l }))
        .collect()
}
fn reviewed_opts() -> Vec<Opt> {
    vec![Opt { key: None, label: "Any Quality" }, Opt { key: Some("reviewed"), label: "Quality Reviewed" }]
}
fn find_opt(opts: &[Opt], key: Option<&str>) -> Opt {
    opts.iter().find(|o| o.key == key).cloned().unwrap_or_else(|| opts[0].clone())
}

// ---------- State ----------

enum Art {
    Loading,
    /// `full` (compressed JPEG) is kept only for the most recently loaded/selected charts.
    Ready { thumb: image::Handle, full: Option<image::Handle> },
    Failed,
}

/// How many full-size album covers stay in memory.
const FULL_ART_KEEP: usize = 24;
/// Thumbnails are kept for this many results on either side of what's on screen.
const ART_WINDOW: usize = 150;
/// Album art downloads at once; the rest wait in `art_queue`, nearest the view first.
const ART_PARALLEL: usize = 8;
/// Covers read from the disk cache per worker task.
const ART_CACHE_CHUNK: usize = 12;

/// Downloads that run at the same time; the rest wait in the queue.
const MAX_ACTIVE_DOWNLOADS: usize = 2;

#[derive(Debug, Clone)]
enum DlStatus {
    Queued,
    Active { status: String, done: u64, total: Option<u64> },
    Done(PathBuf),
    Failed(String),
}

/// The grouped download notices in the corner.
#[derive(Default)]
struct Notices {
    /// Charts downloaded since the "done" notice appeared, and the last one.
    done: usize,
    last_title: String,
    last_path: Option<PathBuf>,
    done_at: Option<std::time::Instant>,
    /// Downloads that failed since the "failed" notice appeared.
    failed: usize,
}

/// How often to look for newly uploaded charts while Truss is open.
const NEW_CHARTS_SECS: u64 = 3 * 60;

/// How long the "done" notice stays after the last download of a batch finishes.
const NOTICE_SECS: u64 = 6;

struct DownloadEntry {
    id: u64,
    md5: String,
    chart: Arc<Chart>,
    /// Old copies to replace once this download succeeds (a redownload).
    replace: Vec<PathBuf>,
    /// A chart pack (Packs page) instead of a chart.
    pack: Option<packs::Job>,
    /// The folder the chart goes into instead of the library folder (a game setlist's).
    into: Option<PathBuf>,
    title: String,
    status: DlStatus,
    handle: Option<iced::task::Handle>,
}

/// An instrument in the difficulty graph's picker.
#[derive(Debug, Clone, PartialEq)]
struct GraphInst(String);

impl std::fmt::Display for GraphInst {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&leaderboard::instrument_label(&self.0))
    }
}

/// What shows under an open library chart's graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibTab {
    Leaderboard,
    Local,
    Missed,
    Patterns,
}

/// A library chart opened on the Library page (`chart` once its song.ini is read).
struct LibDetails {
    local: Arc<library::LocalChart>,
    path: PathBuf,
    /// Its `chart_hash`, and the song's length (ms; 0 when unknown).
    hash: Option<String>,
    length: u64,
    chart: Option<Arc<Chart>>,
    art: Option<image::Handle>,
    /// How much of its Expert guitar notes each named pattern takes up (`patterns::Pattern::ALL`
    /// order), once read; none if it has no such track.
    patterns: Option<patterns::Shares>,
    /// MD5 of its notes file, in capitals (how the game's results name it), once read.
    notes_md5: Option<String>,
    /// Where its sections start.
    starts: sections::Starts,
}

/// A rescan asked of Clone Hero through FST (see `fst`).
struct FstRescan {
    state: fst::Rescan,
    asked: std::time::Instant,
    since: std::time::SystemTime,
    status: Option<PathBuf>,
    /// When it finished (Browse's button says "Rescanned ✓" for a moment after).
    ended: Option<std::time::Instant>,
}

/// How long after a Delete button is armed its confirming click counts: a quicker one is the
/// rest of a double-click, not a decision.
const CONFIRM_GAP: std::time::Duration = std::time::Duration::from_millis(750);

/// How long Browse's button says "Rescanned ✓" before it's "Rescan" again.
const RESCANNED_SHOWN: std::time::Duration = std::time::Duration::from_secs(3);

impl FstRescan {
    /// Finished well within the last few seconds.
    fn just_done(&self) -> bool {
        matches!(self.state, fst::Rescan::Done(_)) && self.ended.is_some_and(|t| t.elapsed() < RESCANNED_SHOWN)
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Screen {
    Browse,
    Packs,
    Library,
    Tools,
    /// Player stats (kept with the Tools page's state, shown as a tab of their own).
    Stats,
    /// Watched scores: your place on the leaderboards you picked.
    Watched,
    Settings,
}

struct App {
    settings: Settings,
    screen: Screen,
    /// The folder setup screen is showing (first run, or something new to set).
    setup_open: bool,
    /// ...for someone using Truss for the first time (nothing on it is "new" to them).
    setup_first_run: bool,
    theme: Theme,
    /// The window transparency in effect (chosen at start; Settings changes apply on restart).
    backdrop: backdrop::Backdrop,
    title_bar: title_bar::TitleBar,

    query: String,
    instrument: Opt,
    difficulty: Opt,
    instrument_opts: Vec<Opt>,
    difficulty_opts: Vec<Opt>,
    sort: Option<api::Sort>,

    advanced_open: bool,
    advanced: advanced::AdvancedForm,
    /// Filters of the advanced search currently shown (used for paging). `None` = quick search.
    active_advanced: Option<Arc<api::AdvancedFilters>>,

    /// One entry per song (the version currently chosen for it).
    results: Vec<Arc<Chart>>,
    /// Every version of each song, newest first, by `Chart::group_key`.
    versions: HashMap<i64, Vec<Arc<Chart>>>,
    found: u64,
    page: u32,
    loading: bool,
    error: Option<String>,
    /// Incremented on every new search so stale responses and debounces are ignored.
    generation: u64,
    selected: Option<usize>,
    /// Results ticked with Ctrl/Shift-click for a batch download.
    checked: BTreeSet<usize>,
    /// Where the last click was, for Shift-click ranges.
    anchor: Option<usize>,
    modifiers: iced::keyboard::Modifiers,
    /// Window size, for fitting the layout to small windows.
    win: iced::Size,
    /// Bumped when row contents change without the list length changing (lazy list key).
    list_rev: u64,
    drum_type: Opt,
    drums_reviewed: Opt,
    drum_type_opts: Vec<Opt>,
    reviewed_opts: Vec<Opt>,
    show_issues: bool,
    show_versions: bool,
    /// The changelog under Settings > Updates is open.
    show_changelog: bool,
    /// The Fretwork tier filter of Advanced search and its rating queue.
    fw: fretwork_filter::FwSearch,
    /// Leaderboards fetched this session, by track.
    boards: HashMap<leaderboard::Which, Result<leaderboard::Board, String>>,
    /// The leaderboard score whose card is open.
    score_card: Option<leaderboard_ui::ScoreCard>,
    /// The optimal scores worked out so far.
    optimal_scores: HashMap<optimal::Key, i64>,
    /// The leaderboard last picked (instrument, difficulty), kept as you move between charts.
    board_pick: Option<(String, String)>,
    /// Leaderboard hashes Truss worked out from charts' notes, by chart md5.
    hashes: HashMap<String, leaderboard::Hashes>,

    /// Charts already in the library folders (see `library::Library`).
    library: HashMap<String, Vec<library::LibPath>>,
    /// The same by chart file hash (Encore's `chartHash`).
    library_hashes: HashMap<String, Vec<library::LibPath>>,
    /// Songs in the library, for spotting other versions (see `library::Library::songs`).
    library_songs: HashMap<String, Vec<(Box<str>, library::LibPath)>>,
    /// Track hashes of library charts, read when a search result might be the same notes with
    /// different metadata (see `same_notes_copies`).
    local_tracks: std::sync::Mutex<HashMap<PathBuf, Vec<String>>>,
    library_charts: usize,
    /// Chart (md5) whose Delete button was clicked once and is waiting for the confirming click.
    confirm_delete: Option<String>,
    delete_error: Option<String>,
    library_scanning: bool,
    /// Charts added to (path) or removed from (paths) the library while a scan was running.
    /// The scan may have missed them, so they're applied again to its result.
    library_changes: Vec<(String, Option<PathBuf>, Vec<PathBuf>)>,
    /// Charts found so far by the running library scan, and how many the last scan found.
    library_scan_found: usize,
    library_scan_expected: Option<usize>,
    library_scan_handle: Option<iced::task::Handle>,
    /// The next library scan opens every chart folder (Rescan), not only changed ones.
    scan_full: bool,
    /// The library chart whose details are open on the Library page.
    lib_details: Option<LibDetails>,
    /// A pattern to show in a library chart, once its details are read.
    lib_pattern: Option<(PathBuf, patterns::Pattern)>,
    lib_tab: LibTab,
    /// The open library chart's "more" menu is open.
    lib_more: bool,
    /// The instrument picked for the Library details' difficulty graph.
    lib_graph_inst: Option<String>,
    /// The open Library chart's Delete was clicked once (its path): the next click deletes it.
    lib_confirm_delete: Option<PathBuf>,
    /// Counts Delete buttons armed, so the 5-second disarm only undoes the latest one.
    delete_armed: u64,
    /// Files are being dragged over the window.
    drop_hover: bool,
    /// Dropped files still being installed.
    drops_running: usize,
    /// How the last dropped file went: worked, and what to say.
    drop_notice: Option<(bool, String)>,
    /// When the latest one was armed: a confirming click sooner than `CONFIRM_GAP` after (the
    /// rest of a double-click) is ignored.
    armed_at: Option<std::time::Instant>,
    /// Every chart in the library folders (Library page and tools).
    catalog: Vec<Arc<library::LocalChart>>,
    /// Goes up each time the catalog is replaced (so pages know to work it out again).
    catalog_rev: u64,
    /// Which local charts have lyrics; filled in the first time Library/Tools is opened.
    lyrics_map: HashMap<PathBuf, bool>,
    lyrics_scanning: bool,
    /// Your Clone Hero scores (the kept copy until fresh ones arrive), and when they were
    /// last asked for.
    my_scores: Option<Arc<scores::Scores>>,
    /// The scores Clone Hero keeps on this computer, what they were read from (the catalog's
    /// `catalog_rev` and the files), and whether they're being read now.
    local_scores: Option<Arc<local_scores::LocalScores>>,
    local_scores_for: Option<(u64, local_scores::Stamp)>,
    local_scores_busy: bool,
    /// Your plays kept section by section, and how the open chart's are shown.
    section_plays: Arc<sections::Plays>,
    /// The part picked under Local scores.
    local_part: Option<local_board::Part>,
    /// Your submitted runs, by account and song name.
    my_runs: HashMap<(u64, String), local_board::Runs>,
    sections_view: sections::View,
    scores_asked: Option<std::time::Instant>,
    /// Fretwork tiers of the library's charts, the catalog they're for (its `catalog_rev`), and
    /// how far rating them is.
    library_tiers: Option<Arc<library_fretwork::Tiers>>,
    library_patterns: Option<Arc<library_fretwork::Patterns>>,
    tiers_for: u64,
    /// The chart being read for "More like this" (its md5).
    like_reading: Option<String>,
    tiers_progress: Option<(usize, usize)>,
    /// Accounts in Clone Hero's current logs, and how often each comes up (most first).
    log_accounts: Vec<(u64, usize)>,
    scores_error: Option<String>,
    /// Downloads/deletes happened since the last scan.
    catalog_stale: bool,
    library_error: Option<String>,
    /// What the last library clean-up did (shown on the Library page).
    library_notice: Option<String>,
    /// A library clean-up (duplicate search, video removal) is running.
    library_busy: bool,
    /// Clone Hero is running with the FST mod, so it can be asked to rescan (checked every
    /// couple of seconds while the Library page is open).
    fst_detected: bool,
    /// The last rescan asked of Clone Hero: where it is, when it was asked (for the timeout),
    /// the time FST's answer must be newer than, and where that answer is written.
    fst_rescan: Option<FstRescan>,
    /// FST's releases, once checked (Settings > Directories), and the version picked from them.
    fst_releases: Option<Result<Vec<fst::Release>, String>>,
    fst_pick: Option<String>,
    /// The build of the Clone Hero Truss found (read with what's in its folder).
    fst_game: Option<String>,
    /// What's in Clone Hero's folder (read when Settings opens and after installing).
    fst_installed: Option<fst::Installed>,
    /// Installing or updating FST, and how the last try went.
    fst_installing: bool,
    fst_install_result: Option<Result<String, String>>,
    /// Remove FST was clicked once: the next click removes it.
    fst_confirm_remove: bool,
    /// A download in the current batch worked (for "Rescan Clone Hero after downloads").
    batch_added: bool,
    /// Loose charts found to be in a pack too, waiting for the user to decide.
    merge_offer: Option<MergeOffer>,
    /// Folders of packs just downloaded, checked for loose duplicates once the library is read.
    pack_dup_check: Vec<PathBuf>,
    library_page: library_ui::Page,
    tools_page: tools_ui::Page,
    weak_page: weak::Page,
    /// The game's replays are being read.
    replays_reading: bool,
    watch_page: players::watch::WatchPage,
    /// The Encore chart matching the watched score shown (by its key), once looked for: for its
    /// album art and details.
    watch_chart: Option<(String, Option<Arc<Chart>>)>,
    /// Your library's copy of the same song (by key), with its cover: for songs Encore doesn't
    /// have (or has no cover for).
    watch_local: Option<(String, Arc<Chart>, Option<image::Handle>)>,
    /// Lookups for the shown score still under way (Encore, your library), so the art's square
    /// stays reserved rather than the pane jumping when a cover arrives.
    watch_pending: (bool, bool),
    packs_page: packs::Page,
    /// Search generation whose old results were already cleared (results are replaced by the
    /// first page to arrive from any source).
    cleared_generation: u64,
    /// Encore songs listed so far in this search (to know whether Encore has more pages).
    encore_seen: u64,
    #[cfg(feature = "rhythmverse")]
    rv: rv_ui::RvState,

    art: HashMap<String, Art>,
    full_art_lru: std::collections::VecDeque<String>,
    /// Album art waiting to be fetched, nearest the visible rows first.
    art_queue: std::collections::VecDeque<String>,
    /// Album art being fetched now.
    art_inflight: HashSet<String>,
    icon_list: Option<Arc<Vec<icons::IconEntry>>>,
    /// Icon images by content hash; `None` while loading or if unavailable.
    icons: HashMap<String, Option<image::Handle>>,
    icon_version: u64,
    /// Approximate index of the result currently on screen (drives the thumbnail window).
    art_center: usize,
    /// Bumped whenever album art finishes loading (part of the results list's lazy key).
    art_version: u64,
    downloads: Vec<DownloadEntry>,
    next_dl_id: u64,
    show_downloads: bool,
    /// Download notices (finished / failed), grouped so a batch shows one of each.
    notices: Notices,

    preview: Option<preview_panel::Panel>,
    update: UpdateState,
    ui: variants::UiVariant,
}

#[derive(Debug, Clone)]
enum Message {
    QueryChanged(String),
    /// The × in the search box: empty it and keep typing there.
    ClearSearch,
    Debounced(u64),
    /// An Advanced search filter changed a moment ago (this generation): search again.
    AdvancedDebounced(u64),
    SubmitSearch,
    /// Clicked an artist, charter, genre… in the details: search for it.
    SearchFor(String),
    InstrumentPicked(Opt),
    DifficultyPicked(Opt),
    DrumTypePicked(Opt),
    DrumsReviewedPicked(Opt),
    ModifiersChanged(iced::keyboard::Modifiers),
    WindowResized(iced::Size),
    TitleBar(title_bar::Msg),
    PickVersion(usize, usize),
    ToggleIssues,
    ToggleLeaderboard,
    /// (instrument, difficulty)
    PickLeaderboard(String, String),
    LeaderboardLoaded(leaderboard::Which, Result<leaderboard::Board, String>),
    /// Leave sped up runs out of every leaderboard, or don't.
    HideSpedUp(bool),
    /// Loop a note pattern of the open chart in its preview (or stop looping it).
    ShowPattern(patterns::Pattern),
    /// Read this chart (md5) to work out its leaderboard hashes.
    FindScores(String),
    /// A leaderboard score was clicked: show its card. Then its picture (with its score id).
    OpenScore(Box<open_chl_api::Score>),
    OptimalFound(optimal::Key, Option<i64>),
    /// The chart of the card's score (its number) was looked for.
    ScoreChart(u64, leaderboard_ui::FoundChart),
    /// The card's score's place on its leaderboard (None: not there, or not known).
    ScorePlace(u64, Option<u32>),
    /// The card's picture, and which drawing of it this is.
    ScoreDrawn(u64, u32, Option<Arc<players::score_card::Picture>>),
    SaveScore,
    CopyScore,
    /// What copying or saving a card did (its score id; None: not saved after all).
    ScoreNote(u64, Option<Result<String, String>>),
    CloseScore,
    HashesFound(String, Result<trackhash::Computed, String>),
    /// A search result read for the Fretwork or no FC filter (md5, reading).
    FwRated(String, Result<trackhash::Computed, String>),
    /// What earlier sessions read for the Fretwork filters, loaded in the background.
    FwCacheLoaded(Arc<fretwork_filter::FwCache>),
    /// Whether anyone has full-comboed a chart (its key in the no FC filter's answers).
    FcChecked(String, Result<bool, String>),
    ToggleVersions,
    ToggleChangelog,
    DownloadChecked,
    ClearChecked,
    /// A result's tick box was clicked.
    ToggleChecked(usize),
    CheckUpdates,
    UpdateChecked(Result<Option<updater::Release>, String>),
    /// Clone Hero's font faces, read from the install (to show player names in).
    ChFont(Vec<Vec<u8>>),
    /// One of them was handed to iced.
    ChFontLoaded(Result<(), iced::font::Error>),
    InstallUpdate,
    UpdateEvent(updater::InstallEvent),
    RestartForUpdate,
    ToggleCheckUpdates(bool),
    /// The difficulty rows show Fretwork's tiers (true) or the charter's.
    FretworkTiers(bool),
    ToggleFretwork(bool),
    ToggleTextColors(bool),
    BackdropPicked(backdrop::Backdrop),
    /// Dragging the see-through slider (applies live; saved on release).
    GlassTransparency(f32),
    SaveSettings,
    /// The tick box in the list header: tick every result, or none.
    CheckAll(bool),
    RetryDownload(u64),
    Redownload(usize),
    DeleteChart(usize),
    Deleted(String, Vec<PathBuf>, Result<(), String>),
    CopyText(String),
    OpenUrl(String),
    LibraryScan(library::ScanEvent),
    /// A library chart's details were read (its folder, the chart, its album art).
    LibraryDetails(PathBuf, Arc<Chart>, Option<image::Handle>, (Option<patterns::Shares>, sections::Starts), Option<String>),
    SectionPlays(Arc<sections::Plays>),
    /// The replays were read; the plays kept, when some were new.
    ReplaysRead(Option<Arc<sections::Plays>>),
    Weak(weak::Msg),
    LibraryTab(LibTab),
    LocalPart(local_board::Part),
    RunsLoaded((u64, String), Result<Arc<Vec<open_chl_api::Score>>, String>),
    LibraryMore,
    Sections(sections::Msg),
    /// Preview the library chart whose details are open.
    OpenLocalPreview,
    /// Find the open Library chart's Star Power path (Tools > Pathing).
    LibraryPath,
    /// The open Library chart's Delete button (once to arm, again to send it to the Recycle Bin).
    DeleteLibraryChart,
    /// Five seconds after a Delete button was armed (which one): back to Delete if not confirmed.
    DisarmDelete(u64),
    /// The instrument shown in the Library details' difficulty graph.
    LibraryGraphInstrument(String),
    #[cfg(feature = "rhythmverse")]
    RvDone { generation: u64, append: bool, result: Result<Arc<rhythmverse::RvPage>, String> },
    #[cfg(feature = "rhythmverse")]
    RvSync(rv_catalog::SyncEvent),
    #[cfg(feature = "rhythmverse")]
    RvSyncNow,
    #[cfg(feature = "rhythmverse")]
    RvRebuild,
    #[cfg(feature = "rhythmverse")]
    ToggleEncore(bool),
    #[cfg(feature = "rhythmverse")]
    ToggleRhythmVerse(bool),
    LibraryPage(library_ui::Msg),
    ToolsPage(tools_ui::Msg),
    Watch(players::watch::Msg),
    /// Encore's chart for a watched score (its key), if one matched.
    WatchChart(String, Option<Arc<Chart>>),
    /// Your library's copy of a watched song (its key): details and cover.
    WatchLocal(String, Option<(Arc<Chart>, Option<image::Handle>)>),
    PacksPage(packs::Msg),
    LyricsScanned(HashMap<PathBuf, bool>),
    LibraryRating(library_fretwork::Event),
    /// An account's scores arrived (or couldn't be fetched).
    ScoresFetched(u64, Result<Arc<scores::Scores>, String>),
    /// The local scores read for this `catalog_rev` (None: nothing changed).
    LocalScores(u64, Option<(local_scores::Stamp, Arc<local_scores::LocalScores>)>),
    /// An account's name was looked up.
    AccountName(u64, Result<String, String>),
    /// The account whose scores Library shows was picked.
    PickAccount(AccountChoice),
    LibraryDeleted(Result<(), String>),
    /// Loose copies of pack charts were found (`Some`: the pack just downloaded).
    PackDuplicates(Vec<library_tools::Duplicate>, Option<String>),
    /// A game setlist's charts, looked up for installing into this folder (and how many Chorus
    /// no longer has).
    GameCharts(PathBuf, Result<(Vec<Arc<Chart>>, usize), String>),
    /// A game setlist patch was applied or reverted: (its link, what happened).
    PatchDone(String, Result<String, String>),
    MergeToggle(usize),
    MergeConfirm,
    MergeCancel,
    VideosRemoved(Result<usize, String>),
    RescanLibrary,
    AddLibraryFolder,
    PickPackFolder,
    SetupUseSongs(PathBuf),
    SetupDone,
    PickIssueFolder(bool),
    IssueFolderPicked(bool, Option<PathBuf>),
    PackFolderPicked(Option<PathBuf>),
    ClearPackFolder,
    LibraryFolderAdded(Option<PathBuf>),
    RemoveLibraryFolder(usize),
    MakeDefaultLibrary(usize),
    SortBy(api::SortKey),
    ToggleAdvanced,
    /// Search again (and ask RhythmVerse for new uploads), for charts uploaded since.
    RefreshResults,
    MoreLikeThis(Arc<Chart>),
    /// The chart "More like this" was pressed on was read.
    LikeRead(Arc<Chart>, Result<trackhash::Computed, String>),
    EndLike,
    Advanced(advanced::Msg),
    SearchDone { generation: u64, append: bool, result: Result<api::SearchResponse, String> },
    /// Every few minutes: look for charts uploaded since the list loaded.
    CheckNewCharts,
    /// The first page of Encore results again, to compare with what's shown.
    NewChartsChecked(Result<api::SearchResponse, String>),
    Scrolled(scrollable::Viewport),
    Select(usize),
    ArtLoaded(String, Result<(DecodedImage, bytes::Bytes), String>),
    /// Covers looked up in the disk cache; misses go on to download.
    ArtCached(Vec<(String, art_cache::Cached)>),
    IconList(Result<Arc<Vec<icons::IconEntry>>, String>),
    IconLoaded(String, Result<bytes::Bytes, String>),

    Download(usize),
    DlProgress(u64, download::Progress),
    CancelDownload(u64),
    ClearFinished,
    ToggleDownloads,
    /// Retries every failed download.
    RetryAllFailed,
    /// Closes a notice: true the "failed" one, false the "done" one.
    DismissNotice(bool),
    /// Files are being dragged over the window (or have left it): show "Drop to install".
    FileHovered,
    FilesHoveredLeft,
    /// A chart archive, .sng or chart folder dropped on the window: install it.
    FileDropped(PathBuf),
    /// How installing a dropped file went: its name, and the charts' new paths.
    DropInstalled(String, Result<drop_install::Installed, String>),
    DismissDropNotice,
    /// Once a second while a notice shows, to let it time out.
    NoticeTick,
    ToggleDownloadNotices(bool),
    ToggleRescanAfterDownloads(bool),
    ToggleFstConnect(bool),
    /// Every couple of seconds on the Browse and Library pages: is Clone Hero running with FST?
    FstCheck,
    /// Every quarter second while a rescan asked of Clone Hero is under way.
    FstPoll,
    /// Browse's Rescan button (in My level's place while Clone Hero runs with FST).
    RescanCloneHero,
    /// FST's releases on GitHub (checked when Settings opens).
    FstReleases(Result<Vec<fst::Release>, String>),
    /// Settings > Directories: an FST version picked in its list.
    FstPick(FstChoice),
    /// Settings > Directories: install the picked FST version in Clone Hero's folder.
    InstallFst,
    /// "Update FST" in the top bar.
    UpdateFst,
    /// Settings > Directories: remove FST (once to arm, again to remove).
    RemoveFst,
    FstInstalled(Result<String, String>),
    OpenPreview(usize),
    Preview(preview_panel::Msg),
    OpenPath(PathBuf),

    ShowScreen(Screen),
    FolderTemplateChanged(String),
    ToggleSng(bool),
    ToggleVideos(bool),
    ThemePicked(ThemeChoice),
    /// The taskbar pin's icon was updated (or not); nothing to do.
    PinIconDone,
    LayoutPicked(variants::UiVariant),
    FpsPicked(FpsChoice),
    PreviewNoteSpeed(f32),
    PreviewHighwayLength(f32),
    PreviewSpeedFromProfile,
    PreviewProfilePicked(ProfileChoice),
    PickChFolder,
    ChFolderPicked(Option<PathBuf>),
    ChFolderAuto,
    /// Testing: scroll the results down a step (TRUSS_AUTOSCROLL).
    AutoScroll,
    Saved(Result<(), String>),
}

/// Chart preview frame-rate option (0 = match display).
#[derive(Debug, Clone, Copy, PartialEq)]
struct FpsChoice(u32);

/// An FST version in Settings' list: "v2.0.0 · for Clone Hero 1.1.0.6169".
#[derive(Debug, Clone, PartialEq)]
struct FstChoice {
    version: String,
    label: String,
}

impl std::fmt::Display for FstChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// A Clone Hero account in the Settings list: its name, else its number.
#[derive(Debug, Clone, PartialEq)]
struct AccountChoice {
    id: u64,
    name: String,
}

impl std::fmt::Display for AccountChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.name.is_empty() { write!(f, "Account #{}", self.id) } else { f.write_str(&self.name) }
    }
}

/// The account whose scores Library shows: the one chosen in Settings, else the one most in
/// Clone Hero's current logs, else the first remembered.
fn score_account(settings: &settings::Settings, log: &[(u64, usize)]) -> Option<u64> {
    let known = |id: u64| settings.ch_accounts.iter().any(|a| a.0 == id);
    settings
        .ch_account
        .filter(|&id| known(id))
        .or_else(|| log.first().map(|a| a.0))
        .or_else(|| settings.ch_accounts.first().map(|a| a.0))
}

/// Bumped when the setup screen gets a new folder, so everyone sees it once more (with what's
/// new marked). 1: the Clone Hero folder.
const SETUP_VERSION: u32 = 1;

/// The Browse results list (scrolled by testing's TRUSS_AUTOSCROLL).
const RESULTS_LIST: &str = "results";

/// Results built in full either side of the one on screen (see `built_rows`).
const BUILT_ROWS: usize = 80;
/// Heights of a results row in the list (and hero) and compact layouts.
const LIST_ROW_H: f32 = 50.0;
pub(crate) const COMPACT_ROW_H: f32 = 28.0;

/// Clone Hero's songs folder in its usual places (in the install found, or Documents).
fn found_songs_folder() -> Option<PathBuf> {
    let mut tries = Vec::new();
    if let Some(i) = ch_sprites::find_install() {
        tries.push(i.join("PlayerData").join("Songs"));
        tries.push(i.join("Songs"));
    }
    if let Some(d) = directories::UserDirs::new().and_then(|u| u.document_dir().map(|d| d.to_path_buf())) {
        tries.push(d.join("Clone Hero").join("PlayerData").join("Songs"));
        tries.push(d.join("Clone Hero").join("Songs"));
    }
    tries.into_iter().find(|p| p.is_dir())
}

/// A colour profile for the chart preview: (name; none: the player's own, label).
#[derive(Debug, Clone)]
struct ProfileChoice(Option<String>, String);
impl PartialEq for ProfileChoice {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}
impl std::fmt::Display for ProfileChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

/// Hands the chart preview's settings to what draws it.
fn apply_preview_settings(s: &Settings) {
    ch_sprites::set_install(s.ch_folder.clone());
    ch_sprites::set_song_folders(s.all_library_folders());
    ch_sprites::set_preview_look(ch_sprites::PreviewLook {
        profile: s.preview_color_profile.clone(),
        note_speed: s.preview_note_speed,
        highway_length: s.preview_highway_length,
    });
}
impl FpsChoice {
    const ALL: [FpsChoice; 3] = [FpsChoice(60), FpsChoice(120), FpsChoice(0)];
}
impl App {
    /// Note speed and highway length for previews drawn in Clone Hero's layout, stepped and
    /// limited as the game's own settings are. Until changed they follow the player's profile.
    fn chart_preview_section(&self) -> Element<'static, Message> {
        let s = &self.settings;
        let player = ch_sprites::player_color_profile();
        let mut choices = vec![ProfileChoice(None, format!("Your Clone Hero profile's ({})", player.as_deref().unwrap_or("DefaultColors")))];
        if let Some(dir) = color_profile::folder() {
            choices.extend(color_profile::list(&dir).into_iter().map(|n| ProfileChoice(Some(n.clone()), n)));
        }
        let current = choices.iter().find(|c| c.0 == s.preview_color_profile).cloned().or_else(|| s.preview_color_profile.clone().map(|n| ProfileChoice(Some(n.clone()), n)));
        let colors = row![text("Note colors").size(13).width(110), pick_list(choices, current, Message::PreviewProfilePicked)].spacing(10).align_y(Alignment::Center);
        let fps = row![
            text("Frame rate").size(13).width(110),
            pick_list(FpsChoice::ALL, Some(FpsChoice(s.preview_fps)), Message::FpsPicked),
            text("Higher frame rates are smoother but use more CPU.").size(12),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let note = text("Guitar and drums are drawn as Clone Hero draws them, with its own pictures, when it's found. They're read from the game once and kept.").size(12);
        column![note, colors, fps, self.preview_speed_settings()].spacing(10).into()
    }

    fn preview_speed_settings(&self) -> Element<'static, Message> {
        let profile = || ch_sprites::find_install().map(|i| ch_sprites::profile_settings(&i)).unwrap_or((None, None));
        let s = &self.settings;
        let (ps, pl) = if s.preview_note_speed.is_none() || s.preview_highway_length.is_none() { profile() } else { (None, None) };
        let speed = s.preview_note_speed.or(ps).unwrap_or(preview::NOTE_SPEED_DEFAULT);
        let length = s.preview_highway_length.or(pl).unwrap_or(preview::HIGHWAY_LENGTH_DEFAULT);
        let stepper = |label: &'static str, value: String, v: f32, (lo, hi, step): (f32, f32, f32), on: fn(f32) -> Message| {
            let b = |t: &'static str, to: f32, ok: bool| {
                let b = button(text(t).size(13)).padding([2, 10]).style(style::quiet_button(false));
                if ok { b.on_press(on(to)) } else { b }
            };
            row![
                text(label).size(13).width(110),
                b("−", v - step, v > lo),
                text(value).size(13).width(Length::Fixed(52.0)).align_x(Alignment::Center),
                b("+", v + step, v < hi),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
        };
        let from_profile = s.preview_note_speed.is_none() && s.preview_highway_length.is_none();
        column![
            row![
                stepper("Note speed", format!("{speed}"), speed, preview::NOTE_SPEED_RANGE, Message::PreviewNoteSpeed),
                stepper("Highway length", format!("{length}%"), length, preview::HIGHWAY_LENGTH_RANGE, Message::PreviewHighwayLength),
            ]
            .spacing(24)
            .align_y(Alignment::Center),
            if from_profile {
                Element::from(space())
            } else {
                button(text("Use my Clone Hero profile's").size(12)).padding([2, 10]).style(style::quiet_button(false)).on_press(Message::PreviewSpeedFromProfile).into()
            },
        ]
        .spacing(6)
        .into()
    }
}

impl std::fmt::Display for FpsChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            0 => f.write_str("Match display (smoothest)"),
            n => write!(f, "{n} FPS"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct ThemeChoice(Theme);
impl std::fmt::Display for ThemeChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// The built-in themes, then the ones made in Tools > Themes.
fn all_themes(custom: &[theme_maker::CustomTheme]) -> Vec<ThemeChoice> {
    themes::all().into_iter().chain(custom.iter().map(|t| t.theme())).map(ThemeChoice).collect()
}

/// The transparency to use this session.
fn active_backdrop(s: &Settings) -> backdrop::Backdrop {
    match theme_transparency(s) {
        Some(t) if t > 0.0 => backdrop::Backdrop::Frosted,
        Some(_) => backdrop::Backdrop::Off,
        None => backdrop::Backdrop::from_key(&s.window_backdrop),
    }
}

/// The transparency the current theme sets (made in Tools > Themes): 0 for solid, otherwise
/// the frosted glass see-through amount. None when it leaves it to Settings.
fn theme_transparency(s: &Settings) -> Option<f32> {
    s.custom_themes.iter().find(|t| t.name == s.theme).and_then(|t| t.transparency)
}

/// Points this exe's taskbar pins at the theme's icon embedded in truss.exe (see build.rs), or
/// back at the main icon for the first (Rust) theme.
fn pin_icon_task(theme: &Theme) -> Task<Message> {
    let name = theme.to_string();
    // Made-in-Truss themes have no icon in the exe, so their pins get the main icon.
    let i = themes::all().iter().position(|t| t.to_string() == name).unwrap_or(0);
    let id = (i > 0).then(|| themes::ICON_ID_BASE + i as u16);
    Task::perform(async move { tokio::task::spawn_blocking(move || taskbar_icon::apply(id)).await }, |_| {
        Message::PinIconDone
    })
}

/// The window icon in a theme's colours (see icon_paint.rs).
fn app_icon(theme: &Theme) -> Option<iced::window::Icon> {
    let (rgba, w, h) = app_icon_rgba(theme)?;
    iced::window::icon::from_rgba(rgba, w, h).ok()
}

fn app_icon_rgba(theme: &Theme) -> Option<(Vec<u8>, u32, u32)> {
    let (accent, bg) = themes::icon_colors(theme);
    icon_paint::recolor(accent, bg)
}

fn theme_by_name(name: &str, custom: &[theme_maker::CustomTheme]) -> Theme {
    all_themes(custom).into_iter().map(|t| t.0).find(|t| t.to_string() == name).unwrap_or_else(themes::rust_theme)
}

impl App {
    fn boot() -> (Self, Task<Message>) {
        let settings = Settings::load();
        apply_preview_settings(&settings);
        rich::set_enabled(settings.text_colors);
        let instrument_opts = instrument_opts();
        let difficulty_opts = difficulty_opts();
        let drum_type_opts = drum_type_opts();
        let reviewed_opts = reviewed_opts();
        let mut app = App {
            drum_type: find_opt(&drum_type_opts, settings.drum_type.as_deref()),
            drums_reviewed: reviewed_opts[settings.drums_reviewed as usize].clone(),
            drum_type_opts,
            reviewed_opts,
            versions: HashMap::new(),
            checked: BTreeSet::new(),
            anchor: None,
            modifiers: Default::default(),
            win: iced::Size::new(1284.0, 860.0),
            list_rev: 0,
            show_issues: false,
            show_versions: false,
            show_changelog: false,
            fw: Default::default(),
            boards: HashMap::new(),
            score_card: None,
            optimal_scores: HashMap::new(),
            board_pick: None,
            hashes: HashMap::new(),
            library: HashMap::new(),
            library_hashes: HashMap::new(),
            library_songs: HashMap::new(),
            local_tracks: Default::default(),
            confirm_delete: None,
            delete_error: None,
            library_charts: 0,
            library_scanning: false,
            library_changes: Vec::new(),
            library_scan_found: 0,
            library_scan_expected: None,
            library_scan_handle: None,
            scan_full: false,
            lib_tab: if settings.show_leaderboard { LibTab::Leaderboard } else { LibTab::Missed },
            lib_more: false,
            lib_details: None,
            lib_pattern: None,
            lib_graph_inst: None,
            lib_confirm_delete: None,
            delete_armed: 0,
            drop_hover: false,
            drops_running: 0,
            drop_notice: None,
            armed_at: None,
            catalog: Vec::new(),
            catalog_rev: 0,
            lyrics_map: HashMap::new(),
            lyrics_scanning: false,
            my_scores: score_account(&settings, &scores::log_accounts()).and_then(scores::kept).map(Arc::new),
            scores_asked: None,
            log_accounts: Vec::new(),
            library_tiers: None,
            library_patterns: None,
            tiers_for: 0,
            like_reading: None,
            tiers_progress: None,
            scores_error: None,
            local_scores: None,
            local_scores_for: None,
            local_scores_busy: false,
            section_plays: Arc::default(),
            local_part: None,
            my_runs: HashMap::new(),
            sections_view: Default::default(),
            catalog_stale: false,
            library_error: None,
            library_notice: None,
            library_busy: false,
            fst_detected: false,
            fst_rescan: None,
            fst_releases: None,
            fst_pick: None,
            fst_game: None,
            fst_installed: None,
            fst_installing: false,
            fst_install_result: None,
            fst_confirm_remove: false,
            batch_added: false,
            merge_offer: None,
            pack_dup_check: Vec::new(),
            library_page: library_ui::Page::with_sort(&settings.library_sort),
            tools_page: Default::default(),
            weak_page: Default::default(),
            replays_reading: false,
            watch_page: Default::default(),
            watch_chart: None,
            watch_local: None,
            watch_pending: (false, false),
            packs_page: Default::default(),
            cleared_generation: 0,
            encore_seen: 0,
            #[cfg(feature = "rhythmverse")]
            rv: Default::default(),
            theme: theme_by_name(&settings.theme, &settings.custom_themes),
            backdrop: active_backdrop(&settings),
            title_bar: title_bar::TitleBar::new(app_icon_rgba(&theme_by_name(&settings.theme, &settings.custom_themes))),
            instrument:find_opt(&instrument_opts, settings.instrument.as_deref()),
            difficulty: find_opt(&difficulty_opts, settings.difficulty.as_deref()),
            instrument_opts,
            difficulty_opts,
            sort: None,
            advanced_open: false,
            advanced: Default::default(),
            active_advanced: None,
            screen: if settings.library_path.is_none() { Screen::Settings } else { Screen::Browse },
            setup_open: settings.setup_seen < SETUP_VERSION,
            setup_first_run: settings.library_path.is_none() && settings.setup_seen == 0,
            settings,
            query: String::new(),
            results: Vec::new(),
            found: 0,
            page: 1,
            loading: false,
            error: None,
            generation: 0,
            selected: None,
            art: HashMap::new(),
            full_art_lru: Default::default(),
            art_queue: Default::default(),
            art_inflight: Default::default(),
            icon_list: None,
            icons: HashMap::new(),
            icon_version: 0,
            art_center: 0,
            art_version: 0,
            downloads: Vec::new(),
            next_dl_id: 0,
            show_downloads: false,
            notices: Notices::default(),
            preview: None,
            update: UpdateState::Idle,
            ui: variants::UiVariant::Default,
        };
        app.ui = variants::UiVariant::from_key(&app.settings.layout);
        // Clear preview temp files left by a crash, off the UI thread.
        std::thread::spawn(preview::cleanup_temp_files);
        updater::cleanup_old();
        let update_check = if app.settings.check_updates {
            app.update = UpdateState::Checking { manual: false };
            Task::batch([Task::perform(updater::check(), Message::UpdateChecked), app.check_fst()])
        } else {
            Task::none()
        };
        let icon_list = Task::perform(icons::fetch_list(), Message::IconList);
        // RhythmVerse's local chart list first, so the first search can use it (instead of its
        // much slower website) when it's already been copied.
        #[cfg(feature = "rhythmverse")]
        let rv_sync = app.rv_auto_sync();
        let ch_font = Task::perform(ch_font::read(), Message::ChFont);
        // Watched scores are checked in the background as Truss opens.
        app.log_accounts = scores::log_accounts();
        let watch = app.watch_page.start(app.score_account()).map(Message::Watch);
        let task = Task::batch([app.search(false), icon_list, app.scan_library(), update_check, ch_font, watch]);
        #[cfg(feature = "rhythmverse")]
        let task = Task::batch([task, rv_sync, pin_icon_task(&app.theme), app.backdrop_task()]);
        (app, Task::batch([task, iced::widget::operation::focus(SEARCH_ID)]))
    }

    fn theme(&self) -> Theme {
        // The detail colours (✓ marks, RV badge…) of the theme in use, if it's a custom one that
        // sets any; asked for every frame, so a saved edit shows at once.
        let name = self.theme.to_string();
        let details = self.settings.custom_themes.iter().find(|t| t.name == name).map(|t| t.detail_colors()).unwrap_or_default();
        style::set_details(&name, details);
        self.theme.clone()
    }

    /// The window background: see-through over a backdrop when transparency is on.
    fn app_style(&self, theme: &Theme) -> iced::theme::Style {
        let p = theme.extended_palette();
        let mut bg = p.background.base.color;
        // The window presents pre-multiplied alpha, so the colour is scaled by it too.
        let a = match theme_transparency(&self.settings) {
            _ if self.backdrop == backdrop::Backdrop::Off => 1.0,
            Some(t) if t > 0.0 => self.backdrop.alpha(t),
            Some(_) => 1.0,
            None => self.backdrop.alpha(self.settings.glass_transparency),
        };
        bg = Color { r: bg.r * a, g: bg.g * a, b: bg.b * a, a };
        iced::theme::Style { background_color: bg, text_color: p.background.base.text }
    }

    /// Colours the title bar like the theme, and asks Windows to blur what's behind the window
    /// (tinted with the theme's background) when transparency is on.
    fn backdrop_task(&self) -> Task<Message> {
        let b = self.backdrop;
        let p = self.theme.palette();
        let rgb = |c: Color| [c.r, c.g, c.b].map(|v| (v * 255.0).round() as u8);
        let (tint, text) = (rgb(p.background), rgb(p.text));
        // Applied again shortly after, in case the window wasn't fully set up the first time.
        let at = |delay_ms: u64| {
            Task::perform(tokio::time::sleep(std::time::Duration::from_millis(delay_ms)), |_| ())
                .then(|_| iced::window::oldest())
                .and_then(iced::window::raw_id::<Message>)
                .map(move |hwnd| {
                    backdrop::title_bar(hwnd, tint, text);
                    backdrop::apply(hwnd, b, tint);
                    Message::PinIconDone
                })
        };
        Task::batch([at(0), at(500)])
    }

    fn subscription(&self) -> Subscription<Message> {
        let modifiers = iced::event::listen_with(|e, _, _| match e {
            iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(m)) => Some(Message::ModifiersChanged(m)),
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape), ..
            }) => Some(Message::CloseScore),
            iced::Event::Window(iced::window::Event::Resized(size)) => Some(Message::WindowResized(size)),
            // Closed from the taskbar or with Alt+F4: the same as the title bar's ×.
            iced::Event::Window(iced::window::Event::CloseRequested) => Some(Message::TitleBar(title_bar::Msg::Close)),
            // Chart files dragged onto the window (drop_install.rs).
            iced::Event::Window(iced::window::Event::FileHovered(_)) => Some(Message::FileHovered),
            iced::Event::Window(iced::window::Event::FilesHoveredLeft) => Some(Message::FilesHoveredLeft),
            iced::Event::Window(iced::window::Event::FileDropped(p)) => Some(Message::FileDropped(p)),
            _ => None,
        });
        let tools = Subscription::batch([
            if self.screen == Screen::Tools { self.tools_page.subscription(self.settings.preview_fps).map(Message::ToolsPage) } else { Subscription::none() },
            self.tools_page.background().map(Message::ToolsPage),
            Subscription::run(sections::watch).map(Message::SectionPlays),
            if self.notices.done > 0 {
                iced::time::every(std::time::Duration::from_secs(1)).map(|_| Message::NoticeTick)
            } else {
                Subscription::none()
            },
            iced::time::every(std::time::Duration::from_secs(NEW_CHARTS_SECS)).map(|_| Message::CheckNewCharts),
            if matches!(self.screen, Screen::Library | Screen::Browse) && self.settings.fst_connect {
                iced::time::every(std::time::Duration::from_secs(2)).map(|_| Message::FstCheck)
            } else {
                Subscription::none()
            },
            // While Library's Delete warning shows: its button wakes after a moment, and it times out.
            if self.library_page.confirming() {
                iced::time::every(std::time::Duration::from_millis(250)).map(|_| Message::LibraryPage(library_ui::Msg::Tick))
            } else {
                Subscription::none()
            },
            if self.screen == Screen::Stats && self.weak_page.reading(self.weak_ctx().busy) {
                iced::time::every(std::time::Duration::from_millis(150)).map(|_| Message::Weak(weak::Msg::Tick))
            } else {
                Subscription::none()
            },
            // While a rescan runs, and for a moment after (so "Rescanned ✓" goes back to "Rescan").
            if self.fst_rescan.as_ref().is_some_and(|r| !r.state.finished() || r.just_done()) {
                iced::time::every(fst::POLL).map(|_| Message::FstPoll)
            } else {
                Subscription::none()
            },
        ]);
        // Testing: the results scroll themselves (to watch memory as they do).
        let tools = if std::env::var_os("TRUSS_AUTOSCROLL").is_some() {
            Subscription::batch([tools, iced::time::every(Duration::from_millis(150)).map(|_| Message::AutoScroll)])
        } else {
            tools
        };
        match &self.preview {
            Some(p) => {
                Subscription::batch([modifiers, tools, p.subscription(self.settings.preview_fps).map(Message::Preview)])
            }
            None => Subscription::batch([modifiers, tools]),
        }
    }

    /// Whether the results can be refreshed without getting in your way: on Browse, at the top
    /// of the list, nothing open or ticked, and no search or filter typed in.
    pub fn list_idle(&self) -> bool {
        self.screen == Screen::Browse
            && self.query.is_empty()
            && self.active_advanced.is_none()
            && self.selected.is_none()
            && self.checked.is_empty()
            && self.art_center == 0
            && !self.fw_active()
            && !self.loading
    }

    /// Looks for new uploads: RhythmVerse into the local copy (which refreshes the list when it
    /// finds some), and Encore by comparing its first page with what's shown.
    fn check_new_charts(&mut self) -> Task<Message> {
        #[cfg(feature = "rhythmverse")]
        let rv = if self.rv_enabled() && self.rv.catalog.ready { self.rv_start_sync() } else { Task::none() };
        #[cfg(not(feature = "rhythmverse"))]
        let rv = Task::none();
        if !self.settings.source_encore || !self.list_idle() {
            return rv;
        }
        let mut common = api::Common::new(1, self.instrument.key.map(String::from), self.difficulty.key.map(String::from), self.sort);
        if self.instrument.key == Some("drums") {
            common.drum_type = self.drum_type.key.map(String::from);
            common.drums_reviewed = self.drums_reviewed.key.is_some();
        }
        Task::batch([rv, Task::perform(api::search(String::new(), common), Message::NewChartsChecked)])
    }

    fn library_ctx(&self) -> library_ui::Ctx<'_> {
        library_ui::Ctx {
            catalog: &self.catalog,
            catalog_rev: self.catalog_rev,
            lyrics: &self.lyrics_map,
            scanning: self.library_scanning,
            lyrics_scanning: self.lyrics_scanning,
            has_folders: !self.settings.all_library_folders().is_empty(),
            error: self.library_error.as_deref(),
            notice: self.library_notice.as_deref(),
            busy: self.library_busy,
            scores: self.my_scores.as_deref(),
            local_scores: self.local_scores.as_deref(),
            section_plays: &self.section_plays,
            scores_error: self.scores_error.as_deref(),
            near_fc_misses: self.settings.near_fc_misses,
            tiers: self.library_tiers.as_deref(),
            patterns: self.library_patterns.as_deref(),
            rating: self.tiers_progress,
            roots: self.settings.scan_folders(),
            fst: self.fst_detected,
            fst_rescan: self.fst_rescan.as_ref().map(|r| (r.state.label(), !r.state.finished())),
        }
    }

    /// Saves, deletes or imports themes made in Tools > Themes.
    fn custom_theme_change(&mut self, o: theme_maker::Out) -> Task<Message> {
        let list = &mut self.settings.custom_themes;
        let mut switch_to = None;
        match o {
            theme_maker::Out::None => return Task::none(),
            theme_maker::Out::Save { theme, old_name, apply } => {
                let was = old_name.as_deref().and_then(|n| list.iter().position(|t| t.name == n));
                let in_use = old_name.as_deref().is_some_and(|n| self.settings.theme == n);
                match was {
                    Some(i) => list[i] = (*theme).clone(),
                    None => list.push((*theme).clone()),
                }
                // Editing the theme in use (or asking to use it) shows the change straight away.
                if apply || in_use {
                    switch_to = Some(theme.theme());
                }
            }
            theme_maker::Out::Delete(name) => {
                list.retain(|t| t.name != name);
                if self.settings.theme == name {
                    switch_to = Some(themes::rust_theme());
                }
            }
            theme_maker::Out::Import(added) => list.extend(added),
        }
        match switch_to {
            Some(t) => self.update(Message::ThemePicked(ThemeChoice(t))),
            None => self.save_settings(),
        }
    }

    fn tools_ctx(&self) -> tools_ui::Ctx<'_> {
        tools_ui::Ctx { settings: &self.settings, catalog: &self.catalog, theme: &self.theme, glass_window: self.backdrop != backdrop::Backdrop::Off, account: self.score_account() }
    }

    /// Re-filters the Library list after the catalog or lyrics data changed.
    fn refresh_pages(&mut self) {
        let mut lp = std::mem::take(&mut self.library_page);
        lp.refresh(&self.library_ctx());
        self.library_page = lp;
        if self.screen == Screen::Packs {
            self.refresh_packs();
        }
        // Advanced search's "my level" pill.
        self.advanced.my_level = self.library_page.level();
    }

    /// Counts again what of each pack is in the library.
    fn refresh_packs(&mut self) {
        let charts = self.library.iter().flat_map(|(k, ps)| ps.iter().map(move |p| (k, &**p)));
        self.packs_page.refresh(charts, self.settings.pack_folder().as_deref());
    }

    /// Starts the (cached) check for which charts have lyrics, once.
    fn scan_lyrics(&mut self) -> Task<Message> {
        if self.lyrics_scanning || self.catalog.is_empty() {
            return Task::none();
        }
        self.lyrics_scanning = true;
        Task::perform(lyrics::scan(self.catalog.clone()), Message::LyricsScanned)
    }

    /// Reads the scores on this computer, if they or the library changed since last time.
    fn read_local_scores(&mut self) -> Task<Message> {
        if self.local_scores_busy || self.catalog.is_empty() {
            return Task::none();
        }
        self.local_scores_busy = true;
        let rev = self.catalog_rev;
        let last = self.local_scores_for.as_ref().filter(|(r, _)| *r == rev).map(|(_, s)| s.clone());
        Task::perform(local_scores::read(self.catalog.clone(), last), move |r| Message::LocalScores(rev, r))
    }

    /// Gets your scores: the ones on this computer, and the server's (at most every ten minutes).
    fn fetch_scores(&mut self) -> Task<Message> {
        let local = self.read_local_scores();
        Task::batch([local, self.fetch_server_scores()])
    }

    fn fetch_server_scores(&mut self) -> Task<Message> {
        if self.scores_asked.is_some_and(|t| t.elapsed() <= std::time::Duration::from_secs(600)) {
            return Task::none();
        }
        self.scores_asked = Some(std::time::Instant::now());
        let accounts = self.remember_accounts();
        match self.score_account() {
            Some(id) => Task::batch([accounts, Task::perform(scores::fetch(id), move |r| Message::ScoresFetched(id, r.map(Arc::new)))]),
            None => {
                self.scores_error = Some("Load a leaderboard in Clone Hero while signed in, so Truss can find your account".into());
                accounts
            }
        }
    }

    /// Shows charts like `c` in Browse.
    fn start_like(&mut self, c: &Chart, ratings: &[(String, fretwork::Rating)]) -> Task<Message> {
        self.like_reading = None;
        let show = self.go_to_browse();
        Task::batch([show, self.fw_start_like(c, ratings)])
    }

    /// The "More like this" link, for charts whose notes can be read.
    fn like_link(&self, c: &Arc<Chart>) -> Option<Element<'_, Message>> {
        self.chart_source(c)?;
        let reading = self.like_reading.as_deref() == Some(c.md5.as_str());
        Some(extras::text_link(if reading { "Reading the chart…" } else { "More like this" }, (!reading).then(|| Message::MoreLikeThis(c.clone()))))
    }

    /// Works out the Fretwork tiers of library charts that don't have one yet.
    fn weak_ctx(&self) -> weak::Ctx<'_> {
        weak::Ctx {
            catalog: &self.catalog,
            plays: &self.section_plays,
            names: &self.settings.weak_names,
            tiers: self.library_tiers.as_deref(),
            patterns: self.library_patterns.as_deref(),
            busy: self.library_scanning || self.replays_reading,
            narrow: self.win.width < 1000.0,
        }
    }

    /// Whether FST is in the Clone Hero folder Truss knows, or the Clone Hero that's running.
    fn has_fst(&self) -> bool {
        matches!(self.fst_installed, Some(fst::Installed::Fst { .. })) || self.fst_detected
    }

    /// Hands Pathing the plays kept. It only shows them with FST.
    fn path_plays(&mut self) -> Task<Message> {
        let fst = self.has_fst();
        self.tools_page.plays(self.section_plays.clone(), fst).map(Message::ToolsPage)
    }

    /// Adds up the Weak spots page again, if it's showing.
    fn refresh_weak(&mut self) -> Task<Message> {
        if self.screen != Screen::Stats {
            return Task::none();
        }
        let mut page = std::mem::take(&mut self.weak_page);
        let task = page.refresh(&self.weak_ctx());
        self.weak_page = page;
        task.map(Message::Weak)
    }

    fn rate_library(&mut self) -> Task<Message> {
        if self.tiers_progress.is_some() || self.catalog.is_empty() || self.tiers_for == self.catalog_rev {
            return Task::none();
        }
        self.tiers_for = self.catalog_rev;
        self.tiers_progress = Some((0, 0));
        Task::run(library_fretwork::rate(self.catalog.clone()), Message::LibraryRating)
    }

    /// The library's ratings for the Weak spots page: once a scan is done, or as last kept until
    /// then.
    fn rate_for_weak(&mut self) -> Task<Message> {
        if !self.library_scanning {
            return self.rate_library();
        }
        if self.library_tiers.is_some() {
            return Task::none();
        }
        Task::perform(library_fretwork::kept(), |k| k).and_then(|k| Task::done(Message::LibraryRating(k)))
    }

    fn scan_library(&mut self) -> Task<Message> {
        let folders = self.settings.scan_folders();
        if folders.is_empty() {
            self.library.clear();
            self.library_hashes.clear();
            self.library_songs.clear();
            self.library_charts = 0;
            self.list_rev += 1;
            return Task::none();
        }
        // A rescan replaces any scan still running.
        if let Some(h) = self.library_scan_handle.take() {
            h.abort();
        }
        self.library_scanning = true;
        self.library_scan_found = 0;
        self.library_scan_expected = (self.library_charts > 0).then_some(self.library_charts);
        // Show the library saved by the last scan while this one runs (at start-up).
        let use_cache = self.catalog.is_empty() && self.library.is_empty();
        let full = std::mem::take(&mut self.scan_full);
        let (task, handle) = Task::run(library::scan(folders, use_cache, full), Message::LibraryScan).abortable();
        self.library_scan_handle = Some(handle);
        task
    }

    /// Encore charts always; RhythmVerse charts when Truss can download them.
    pub fn can_preview(&self, c: &Chart) -> bool {
        #[cfg(feature = "rhythmverse")]
        if let Some(rv) = &c.rv {
            return rhythmverse::can_download(rv);
        }
        let _ = c;
        true
    }

    pub fn in_library(&self, c: &Chart) -> bool {
        !self.library_matches(c).is_empty()
    }

    /// Library charts of the same song and charter as this one (another version, perhaps).
    fn same_song(&self, c: &Chart) -> Vec<PathBuf> {
        let Some(k) = library::song_key(c.name.as_deref().unwrap_or(""), c.charter.as_deref().unwrap_or("")) else { return Vec::new() };
        let Some(have) = self.library_songs.get(&k) else { return Vec::new() };
        let artist = library::artist_words(c.artist.as_deref().unwrap_or(""));
        have.iter()
            .filter(|(a, _)| library::same_artist(&a.split(' ').filter(|w| !w.is_empty()).map(str::to_string).collect::<Vec<_>>(), &artist))
            .map(|(_, p)| p.to_path_buf())
            .collect()
    }

    /// True when the library has a different version of this chart (same song and charter,
    /// different notes) but not this one.
    pub fn other_version_in_library(&self, c: &Chart) -> bool {
        !self.same_song(c).is_empty() && !self.in_library(c)
    }

    /// Library copies of the same song whose notes match this chart's track for track, though
    /// the files differ (a pack's copy with its metadata written differently, say).
    fn same_notes_copies(&self, c: &Chart) -> Vec<PathBuf> {
        let Some(nd) = &c.notes_data else { return Vec::new() };
        let mut want: Vec<String> =
            nd.track_hashes.iter().map(|t| format!("{}/{}/{}", t.instrument, t.difficulty, t.hash.trim_end_matches('='))).collect();
        if want.is_empty() {
            return Vec::new();
        }
        want.sort();
        let mut cache = self.local_tracks.lock().unwrap_or_else(|e| e.into_inner());
        self.same_song(c)
            .into_iter()
            .filter(|p| *cache.entry(p.clone()).or_insert_with(|| library::track_hashes(p)) == want)
            .collect()
    }

    /// Library copies of a chart: with the same chart file (Encore's `chartHash`), the same
    /// artist, name and charter, or the same notes.
    fn library_matches(&self, c: &Chart) -> Vec<PathBuf> {
        let by_hash = c.chart_hash.as_ref().and_then(|h| self.library_hashes.get(h)).filter(|p| !p.is_empty());
        match by_hash.or_else(|| self.library.get(&c.library_key()).filter(|p| !p.is_empty())) {
            Some(p) => p.iter().map(|p| p.to_path_buf()).collect(),
            None => self.same_notes_copies(c),
        }
    }

    /// A copy of the chart already on this computer (in the library), to read instead of
    /// downloading it again for previews, leaderboards and Fretwork ratings.
    pub fn library_copy(&self, c: &Chart) -> Option<PathBuf> {
        self.library_matches(c).first().cloned()
    }

    /// The chart whose details are showing: the open library chart on the Library page, else
    /// the selected search result.
    pub fn current_chart(&self) -> Option<&Chart> {
        if self.screen == Screen::Library {
            return self.lib_details.as_ref().and_then(|d| d.chart.as_deref());
        }
        self.selected.and_then(|i| self.results.get(i)).map(|c| &**c)
    }

    /// Loops the pattern a library chart was opened for, if it's read by now and has it (patterns
    /// are of Expert guitar; it may have been played on another part).
    fn show_lib_pattern(&mut self) -> Task<Message> {
        let Some(d) = self.lib_details.as_ref().filter(|d| d.chart.is_some() && self.screen == Screen::Library) else { return Task::none() };
        let Some((_, p)) = self.lib_pattern.take_if(|(path, _)| *path == d.path) else { return Task::none() };
        let looped = d.chart.as_ref().and_then(|c| self.looped_pattern(c));
        if looped == Some(p) || d.patterns.is_none_or(|s| s[p as usize] == 0.0) {
            return Task::none();
        }
        self.update(Message::ShowPattern(p))
    }

    /// Opens (or with `None` closes) a library chart's details: reads its song.ini and art.
    fn open_library_details(&mut self, c: Option<Arc<library::LocalChart>>) -> Task<Message> {
        let close = match &self.preview {
            Some(p) if p.md5.starts_with(library::LOCAL_MD5) => self.close_preview(),
            _ => Task::none(),
        };
        let Some(c) = c else {
            self.lib_details = None;
            return close;
        };
        let path = c.path.clone();
        self.lib_details = Some(LibDetails { local: c.clone(), path: path.clone(), hash: c.chart_hash.clone(), length: c.song_length_ms, chart: None, art: None, patterns: None, notes_md5: None, starts: Vec::new() });
        self.sections_view.reset();
        self.lib_more = false;
        // From the top, however far down the last chart was scrolled.
        let top = iced::widget::operation::snap_to(LIB_DETAILS_ID, scrollable::RelativeOffset::START);
        let read = Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let (chart, art) = library::details(&c);
                    (Arc::new(chart), art.map(image::Handle::from_bytes), patterns::for_local_chart(&c.path), local_scores::notes_md5_text(&c))
                })
                .await
                .unwrap_or_else(|_| (Arc::new(Chart::default()), None, Default::default(), None))
            },
            move |(chart, art, found, md5)| Message::LibraryDetails(path.clone(), chart, art, found, md5),
        );
        Task::batch([close, top, read])
    }

    /// How often the open library chart has been played on this computer, and about how long
    /// that comes to: "10 times · 46 min".
    fn times_played(&self, d: &LibDetails) -> Option<String> {
        let plays = self.local_scores.as_ref()?.get(d.hash.as_ref()?)?.plays;
        let times = match plays {
            0 => return None,
            1 => "once".to_string(),
            n => format!("{} times", thousands(n as usize)),
        };
        Some(if d.length > 0 { format!("{times}  ·  {}", api::play_time(u64::from(plays) * d.length)) } else { times })
    }

    /// The open library chart: what it is, its graph, then a tab of the rest.
    fn library_details_view(&self) -> Option<Element<'_, Message>> {
        let d = self.lib_details.as_ref()?;
        if self.library_page.open_chart() != Some(&d.path) {
            return None;
        }
        let split = library_ui::split(self.win.width);
        let back = (!split).then(|| {
            button(text("‹ Back").size(13)).padding([6, 12]).style(style::secondary).on_press(Message::LibraryPage(library_ui::Msg::Close))
        });
        const PAD: f32 = 20.0;
        const BAR: f32 = 16.0;
        let pane = if split { self.win.width - library_ui::list_width(self.win.width) - 1.0 } else { self.win.width };
        let inner = pane - PAD * 2.0 - BAR;
        let body: Element<'_, Message> = match d.chart.as_ref() {
            None => column![].push(back).push(text("Reading the chart…").size(13).style(style::muted_text)).spacing(12).into(),
            Some(c) => {
                let tab = |label: &'static str, t: LibTab| style::tab(label, self.lib_tab == t, 13, Message::LibraryTab(t));
                let shown: Element<'_, Message> = match self.lib_tab {
                    LibTab::Leaderboard => self.leaderboard_body(c, false),
                    LibTab::Local => self.local_board_view(d),
                    LibTab::Missed => self
                        .sections_view(d.notes_md5.as_ref(), &d.starts)
                        .unwrap_or_else(|| text("No plays recorded yet").size(12).style(style::muted_text).into()),
                    LibTab::Patterns => pattern_tags(d.patterns.as_ref(), true, self.looped_pattern(c)).unwrap_or_else(|| text("No patterns found").size(12).style(style::muted_text).into()),
                };
                column![]
                    .push(back)
                    .push(self.library_header(d, c, inner))
                    .push(self.library_graph(c, 150.0))
                    .push(column![
                        row![tab("Leaderboard", LibTab::Leaderboard), tab("Local scores", LibTab::Local), tab("Missed notes", LibTab::Missed), tab("Patterns", LibTab::Patterns)].spacing(16),
                        style::divider(false),
                    ])
                    .push(container(shown).max_width(860))
                    .spacing(14)
                    .into()
            }
        };
        Some(
            scrollable(container(body).width(Length::Fill).padding([16.0, PAD]))
                .id(LIB_DETAILS_ID)
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
        )
    }

    /// The top of an open library chart: its art (or the preview playing), what it is, and what
    /// can be done with it. `inner`: the room there is.
    fn library_header<'a>(&'a self, d: &'a LibDetails, c: &'a Arc<Chart>, inner: f32) -> Element<'a, Message> {
        const GAP: f32 = 20.0;
        const TIERS: f32 = 320.0;
        let previewing = self.preview.as_ref().filter(|p| p.md5 == c.md5);
        // The preview's highway is square like the art it replaces, and bigger.
        let left_w: f32 = match previewing {
            Some(p) if p.expanded() => inner.min(620.0),
            Some(_) => 340.0,
            None => 200.0,
        };
        let left: Element<'_, Message> = match (previewing, &d.art) {
            (Some(p), _) => p.view(left_w).map(Message::Preview),
            (None, Some(art)) => image(art.clone()).width(left_w).height(left_w).into(),
            (None, None) => container(center(text("No album art").size(13).style(style::muted_text))).width(left_w).height(left_w).style(style::panel).into(),
        };

        let raw = |o: &Option<String>| o.clone().unwrap_or_default();
        // Values on one line with dots between, leaving out what the chart doesn't say.
        let line = |parts: Vec<Element<'a, Message>>| {
            let mut r = row![].spacing(6).align_y(Alignment::Center);
            for (i, p) in parts.into_iter().enumerate() {
                if i > 0 {
                    r = r.push(text("·").size(13).style(style::muted_text));
                }
                r = r.push(p);
            }
            r.wrap()
        };
        let links = |vs: Vec<String>, size: u32| vs.into_iter().filter(|v| !strip_tags(v).is_empty()).map(|v| search_link(v, size)).collect::<Vec<_>>();
        let quiet = |s: String| -> Element<'a, Message> { text(s).size(13).style(style::muted_text).into() };
        // The difficulties go beside the rest where there's room, else under it.
        let beside = inner - left_w - GAP;
        let (stacked, wide) = (beside < 350.0, beside >= 300.0 + GAP + TIERS);
        let info_w = if stacked { inner } else { beside };
        // The longest names get lines of their own where they'd wrap.
        let tight = info_w < 400.0;
        let mut about = links(vec![raw(&c.genre), raw(&c.year)], 13);
        let (mut names, mut album) = (vec![links(vec![raw(&c.artist), raw(&c.charter)], 15)], links(vec![raw(&c.album)], 13));
        if tight {
            names = names.remove(0).into_iter().map(|n| vec![n]).collect();
        } else {
            about.splice(0..0, album.drain(..));
        }
        let length = c.length_str();
        if !length.is_empty() {
            about.push(quiet(length));
        }

        let is_sng = d.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("sng"));
        let open_path = if is_sng { d.path.parent().map(PathBuf::from).unwrap_or_default() } else { d.path.clone() };
        // Like Browse's: a second click confirms, and it goes to the Recycle Bin.
        let armed = self.lib_confirm_delete.as_ref() == Some(&d.path);
        let menu = self.lib_more.then(|| {
            container(
                button(text(if armed { "Confirm: move to Recycle Bin" } else { "Delete" }).size(13).wrapping(text::Wrapping::None))
                    .width(Length::Fill)
                    .padding([7, 12])
                    .style(move |t: &Theme, s| if armed { button::danger(t, s) } else { style::subtle_item(t, s) })
                    .on_press(Message::DeleteLibraryChart),
            )
            .width(Length::Fill)
            .padding(4)
            .style(style::panel_solid)
            .into()
        });
        let more = button(text("•••").size(12)).padding([8, 12]).style(style::quiet_button(self.lib_more)).on_press(Message::LibraryMore);
        let buttons = row![
            button(text(if previewing.is_some() { "Stop preview" } else { "Preview" }).size(13))
                .padding([7, 16])
                .style(button::primary)
                .on_press(if previewing.is_some() { Message::Preview(preview_panel::Msg::Close) } else { Message::OpenLocalPreview }),
            button(text("Path").size(13)).padding([7, 14]).style(style::secondary).on_press(Message::LibraryPath),
            button(text("Open folder").size(13)).padding([7, 14]).style(style::secondary).on_press(Message::OpenPath(open_path)),
            drop_down::DropDown::new(more, menu).min_width(220.0).max_height(120.0).on_dismiss(Message::LibraryMore),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let tiers = |w: f32| container(self.difficulty_rows(c, w)).width(w);
        let info = column![
            column![
                container(rich::view_wrapped(c.name.as_deref().unwrap_or(""), 20, BOLD, None)).width(Length::Fill),
                column(names.into_iter().map(|n| line(n).into())).spacing(2),
            ]
            .spacing(2),
            column![].push(album.pop()).push(line(about)).push(self.times_played(d).map(|t| quiet(format!("Played {t}")))).spacing(3),
            buttons,
        ]
        .push((!wide).then(|| tiers(info_w.min(TIERS))))
        .push(self.tag_row(c))
        .push(self.like_link(c).map(|l| extras::link_row(vec![l])))
        .spacing(10)
        .width(Length::Fill);
        let left = container(left).width(left_w);
        if stacked { column![left, info].spacing(GAP).into() } else { row![left, info].push(wide.then(|| tiers(TIERS))).spacing(GAP).into() }
    }

    /// A watched score (or one of your runs) was clicked: load its board, and look for its chart on Encore (for the
    /// album art and details).
    fn open_watch_details(&mut self, k: String) -> Task<Message> {
        let Some(s) = self.watch_page.selected().cloned() else { return Task::none() };
        let track = leaderboard::Track { instrument: s.instrument.clone(), difficulty: s.difficulty.clone(), hashes: vec![s.track_hash.clone()] };
        let which = (track, self.settings.hide_sped_up);
        let board = if self.boards.contains_key(&which) {
            Task::none()
        } else {
            Task::perform(leaderboard::top(which.clone()), move |r| Message::LeaderboardLoaded(which.clone(), r))
        };
        if self.watch_chart.as_ref().is_some_and(|(have, _)| *have == k) {
            return board;
        }
        self.watch_chart = Some((k.clone(), None));
        self.watch_pending = (true, true);
        // Your own copy of the song too, for its cover when Encore has none. Same-named charts
        // are only candidates: one counts once the track hash worked out from its notes is the
        // leaderboard's (so it's this exact version, not another chart of the song).
        let local = {
            let candidates = self.named_like(&s);
            if candidates.is_empty() {
                self.watch_pending.1 = false;
                Task::none()
            } else {
                let k = k.clone();
                Task::perform(leaderboard_ui::local_copy(candidates, s.track_hash.clone()), move |r| Message::WatchLocal(k.clone(), r))
            }
        };
        let find = Task::perform(leaderboard_ui::encore_chart(s), move |found| Message::WatchChart(k.clone(), found));
        Task::batch([board, find, local])
    }

    /// The pane beside the Watched list: the clicked score's chart and its leaderboard.
    fn watch_details_view(&self) -> Element<'_, Message> {
        let Some(s) = self.watch_page.selected() else {
            return center(text("Select a score to see its leaderboard").size(14)).into();
        };
        let muted = |t: &Theme| text::Style { color: Some(style::muted(t)) };
        let found = self.watch_chart.as_ref().filter(|(k, _)| *k == players::watch::key(s)).and_then(|(_, c)| c.clone());
        let local = self.watch_local.as_ref().filter(|(k, ..)| *k == players::watch::key(s));
        // Your library's copy when its notes match the board (this exact version, with its
        // song.ini's colors), else Encore's chart, else what the leaderboard knows about the song.
        // In that order whichever arrives first, so the details don't switch back and forth.
        let chart = local.map(|(_, c, _)| c.clone()).or_else(|| found.clone()).unwrap_or_else(|| {
            let opt = |v: &str| (!v.is_empty()).then(|| v.to_string());
            Arc::new(Chart {
                name: opt(&s.name),
                artist: opt(&s.artist),
                album: opt(&s.album),
                genre: opt(&s.genre),
                year: opt(&s.year),
                charter: opt(&s.charter),
                song_length: (s.duration > 0).then_some(s.duration as i64),
                ..Default::default()
            })
        });
        // The pane's padding and room for its scrollbar (as Browse's), so the cover doesn't
        // shrink when the leaderboard makes the pane scroll.
        let inner = self.sidebar_width() - 40.0 - 16.0;
        // The square is always there (blank while looking, "No album art" if there's none), so
        // nothing below it jumps when a cover arrives.
        let square = |label: &'static str| -> Element<'_, Message> {
            container(center(text(label).size(13).style(muted))).width(inner).height(inner).style(crate::style::panel).into()
        };
        // One source, chosen once, so the square changes at most once: your library's cover (read
        // off the disk, and its notes match the board), else Encore's.
        let (encore_pending, local_pending) = self.watch_pending;
        let encore_art = || match found.as_ref().and_then(|c| c.album_art_md5.as_ref()).and_then(|m| self.art.get(m)) {
            Some(Art::Ready { full: Some(full), .. }) => image(full.clone()).width(inner).height(inner).into(),
            Some(Art::Ready { thumb, .. }) => image(thumb.clone()).width(inner).height(inner).into(),
            Some(Art::Loading) => square(""),
            _ if encore_pending => square(""),
            _ => square("No album art"),
        };
        let art: Element<'_, Message> = match local.and_then(|(_, _, art)| art.clone()) {
            Some(art) => image(art).width(inner).height(inner).into(),
            None if local_pending => square(""),
            None => encore_art(),
        };
        let title = column![
            container(rich::view_wrapped(&s.name, 19, Font { weight: iced::font::Weight::Semibold, ..Font::DEFAULT }, None)).width(Length::Fill),
            search_link(s.artist.clone(), 15),
        ]
        .spacing(2);
        let open = found.as_ref().map(|c| {
            button(text("Open in Browse").size(13)).padding([6, 12]).style(style::secondary).on_press(Message::SearchFor(c.md5.clone()))
        });
        let track = leaderboard::Track { instrument: s.instrument.clone(), difficulty: s.difficulty.clone(), hashes: vec![s.track_hash.clone()] };
        let board: Element<'_, Message> = match self.boards.get(&(track, self.settings.hide_sped_up)) {
            None => text("Loading scores…").size(12).style(muted).into(),
            Some(Err(e)) => text(e.clone()).size(12).style(muted).into(),
            Some(Ok(b)) if b.scores.is_empty() => text("No scores on this board.").size(12).style(muted).into(),
            Some(Ok(b)) => self.board_body(b, self.watch_page.account(), true),
        };
        let heading = text(format!(
            "Leaderboard · {} {}{}",
            leaderboard::instrument_label(&s.instrument),
            leaderboard::difficulty_label(&s.difficulty),
            players::watch::speed_note(&s)
        ))
        .size(13)
        .font(BOLD);
        scrollable(
            column![art, title, chart_meta(&chart)]
                .push(open)
                .push(rule::horizontal(1).style(crate::style::rule))
                .push(heading)
                .push(self.sped_up_box())
                .push(board)
                .spacing(10),
        )
        .spacing(6)
        .into()
    }

    /// Fretwork's difficulty graph of the open library chart, with an instrument picker.
    fn library_graph(&self, c: &Chart, height: f32) -> Element<'_, Message> {
        let muted = |t: &Theme| text::Style { color: Some(style::muted(t)) };
        let title = || text("Difficulty over the song").size(13).font(BOLD);
        let body = |e: Element<'static, Message>| -> Element<'_, Message> {
            column![row![title()].height(34).align_y(Alignment::Center), container(e).height(height).width(Length::Fill)].into()
        };
        let curves: Vec<(String, Arc<curves::Curves>)> = match self.hashes.get(&c.md5) {
            Some(leaderboard::Hashes::Done(Ok(cp))) => cp.curves.clone(),
            Some(leaderboard::Hashes::Done(Err(e))) => {
                return body(text(format!("Couldn't read this chart: {e}")).size(12).style(muted).into());
            }
            _ => return body(text("Reading the chart…").size(12).style(muted).into()),
        };
        if curves.is_empty() {
            return body(text("Fretwork doesn't graph this chart's instruments (it rates 5-fret and drums).").size(12).style(muted).into());
        }
        let pick = self
            .lib_graph_inst
            .as_ref()
            .and_then(|k| curves.iter().position(|(i, _)| i == k))
            .or_else(|| curves.iter().position(|(i, _)| i == "guitar"))
            .unwrap_or(0);
        let opts: Vec<GraphInst> = curves.iter().map(|(k, _)| GraphInst(k.clone())).collect();
        let picker = pick_list(opts, Some(GraphInst(curves[pick].0.clone())), |g: GraphInst| Message::LibraryGraphInstrument(g.0))
            .text_size(12)
            .padding([3, 8]);
        let graph = iced::widget::canvas(graph::Graph { curves: curves[pick].1.clone() }).width(Length::Fill).height(height);
        column![
            row![title(), space().width(Length::Fill), picker].height(34).align_y(Alignment::Center),
            graph,
        ]
        .into()
    }

    /// Where to read a chart's notes from: the library copy, then (RhythmVerse) a copy kept from
    /// an earlier preview, then the internet.
    pub fn chart_source(&self, c: &Chart) -> Option<leaderboard::Source> {
        // A library chart opened on the Library page: that exact copy.
        if let Some(p) = library::local_path(c) {
            return Some(leaderboard::Source::Local(p));
        }
        if let Some(p) = self.library_copy(c) {
            return Some(leaderboard::Source::Local(p));
        }
        #[cfg(feature = "rhythmverse")]
        if c.is_rv()
            && let Some(p) = crate::preview::rv_cache::any_cached(c)
        {
            return Some(leaderboard::Source::Local(p));
        }
        leaderboard::source(c)
    }

    /// Records a chart added to the library (`added`, replacing `removed`) or removed from it.
    fn apply_library_change(&mut self, (key, added, removed): (String, Option<PathBuf>, Vec<PathBuf>)) {
        if self.library_scanning {
            self.library_changes.push((key.clone(), added.clone(), removed.clone()));
        }
        let gone = |p: &library::LibPath| removed.iter().any(|r| r.as_path() == &**p);
        let entry = self.library.entry(key.clone()).or_default();
        let before = entry.len();
        entry.retain(|p| !gone(p));
        if let Some(p) = added
            && !entry.iter().any(|e| &**e == p.as_path())
        {
            entry.push(Arc::from(p.as_path()));
        }
        let after = entry.len();
        if after == 0 {
            self.library.remove(&key);
        }
        if !removed.is_empty() {
            self.library_hashes.retain(|_, ps| {
                ps.retain(|p| !gone(p));
                !ps.is_empty()
            });
            self.library_songs.retain(|_, ps| {
                ps.retain(|(_, p)| !gone(p));
                !ps.is_empty()
            });
        }
        self.library_charts = (self.library_charts + after).saturating_sub(before);
        if self.screen == Screen::Packs {
            self.refresh_packs();
        }
        self.catalog_stale = true;
        self.list_rev += 1;
    }

    /// The library copies of a chart that may safely be removed.
    pub fn library_paths(&self, c: &Chart) -> Vec<PathBuf> {
        let roots = self.settings.scan_folders();
        self.library_matches(c).iter().filter(|p| library::is_deletable_chart(p, &roots)).cloned().collect()
    }

    /// Adds search results, folding extra versions of a song into its existing row.
    fn ingest(&mut self, data: Vec<Arc<Chart>>) {
        let mut touched = Vec::new();
        for c in data {
            let k = c.group_key();
            match self.versions.get_mut(&k) {
                Some(v) => {
                    v.push(c);
                    touched.push(k);
                }
                None => {
                    self.versions.insert(k, vec![c.clone()]);
                    self.results.push(c);
                }
            }
        }
        if touched.is_empty() {
            return;
        }
        for k in &touched {
            if let Some(v) = self.versions.get_mut(k) {
                // ISO timestamps sort correctly as strings.
                v.sort_by(|a, b| b.modified_time.cmp(&a.modified_time));
            }
        }
        // Show the newest version of each song, unless it's the one open in the sidebar.
        for (i, r) in self.results.iter_mut().enumerate() {
            let k = r.group_key();
            if Some(i) != self.selected && touched.contains(&k) {
                *r = self.versions[&k][0].clone();
            }
        }
        self.list_rev += 1;
    }

    pub fn versions_of(&self, c: &Chart) -> &[Arc<Chart>] {
        self.versions.get(&c.group_key()).map(Vec::as_slice).unwrap_or_default()
    }

    /// Adds a chart to the download queue (ignored if it's already queued or downloading).
    fn enqueue(&mut self, chart: Arc<Chart>, replace: Vec<PathBuf>) {
        if self
            .downloads
            .iter()
            .any(|d| d.md5 == chart.md5 && matches!(d.status, DlStatus::Active { .. } | DlStatus::Queued))
        {
            return;
        }
        let id = self.next_dl_id;
        self.next_dl_id += 1;
        let title = format!(
            "{} — {}",
            strip_tags(chart.name.as_deref().unwrap_or("?")),
            strip_tags(chart.artist.as_deref().unwrap_or("?"))
        );
        self.downloads.push(DownloadEntry {
            id,
            md5: chart.md5.clone(),
            chart,
            replace,
            pack: None,
            into: None,
            title,
            status: DlStatus::Queued,
            handle: None,
        });
    }

    /// Adds a chart to the download queue to go into `dir` (a game setlist's folder) instead of
    /// the library folder.
    fn enqueue_into(&mut self, chart: Arc<Chart>, dir: PathBuf) {
        let before = self.downloads.len();
        self.enqueue(chart, Vec::new());
        if self.downloads.len() > before
            && let Some(d) = self.downloads.last_mut()
        {
            d.into = Some(dir);
        }
    }

    /// Adds a chart pack to the download queue (ignored if it's already queued or downloading).
    fn enqueue_pack(&mut self, job: packs::Job) {
        let key = format!("pack:{}", job.url);
        if self.downloads.iter().any(|d| d.md5 == key && matches!(d.status, DlStatus::Active { .. } | DlStatus::Queued)) {
            return;
        }
        let id = self.next_dl_id;
        self.next_dl_id += 1;
        self.downloads.push(DownloadEntry {
            id,
            md5: key,
            chart: Arc::new(Chart::default()),
            replace: Vec::new(),
            title: format!("{} (pack)", job.folder.rsplit('/').next().unwrap_or(&job.folder)),
            pack: Some(job),
            into: None,
            status: DlStatus::Queued,
            handle: None,
        });
    }

    /// Each pack download's state, by link, for the Packs page.
    fn pack_states(&self) -> HashMap<String, String> {
        let mut out = HashMap::new();
        for d in &self.downloads {
            let Some(job) = &d.pack else { continue };
            let s = match &d.status {
                DlStatus::Queued => "Queued".to_string(),
                DlStatus::Active { status, done, total } => match total {
                    Some(t) if *t > 0 && status == "Downloading" => format!("Downloading {}%", done * 100 / t),
                    _ => status.clone(),
                },
                DlStatus::Done(_) => "Downloaded".to_string(),
                DlStatus::Failed(e) => format!("Failed: {e}"),
            };
            out.insert(job.url.clone(), s);
        }
        out
    }

    /// Starts queued downloads while fewer than `MAX_ACTIVE_DOWNLOADS` are running.
    fn pump_downloads(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        let mut active = self.downloads.iter().filter(|d| matches!(d.status, DlStatus::Active { .. })).count();
        for d in self.downloads.iter_mut() {
            if active >= MAX_ACTIVE_DOWNLOADS {
                break;
            }
            if !matches!(d.status, DlStatus::Queued) {
                continue;
            }
            let id = d.id;
            let (task, handle) = match &d.pack {
                #[cfg(feature = "rhythmverse")]
                Some(job) => Task::run(packs::download(job.clone(), self.settings.clone()), move |p| Message::DlProgress(id, p)),
                #[cfg(not(feature = "rhythmverse"))]
                Some(_) => Task::done(Message::DlProgress(id, download::Progress::Finished(Err("This build of Truss can't download packs.".into())))),
                None => {
                    let mut settings = self.settings.clone();
                    if let Some(dir) = &d.into {
                        settings.library_path = Some(dir.clone());
                    }
                    Task::run(download::start(d.chart.clone(), settings, d.replace.clone()), move |p| Message::DlProgress(id, p))
                }
            }
            .abortable();
            d.status = DlStatus::Active { status: "Starting...".into(), done: 0, total: None };
            d.handle = Some(handle);
            tasks.push(task);
            active += 1;
        }
        Task::batch(tasks)
    }

    /// Searches with the Advanced filters. A filter that can't be read yet (half typed) keeps
    /// the current results; `show_error` (the Search button) says what's wrong with it.
    fn run_advanced(&mut self, show_error: bool) -> Task<Message> {
        match self.advanced.to_filters().and_then(|f| Ok((f, self.advanced.fretwork_filter()?))) {
            Ok((filters, fw)) => {
                // Nothing filled in and no Advanced search showing: nothing to change.
                if !show_error && self.advanced.active_count() == 0 && self.active_advanced.is_none() {
                    return Task::none();
                }
                self.advanced.error = None;
                self.fw.filter = fw;
                self.fw.no_fc = self.advanced.no_fc();
                self.fw.like = None;
                // An empty form means a normal search (which includes RhythmVerse).
                self.active_advanced = (self.advanced.active_count() > 0).then(|| Arc::new(filters));
                self.query.clear();
                self.search(false)
            }
            Err(e) => {
                if show_error {
                    self.advanced.error = Some(e);
                }
                Task::none()
            }
        }
    }

    fn search(&mut self, append: bool) -> Task<Message> {
        if !append {
            self.generation += 1;
            self.page = 1;
            self.encore_seen = 0;
            self.fw_reset();
        } else {
            self.page += 1;
        }
        #[cfg(feature = "rhythmverse")]
        let rv_task = self.rv_search(append);
        #[cfg(feature = "rhythmverse")]
        if !self.settings.source_encore {
            self.loading = false;
            if !append {
                self.found = 0;
                if !self.rv_enabled() {
                    let clear = self.clear_results_if_new();
                    self.error = Some("No chart sources are turned on (Settings > Chart sources).".into());
                    return clear;
                }
            }
            return rv_task;
        }
        self.loading = true;
        let generation = self.generation;
        let mut common = api::Common::new(
            self.page,
            self.instrument.key.map(String::from),
            self.difficulty.key.map(String::from),
            self.sort,
        );
        // Encore's note rates are for the instrument and difficulty asked for.
        if let Some(l) = self.fw_like() {
            common.instrument = Some(l.instrument.to_string());
            common.difficulty = Some("expert".to_string());
            common.sort = None;
        } else if self.instrument.key == Some("drums") {
            common.drum_type = self.drum_type.key.map(String::from);
            common.drums_reviewed = self.drums_reviewed.key.is_some();
        }
        let done = move |result| Message::SearchDone { generation, append, result };
        let encore = match (&self.active_advanced, api::chart_hash(&self.query)) {
            (Some(filters), _) => Task::perform(api::advanced_search(filters.clone(), common), done),
            // A pasted Encore link or hash: that exact chart.
            (None, Some(hash)) => Task::perform(api::advanced_search(Arc::new(api::AdvancedFilters { hash, ..Default::default() }), common), done),
            (None, None) => Task::perform(api::search(self.query.clone(), common), done),
        };
        #[cfg(feature = "rhythmverse")]
        return Task::batch([encore, rv_task]);
        #[cfg(not(feature = "rhythmverse"))]
        encore
    }

    /// Replaces the old results the first time any source answers a new search.
    pub fn clear_results_if_new(&mut self) -> Task<Message> {
        if self.cleared_generation == self.generation {
            return Task::none();
        }
        self.cleared_generation = self.generation;
        self.results.clear();
        self.versions.clear();
        self.checked.clear();
        self.anchor = None;
        self.selected = None;
        self.art_center = 0;
        self.close_preview()
    }

    /// Total results across sources (for "N charts").
    pub fn total_found(&self) -> u64 {
        #[cfg(feature = "rhythmverse")]
        return self.found + if self.rv_enabled() { self.rv.found } else { 0 };
        #[cfg(not(feature = "rhythmverse"))]
        self.found
    }

    /// Whether more results can be loaded by scrolling.
    pub fn more_available(&self) -> bool {
        let encore = self.encore_seen < self.found || self.fw_pending();
        #[cfg(feature = "rhythmverse")]
        return encore || self.rv_more() || self.rv_pending();
        #[cfg(not(feature = "rhythmverse"))]
        encore
    }

    /// A search is still waiting on a source.
    pub fn searching(&self) -> bool {
        #[cfg(feature = "rhythmverse")]
        return self.loading || self.rv.loading;
        #[cfg(not(feature = "rhythmverse"))]
        self.loading
    }

    /// Thumbnail resolution for the current layout (grid tiles are much larger than list rows).
    fn thumb_px(&self) -> u32 {
        if self.ui == variants::UiVariant::Grid { 192 } else { 88 }
    }

    fn fetch_art(&self, md5: String) -> Task<Message> {
        let px = self.thumb_px();
        Task::perform(api::fetch_album_art(md5.clone(), px), move |r| Message::ArtLoaded(md5.clone(), r))
    }

    /// Queues a cover to load, ahead of the others (e.g. the selected chart's).
    fn load_art(&mut self, md5: Option<&String>) -> Task<Message> {
        let Some(md5) = md5 else { return Task::none() };
        if self.art.contains_key(md5) {
            return Task::none();
        }
        self.art.insert(md5.clone(), Art::Loading);
        self.art_queue.push_front(md5.clone());
        self.pump_art()
    }

    /// Starts queued art downloads up to `ART_PARALLEL` at once.
    fn pump_art(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        while self.art_inflight.len() < ART_PARALLEL {
            let Some(md5) = self.art_queue.pop_front() else { break };
            if !matches!(self.art.get(&md5), Some(Art::Loading)) || !self.art_inflight.insert(md5.clone()) {
                continue;
            }
            tasks.push(self.fetch_art(md5));
        }
        Task::batch(tasks)
    }

    /// Loads thumbnails for results near the visible area and frees the ones far away, so memory
    /// stays flat no matter how far a search is scrolled.
    fn refresh_art_window(&mut self) -> Task<Message> {
        if self.results.is_empty() || std::env::var_os("TRUSS_NO_ART").is_some() {
            return Task::none();
        }
        let center = self.art_center.min(self.results.len() - 1);
        let lo = center.saturating_sub(ART_WINDOW);
        let hi = (center + ART_WINDOW).min(self.results.len());
        let wanted: Vec<String> = self.results[lo..hi].iter().filter_map(|c| c.album_art_md5.clone()).collect();

        let selected = self.selected.and_then(|i| self.results.get(i)).and_then(|c| c.album_art_md5.clone());
        {
            let keep: std::collections::HashSet<&String> = wanted.iter().chain(selected.as_ref()).collect();
            // Covers queued for rows that have scrolled away aren't needed any more.
            let stale: Vec<String> = self.art_queue.iter().filter(|m| !keep.contains(m)).cloned().collect();
            for m in &stale {
                if !self.art_inflight.contains(m) {
                    self.art.remove(m);
                }
            }
            self.art_queue.retain(|m| keep.contains(m));
            if self.art.len() > 2 * ART_WINDOW + 50 {
                let before = self.art.len();
                // Keep in-flight loads so their results aren't wasted.
                let inflight = &self.art_inflight;
                self.art.retain(|k, _| keep.contains(k) || inflight.contains(k));
                if self.art.len() != before {
                    self.full_art_lru.retain(|m| self.art.contains_key(m));
                    self.art_version += 1;
                }
            }
        }
        // Queue the visible rows' covers first, then outwards.
        let mut order: Vec<(usize, &String)> = self.results[lo..hi]
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.album_art_md5.as_ref().map(|m| ((lo + i).abs_diff(center), m)))
            .collect();
        order.sort_by_key(|(d, _)| *d);
        let fresh: Vec<String> = order.into_iter().map(|(_, m)| m.clone()).filter(|m| !self.art.contains_key(m)).collect();
        for m in &fresh {
            self.art.insert(m.clone(), Art::Loading);
        }
        // Look on disk first (a few at a time, nearest first); only misses wait to download.
        let px = self.thumb_px();
        let mut tasks: Vec<Task<Message>> = fresh
            .chunks(ART_CACHE_CHUNK)
            .map(|chunk| {
                let keys = chunk.to_vec();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            keys.into_iter().map(|k| {
                                let c = art_cache::read(&k, px);
                                (k, c)
                            }).collect::<Vec<_>>()
                        })
                        .await
                        .unwrap_or_default()
                    },
                    Message::ArtCached,
                )
            })
            .collect();
        tasks.push(self.pump_art());
        // Grid tiles show icons too; other layouts only show the selected chart's icon.
        if self.ui == variants::UiVariant::Grid {
            let charts: Vec<Arc<Chart>> = self.results[lo..hi].to_vec();
            tasks.extend(charts.iter().map(|c| self.load_icon(c)));
        }
        Task::batch(tasks)
    }

    /// Starts loading the charter/pack icon for `chart` if it has one and it isn't loaded yet.
    fn load_icon(&mut self, chart: &Chart) -> Task<Message> {
        let Some(list) = &self.icon_list else { return Task::none() };
        let Some(entry) = icons::resolve(list, chart) else { return Task::none() };
        if self.icons.contains_key(&entry.sha1) {
            return Task::none();
        }
        let entry = entry.clone();
        let sha1 = entry.sha1.clone();
        self.icons.insert(sha1.clone(), None);
        Task::perform(icons::fetch_icon(entry), move |r| Message::IconLoaded(sha1.clone(), r))
    }

    /// The loaded icon image for a chart, if any.
    fn icon_for(&self, chart: &Chart) -> Option<image::Handle> {
        let list = self.icon_list.as_ref()?;
        let entry = icons::resolve(list, chart)?;
        self.icons.get(&entry.sha1)?.clone()
    }

    /// Overlays the chart's charter/pack icon in the bottom-left corner of `art`.
    fn with_icon(&self, art: Element<'static, Message>, chart: &Chart, size: f32, pad: f32) -> Element<'static, Message> {
        let Some(icon) = self.icon_for(chart) else { return art };
        let badge = iced::widget::tooltip(
            image(icon).width(size).height(size),
            container(text(icons::tooltip(chart)).size(12)).padding([4, 8]).style(crate::style::panel_solid),
            iced::widget::tooltip::Position::Top,
        );
        iced::widget::stack![
            art,
            container(badge).padding(pad).align_left(Length::Fill).align_bottom(Length::Fill),
        ]
        .into()
    }

    /// Makes sure the full-size cover is available (re-fetching it if it was evicted).
    fn ensure_full_art(&mut self, md5: Option<&String>) -> Task<Message> {
        match md5.and_then(|m| self.art.get(m)) {
            Some(Art::Ready { full: None, .. }) => self.fetch_art(md5.unwrap().clone()),
            Some(_) => Task::none(),
            None => self.load_art(md5),
        }
    }

    fn remember_full_art(&mut self, md5: &str) {
        self.full_art_lru.retain(|m| m != md5);
        self.full_art_lru.push_back(md5.to_string());
        while self.full_art_lru.len() > FULL_ART_KEEP {
            if let Some(old) = self.full_art_lru.pop_front()
                && let Some(Art::Ready { full, .. }) = self.art.get_mut(&old)
            {
                *full = None;
            }
        }
    }

    /// Changes to Browse the usual way if another tab is open (a preview there stops).
    fn go_to_browse(&mut self) -> Task<Message> {
        if self.screen == Screen::Browse { Task::none() } else { self.update(Message::ShowScreen(Screen::Browse)) }
    }

    /// Closes the preview (stopping audio).
    fn close_preview(&mut self) -> Task<Message> {
        ch_sprites::release_chart_textures();
        textures::release();
        self.preview = None;
        Task::none()
    }

    fn save_settings(&self) -> Task<Message> {
        apply_preview_settings(&self.settings);
        Task::perform(self.settings.clone().save(), Message::Saved)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::SortBy(key) => {
                use api::{Sort, SortDir};
                // Cycle: ascending -> descending -> relevance
                self.sort = match self.sort {
                    Some(Sort { key: k, direction: SortDir::Asc }) if k == key => {
                        Some(Sort { key, direction: SortDir::Desc })
                    }
                    Some(Sort { key: k, direction: SortDir::Desc }) if k == key => None,
                    _ => Some(Sort { key, direction: SortDir::Asc }),
                };
                self.search(false)
            }
            Message::RefreshResults => {
                // From another tab: go to Browse the usual way (a preview there stops, as when
                // changing tabs).
                let show = self.go_to_browse();
                #[cfg(feature = "rhythmverse")]
                let sync = if self.rv_enabled() { self.rv_start_sync() } else { Task::none() };
                #[cfg(not(feature = "rhythmverse"))]
                let sync = Task::none();
                Task::batch([show, self.search(false), sync])
            }
            Message::MoreLikeThis(c) => {
                if let Some(leaderboard::Hashes::Done(Ok(cp))) = self.hashes.get(&c.md5) {
                    let ratings = cp.ratings.clone();
                    return self.start_like(&c, &ratings);
                }
                let Some(src) = self.chart_source(&c) else { return Task::none() };
                self.like_reading = Some(c.md5.clone());
                Task::perform(leaderboard::compute(src), move |r| Message::LikeRead(c.clone(), r))
            }
            // Pressed on another chart since, or already searching from another reading.
            Message::LikeRead(c, _) if self.like_reading.as_deref() != Some(c.md5.as_str()) => Task::none(),
            Message::LikeRead(c, r) => {
                self.like_reading = None;
                match r {
                    Ok(cp) => {
                        let ratings = cp.ratings.clone();
                        self.hashes.insert(c.md5.clone(), leaderboard::Hashes::Done(Ok(cp)));
                        self.start_like(&c, &ratings)
                    }
                    Err(e) => {
                        self.error = Some(e);
                        Task::none()
                    }
                }
            }
            Message::EndLike => {
                // Back to the Advanced filters (My level, say) if any are set, else every chart.
                self.active_advanced = None;
                self.fw.like = None;
                self.fw.filter = None;
                self.fw.no_fc = false;
                if self.advanced.active_count() > 0 { self.run_advanced(true) } else { self.search(false) }
            }
            Message::ToggleAdvanced => {
                self.advanced_open = !self.advanced_open;
                let show = self.go_to_browse();
                // Opening it works out your level (for its "my level" pill) if that isn't known yet.
                if self.advanced_open && self.advanced.my_level.is_none() {
                    return Task::batch([show, self.fetch_scores(), self.rate_library()]);
                }
                show
            }
            Message::Advanced(advanced::Msg::Close) => {
                self.advanced_open = false;
                Task::none()
            }
            Message::Advanced(advanced::Msg::Search) => self.run_advanced(true),
            // Reset also ends an Advanced search that's showing, back to the normal results.
            Message::Advanced(advanced::Msg::Reset) if self.active_advanced.is_some() => {
                self.advanced.update(advanced::Msg::Reset);
                self.fw.like = None;
                self.active_advanced = None;
                self.fw.filter = None;
                self.fw.no_fc = false;
                self.search(false)
            }
            Message::Advanced(msg) => {
                self.advanced.update(msg);
                self.advanced.error = None;
                // Results follow the filters as they're filled in, like the main search box.
                self.generation += 1;
                let g = self.generation;
                Task::perform(tokio::time::sleep(Duration::from_millis(350)), move |_| Message::AdvancedDebounced(g))
            }
            Message::AdvancedDebounced(g) if g == self.generation => self.run_advanced(false),
            Message::AdvancedDebounced(_) => Task::none(),
            Message::QueryChanged(q) => {
                self.query = q;
                let show = self.go_to_browse();
                // Typing in the main box switches back to quick search.
                self.active_advanced = None;
                self.generation += 1;
                let g = self.generation;
                Task::batch([show, Task::perform(tokio::time::sleep(Duration::from_millis(220)), move |_| Message::Debounced(g))])
            }
            Message::ClearSearch => {
                let cleared = self.update(Message::QueryChanged(String::new()));
                Task::batch([cleared, iced::widget::operation::focus(SEARCH_ID)])
            }
            Message::Debounced(g) if g == self.generation => self.search(false),
            Message::Debounced(_) => Task::none(),
            Message::SubmitSearch => {
                self.active_advanced = None;
                self.search(false)
            }
            Message::SearchFor(q) => {
                self.query = q;
                let show = self.go_to_browse();
                self.active_advanced = None;
                self.generation += 1;
                Task::batch([show, self.search(false)])
            }
            Message::InstrumentPicked(o) => {
                self.settings.instrument = o.key.map(String::from);
                self.instrument = o;
                Task::batch([self.search(false), self.save_settings()])
            }
            Message::DifficultyPicked(o) => {
                self.settings.difficulty = o.key.map(String::from);
                self.difficulty = o;
                Task::batch([self.search(false), self.save_settings()])
            }
            Message::CheckNewCharts => self.check_new_charts(),
            Message::NewChartsChecked(Ok(page)) => {
                // Charts already loaded, counting older versions and ones held back to mix
                // with RhythmVerse by date.
                let mut seen: std::collections::HashSet<&str> =
                    self.versions.values().flatten().map(|c| c.md5.as_str()).collect();
                #[cfg(feature = "rhythmverse")]
                seen.extend(self.rv.encore_buffer.iter().map(|c| c.md5.as_str()));
                let new = page.data.iter().take(20).any(|c| !seen.contains(c.md5.as_str()));
                if new && self.list_idle() { self.search(false) } else { Task::none() }
            }
            Message::NewChartsChecked(Err(_)) => Task::none(),
            Message::SearchDone { generation, append, result } => {
                if generation != self.generation {
                    return Task::none();
                }
                self.loading = false;
                match result {
                    Ok(resp) => {
                        self.error = None;
                        self.found = resp.found;
                        let save = if append { Task::none() } else { self.clear_results_if_new() };
                        if self.fw_active() {
                            let rate = self.fw_take_page(resp.data);
                            return Task::batch([self.refresh_art_window(), save, rate]);
                        }
                        #[cfg(feature = "rhythmverse")]
                        if self.merging() {
                            self.rv_encore_page(resp.data);
                            return Task::batch([self.refresh_art_window(), save]);
                        }
                        let before = self.results.len();
                        self.ingest(resp.data);
                        self.encore_seen += (self.results.len() - before) as u64;
                        #[cfg(feature = "rhythmverse")]
                        self.rv_flush();
                        Task::batch([self.refresh_art_window(), save])
                    }
                    Err(e) => {
                        if append {
                            self.page -= 1;
                        }
                        self.error = Some(e);
                        // Stop waiting on Encore so RhythmVerse's results aren't held back.
                        #[cfg(feature = "rhythmverse")]
                        if self.merging() {
                            self.found = self.encore_seen;
                            self.rv_flush();
                        }
                        Task::none()
                    }
                }
            }
            Message::Scrolled(vp) => {
                // Roughly which result is on screen (works for every layout).
                let rel = vp.relative_offset().y;
                self.art_center = if rel.is_finite() { (rel * self.results.len() as f32) as usize } else { 0 };
                let art = self.refresh_art_window();
                if rel > 0.85 && !self.searching() && self.more_available() {
                    if self.fw_active() {
                        // Charts are still being checked, or another run of pages may follow.
                        self.fw_more();
                        if self.fw_pending() || self.encore_seen >= self.found {
                            return Task::batch([art, self.fw_pump()]);
                        }
                    }
                    if self.encore_seen < self.found {
                        return Task::batch([art, self.search(true)]);
                    }
                    #[cfg(feature = "rhythmverse")]
                    return Task::batch([art, self.rv_search(true)]);
                }
                art
            }
            Message::Select(i) if self.modifiers.control() || self.modifiers.shift() => {
                // Ctrl-click ticks one result, Shift-click a range; the open chart joins in.
                if self.checked.is_empty()
                    && let Some(s) = self.selected
                    && s != i
                {
                    self.checked.insert(s);
                }
                match self.anchor.or(self.selected) {
                    Some(a) if self.modifiers.shift() => {
                        self.checked.extend(a.min(i)..=a.max(i));
                    }
                    _ => {
                        if !self.checked.remove(&i) {
                            self.checked.insert(i);
                        }
                        self.anchor = Some(i);
                    }
                }
                self.list_rev += 1;
                Task::none()
            }
            // Clicking the selected chart again deselects it (and closes its preview).
            Message::Select(i) if self.selected == Some(i) => {
                self.selected = None;
                self.show_versions = false;
                self.confirm_delete = None;
                self.delete_error = None;
                self.close_preview()
            }
            Message::Select(i) => {
                self.selected = Some(i);
                self.anchor = Some(i);
                self.show_versions = false;
                self.confirm_delete = None;
                self.delete_error = None;
                // The preview lives in the sidebar, so it belongs to the selected chart only.
                let selected_md5 = self.results.get(i).map(|c| c.md5.clone());
                let close = if self.preview.as_ref().is_some_and(|p| Some(&p.md5) != selected_md5.as_ref()) {
                    self.close_preview()
                } else {
                    Task::none()
                };
                let md5 = self.results.get(i).and_then(|c| c.album_art_md5.clone());
                if let Some(m) = &md5 {
                    self.remember_full_art(m);
                }
                let icon = match self.results.get(i).cloned() {
                    Some(c) => self.load_icon(&c),
                    None => Task::none(),
                };
                Task::batch([close, self.ensure_full_art(md5.as_ref()), icon, self.load_board()])
            }
            Message::IconList(r) => {
                let Ok(list) = r else { return Task::none() };
                self.icon_list = Some(list);
                self.icon_version += 1;
                let mut tasks = vec![self.refresh_art_window()];
                if let Some(c) = self.selected.and_then(|i| self.results.get(i)).cloned() {
                    tasks.push(self.load_icon(&c));
                }
                Task::batch(tasks)
            }
            Message::IconLoaded(sha1, r) => {
                self.icons.insert(sha1, r.ok().map(image::Handle::from_bytes));
                self.icon_version += 1;
                Task::none()
            }
            Message::ArtCached(found) => {
                let mut shown = false;
                for (md5, c) in found {
                    // Skip covers whose rows scrolled away (or that loaded another way) meanwhile.
                    if !matches!(self.art.get(&md5), Some(Art::Loading)) || self.art_inflight.contains(&md5) {
                        continue;
                    }
                    match c {
                        art_cache::Cached::Thumb(t) => {
                            let thumb = image::Handle::from_rgba(t.width, t.height, t.rgba);
                            self.art.insert(md5, Art::Ready { thumb, full: None });
                            shown = true;
                        }
                        art_cache::Cached::Missing => {
                            self.art.insert(md5, Art::Failed);
                            shown = true;
                        }
                        art_cache::Cached::Miss => {
                            if !self.art_queue.contains(&md5) {
                                self.art_queue.push_back(md5);
                            }
                        }
                    }
                }
                let mut tasks = vec![self.pump_art()];
                if shown {
                    self.art_version += 1;
                    // The selected chart's big cover isn't cached; fetch it once its thumbnail is in.
                    let sel = self.selected.and_then(|i| self.results.get(i)).and_then(|c| c.album_art_md5.clone());
                    tasks.push(self.ensure_full_art(sel.as_ref()));
                }
                Task::batch(tasks)
            }
            Message::ArtLoaded(md5, r) => {
                self.art_inflight.remove(&md5);
                match r {
                    Ok((t, f)) => {
                        let art = Art::Ready {
                            thumb: image::Handle::from_rgba(t.width, t.height, t.rgba),
                            full: Some(image::Handle::from_bytes(f)),
                        };
                        self.art.insert(md5.clone(), art);
                        self.remember_full_art(&md5);
                    }
                    // The chart has no cover.
                    Err(e) if e == api::ART_MISSING => {
                        self.art.insert(md5.clone(), Art::Failed);
                    }
                    // A failed request: forget it, so it's tried again when the row is next shown.
                    Err(_) => {
                        self.art.remove(&md5);
                    }
                }
                self.art_version += 1;
                Task::batch([self.pump_art(), self.cover_loaded()])
            }

            Message::Download(i) => {
                let Some(chart) = self.results.get(i).cloned() else { return Task::none() };
                self.enqueue(chart, Vec::new());
                self.pump_downloads()
            }
            Message::Redownload(i) => {
                let Some(chart) = self.results.get(i).cloned() else { return Task::none() };
                self.confirm_delete = None;
                let paths = self.library_paths(&chart);
                self.enqueue(chart, paths);
                self.pump_downloads()
            }
            Message::DeleteChart(i) => {
                let Some(chart) = self.results.get(i).cloned() else { return Task::none() };
                self.delete_error = None;
                if self.confirm_delete.as_deref() != Some(chart.md5.as_str()) {
                    self.confirm_delete = Some(chart.md5.clone());
                    return self.disarm_later();
                }
                if self.too_soon() {
                    return Task::none();
                }
                self.confirm_delete = None;
                let paths = self.library_paths(&chart);
                let key = chart.library_key();
                let removed = paths.clone();
                Task::perform(library::recycle(paths), move |r| Message::Deleted(key.clone(), removed.clone(), r))
            }
            Message::Deleted(key, removed, r) => {
                match r {
                    Ok(()) => self.apply_library_change((key, None, removed)),
                    Err(e) => self.delete_error = Some(e),
                }
                Task::none()
            }
            Message::DownloadChecked => {
                let charts: Vec<_> = self.checked.iter().filter_map(|&i| self.results.get(i).cloned()).collect();
                for c in charts {
                    self.enqueue(c, Vec::new());
                }
                self.checked.clear();
                self.list_rev += 1;
                self.pump_downloads()
            }
            Message::ClearChecked => {
                self.checked.clear();
                self.list_rev += 1;
                Task::none()
            }
            Message::CheckUpdates => {
                self.update = UpdateState::Checking { manual: true };
                Task::batch([Task::perform(updater::check(), Message::UpdateChecked), self.check_fst()])
            }
            Message::ChFont(faces) => Task::batch(faces.into_iter().map(|f| iced::font::load(f).map(Message::ChFontLoaded))),
            Message::ChFontLoaded(r) => {
                if r.is_ok() {
                    ch_font::loaded();
                }
                Task::none()
            }
            Message::UpdateChecked(r) => {
                let manual = matches!(self.update, UpdateState::Checking { manual: true });
                self.update = match r {
                    Ok(Some(rel)) => UpdateState::Available(rel),
                    Ok(None) => UpdateState::UpToDate,
                    // A failed check on start isn't worth bothering anyone about.
                    Err(e) if manual => UpdateState::Failed(e),
                    Err(_) => UpdateState::Idle,
                };
                Task::none()
            }
            Message::InstallUpdate => {
                let UpdateState::Available(rel) = &self.update else { return Task::none() };
                let rel = rel.clone();
                self.update = UpdateState::Installing(rel.clone(), 0.0);
                Task::run(updater::install(rel), Message::UpdateEvent)
            }
            Message::UpdateEvent(e) => {
                match e {
                    updater::InstallEvent::Progress(p) => {
                        if let UpdateState::Installing(_, f) = &mut self.update {
                            *f = p;
                        }
                    }
                    updater::InstallEvent::Done(r) => {
                        let version = match &self.update {
                            UpdateState::Installing(rel, _) => rel.version.clone(),
                            _ => String::new(),
                        };
                        self.update = match r {
                            Ok(()) => UpdateState::Ready(version),
                            Err(e) => UpdateState::Failed(e),
                        };
                    }
                }
                Task::none()
            }
            // Settings are saved as they change, so there's nothing to flush first.
            Message::RestartForUpdate => updater::restart(),
            Message::ToggleTextColors(b) => {
                self.settings.text_colors = b;
                rich::set_enabled(b);
                self.list_rev += 1; // redraw the cached result rows
                self.save_settings()
            }
            Message::FretworkTiers(b) => {
                self.settings.fretwork_tiers = b;
                self.save_settings()
            }
            Message::ToggleFretwork(b) => {
                self.settings.show_fretwork = b;
                self.save_settings()
            }
            Message::BackdropPicked(b) => {
                self.settings.window_backdrop = b.key().into();
                self.save_settings()
            }
            Message::GlassTransparency(v) => {
                self.settings.glass_transparency = v;
                Task::none()
            }
            Message::SaveSettings => self.save_settings(),
            Message::ToggleChangelog => {
                self.show_changelog = !self.show_changelog;
                Task::none()
            }
            Message::ToggleCheckUpdates(b) => {
                self.settings.check_updates = b;
                self.save_settings()
            }
            Message::ToggleChecked(i) => {
                if !self.checked.remove(&i) {
                    self.checked.insert(i);
                }
                self.anchor = Some(i);
                self.list_rev += 1;
                Task::none()
            }
            Message::CheckAll(all) => {
                // Charts already in your library are left out.
                self.checked = if all {
                    self.results.iter().enumerate().filter(|(_, c)| !self.in_library(c)).map(|(i, _)| i).collect()
                } else {
                    BTreeSet::new()
                };
                self.list_rev += 1;
                Task::none()
            }
            Message::RetryDownload(id) => {
                if let Some(d) = self.downloads.iter_mut().find(|d| d.id == id) {
                    d.status = DlStatus::Queued;
                }
                self.pump_downloads()
            }
            Message::DlProgress(id, p) => {
                if let Some(d) = self.downloads.iter_mut().find(|d| d.id == id) {
                    match p {
                        download::Progress::Status(s) => {
                            if let DlStatus::Active { status, .. } = &mut d.status {
                                *status = s;
                            }
                        }
                        download::Progress::Bytes { done: n, total: t } => {
                            if let DlStatus::Active { status, done, total } = &mut d.status {
                                *done = n;
                                *total = t;
                                *status = "Downloading".into();
                            }
                        }
                        download::Progress::Finished(r) => {
                            d.handle = None;
                            d.status = match r {
                                Ok(p) => DlStatus::Done(p),
                                Err(e) => DlStatus::Failed(e),
                            };
                            let dest = match &d.status {
                                DlStatus::Done(p) => Some(p.clone()),
                                _ => None,
                            };
                            let (key, replace, title, is_pack) = (d.chart.library_key(), d.replace.clone(), d.title.clone(), d.pack.is_some());
                            self.batch_added |= dest.is_some();
                            if is_pack {
                                // A pack adds many charts: read the library again, then look for
                                // loose copies of its charts.
                                if let Some(d) = &dest {
                                    self.pack_dup_check.push(d.clone());
                                }
                                self.note_download(title, dest.clone());
                                if dest.is_some() {
                                    let task = Task::batch([self.scan_library(), self.pump_downloads()]);
                                    self.rescan_after_batch();
                                    return task;
                                }
                                let task = self.pump_downloads();
                                self.rescan_after_batch();
                                return task;
                            }
                            if let Some(dest) = &dest {
                                self.apply_library_change((key, Some(dest.clone()), replace));
                            }
                            self.note_download(title, dest);
                            let task = self.pump_downloads();
                            self.rescan_after_batch();
                            return task;
                        }
                    }
                }
                Task::none()
            }
            Message::CancelDownload(id) => {
                if let Some(pos) = self.downloads.iter().position(|d| d.id == id) {
                    if let Some(h) = self.downloads[pos].handle.take() {
                        h.abort();
                    }
                    self.downloads.remove(pos);
                }
                self.pump_downloads()
            }
            Message::ClearFinished => {
                self.downloads.retain(|d| matches!(d.status, DlStatus::Active { .. } | DlStatus::Queued));
                Task::none()
            }
            Message::OpenPreview(i) => {
                let Some(chart) = self.results.get(i).cloned().filter(|c| self.can_preview(c)) else { return Task::none() };
                if self.preview.as_ref().is_some_and(|p| p.md5 == chart.md5) {
                    return Task::none();
                }
                let save = self.close_preview();
                let local = self.library_copy(&chart);
                let (panel, task) = preview_panel::Panel::open(
                    chart,
                    self.instrument.key.map(String::from),
                    self.difficulty.key.map(String::from),
                    self.settings.download_videos,
                    local,
                );
                self.preview = Some(panel);
                self.screen = Screen::Browse;
                Task::batch([save, task.map(Message::Preview)])
            }
            Message::Preview(msg) => {
                let Some(panel) = self.preview.as_mut() else { return Task::none() };
                let (task, close) = panel.update(msg);
                if close {
                    return self.close_preview();
                }
                task.map(Message::Preview)
            }
            Message::ToggleDownloads => {
                self.show_downloads = !self.show_downloads;
                Task::none()
            }
            Message::RetryAllFailed => {
                for d in self.downloads.iter_mut().filter(|d| matches!(d.status, DlStatus::Failed(_))) {
                    d.status = DlStatus::Queued;
                }
                self.notices.failed = 0;
                self.pump_downloads()
            }
            Message::FileHovered => {
                self.drop_hover = true;
                Task::none()
            }
            Message::FilesHoveredLeft => {
                self.drop_hover = false;
                Task::none()
            }
            Message::FileDropped(path) => {
                self.drop_hover = false;
                let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().to_string());
                let Some(library) = self.settings.library_path.clone() else {
                    self.drop_notice = Some((false, format!("Couldn't install {name}: choose your Songs folder in Settings first.")));
                    return Task::none();
                };
                self.drops_running += 1;
                self.drop_notice = Some((true, format!("Installing {name}…")));
                let keep_video = self.settings.download_videos;
                // Packs go where the Packs page puts them.
                let packs = self.settings.pack_folder().unwrap_or_else(|| library.clone());
                Task::perform(drop_install::install(path, library, packs, keep_video), move |r| Message::DropInstalled(name.clone(), r))
            }
            Message::DropInstalled(name, r) => {
                self.drops_running = self.drops_running.saturating_sub(1);
                match r {
                    Ok(done) => {
                        let file_name = |p: &std::path::Path| p.file_name().map_or(name.clone(), |n| n.to_string_lossy().to_string());
                        let what = match done {
                            drop_install::Installed::Charts(c) if c.len() == 1 => file_name(&c[0]),
                            drop_install::Installed::Charts(c) => format!("{} charts from {name}", c.len()),
                            drop_install::Installed::Pack(dir, n) => format!("the pack {} ({n} charts)", file_name(&dir)),
                        };
                        self.drop_notice = Some((true, format!("Installed {what}")));
                        // The library and Browse's ✓ marks pick them up.
                        self.scan_library()
                    }
                    Err(e) => {
                        self.drop_notice = Some((false, e));
                        Task::none()
                    }
                }
            }
            Message::DismissDropNotice => {
                self.drop_notice = None;
                Task::none()
            }
            Message::DismissNotice(failed) => {
                if failed {
                    self.notices.failed = 0;
                } else {
                    self.notices.done = 0;
                }
                Task::none()
            }
            Message::NoticeTick => {
                let busy = self.downloads.iter().any(|d| matches!(d.status, DlStatus::Active { .. } | DlStatus::Queued));
                if !busy && self.notices.done_at.is_some_and(|t| t.elapsed().as_secs() >= NOTICE_SECS) {
                    self.notices.done = 0;
                }
                Task::none()
            }
            Message::ToggleRescanAfterDownloads(b) => {
                self.settings.rescan_ch_after_downloads = b;
                self.save_settings()
            }
            Message::ToggleFstConnect(b) => {
                self.settings.fst_connect = b;
                if !b {
                    self.fst_detected = false;
                    self.fst_rescan = None;
                } else {
                    self.fst_detected = fst::detected();
                }
                self.save_settings()
            }
            Message::FstCheck => {
                self.fst_detected = self.settings.fst_connect && fst::detected();
                Task::none()
            }
            Message::RescanCloneHero => {
                self.ask_clone_hero_rescan();
                Task::none()
            }
            Message::FstReleases(r) => {
                self.fst_releases = Some(r);
                Task::none()
            }
            Message::FstPick(c) => {
                self.fst_pick = Some(c.version);
                self.fst_install_result = None;
                Task::none()
            }
            Message::InstallFst => {
                let (Some(ch), Some(chosen)) = (ch_sprites::find_install(), self.fst_chosen().cloned()) else { return Task::none() };
                self.fst_installing = true;
                self.fst_install_result = None;
                Task::perform(fst::install(ch, chosen), Message::FstInstalled)
            }
            Message::UpdateFst => {
                let (Some(ch), Some(update)) = (ch_sprites::find_install(), self.fst_update().cloned()) else { return Task::none() };
                self.fst_installing = true;
                self.fst_install_result = None;
                Task::perform(fst::install(ch, update), Message::FstInstalled)
            }
            Message::RemoveFst => {
                let Some(ch) = ch_sprites::find_install() else { return Task::none() };
                if !self.fst_confirm_remove {
                    self.fst_confirm_remove = true;
                    return self.disarm_later();
                }
                if self.too_soon() {
                    return Task::none();
                }
                self.fst_confirm_remove = false;
                self.fst_installing = true;
                self.fst_install_result = None;
                Task::perform(fst::remove(ch), Message::FstInstalled)
            }
            Message::FstInstalled(r) => {
                self.fst_installing = false;
                self.fst_install_result = Some(r);
                self.read_fst_folder();
                Task::none()
            }
            Message::FstPoll => {
                let Some(r) = self.fst_rescan.as_mut().filter(|r| !r.state.finished()) else { return Task::none() };
                let status = r.status.as_deref().and_then(|p| fst::read_status(p, r.since));
                r.state = fst::advance(&r.state, status.as_ref());
                if !r.state.finished() && r.asked.elapsed() > fst::TIMEOUT {
                    r.state = fst::Rescan::Failed(match r.state {
                        fst::Rescan::Scanning => "Clone Hero is still scanning after a minute; it will finish on its own".into(),
                        _ => "Clone Hero didn't answer (is FST up to date?)".into(),
                    });
                }
                if r.state.finished() {
                    r.ended = Some(std::time::Instant::now());
                }
                Task::none()
            }
            Message::ToggleDownloadNotices(b) => {
                self.settings.download_notices = b;
                if !b {
                    self.notices = Notices::default();
                }
                self.save_settings()
            }
            Message::OpenPath(p) => {
                let _ = open::that_detached(p);
                Task::none()
            }

            Message::DrumTypePicked(o) => {
                self.settings.drum_type = o.key.map(String::from);
                self.drum_type = o;
                Task::batch([self.search(false), self.save_settings()])
            }
            Message::DrumsReviewedPicked(o) => {
                self.settings.drums_reviewed = o.key.is_some();
                self.drums_reviewed = o;
                Task::batch([self.search(false), self.save_settings()])
            }
            Message::WindowResized(size) => {
                self.win = size;
                title_bar::TitleBar::check_maximized().map(Message::TitleBar)
            }
            Message::TitleBar(m) => {
                // Truss waits for background work to finish after its window closes, so the
                // preview is stopped first.
                let stop = if matches!(m, title_bar::Msg::Close) {
                    self.fw_flush();
                    self.close_preview()
                } else {
                    Task::none()
                };
                Task::batch([stop, self.title_bar.update(m)])
            }
            Message::ModifiersChanged(m) => {
                self.modifiers = m;
                Task::none()
            }
            Message::PickVersion(i, v) => {
                let Some(cur) = self.results.get(i) else { return Task::none() };
                let Some(chart) = self.versions_of(cur).get(v).cloned() else { return Task::none() };
                let close = if self.preview.is_some() { self.close_preview() } else { Task::none() };
                let art = chart.album_art_md5.clone();
                self.results[i] = chart.clone();
                self.list_rev += 1;
                if let Some(m) = &art {
                    self.remember_full_art(m);
                }
                Task::batch([close, self.ensure_full_art(art.as_ref()), self.load_icon(&chart), self.load_board()])
            }
            Message::ToggleLeaderboard => {
                self.settings.show_leaderboard = !self.settings.show_leaderboard;
                Task::batch([self.load_board(), self.save_settings()])
            }
            Message::PickLeaderboard(inst, diff) => {
                self.board_pick = Some((inst, diff));
                self.load_board()
            }
            Message::LeaderboardLoaded(which, result) => {
                self.boards.insert(which, result);
                Task::none()
            }
            Message::HideSpedUp(b) => {
                self.settings.hide_sped_up = b;
                let watched = self.watch_page.selected().map(players::watch::key).filter(|_| self.screen == Screen::Watched);
                let board = match watched {
                    Some(k) => self.open_watch_details(k),
                    None => self.load_board(),
                };
                Task::batch([self.save_settings(), board])
            }
            Message::ShowPattern(p) => {
                let Some(md5) = self.current_chart().map(|c| c.md5.clone()) else { return Task::none() };
                let open = |app: &Self| app.preview.as_ref().is_some_and(|p| p.md5 == md5);
                if open(self) && self.preview.as_ref().is_some_and(|v| v.pattern() == Some(p)) {
                    return self.update(Message::Preview(preview_panel::Msg::ToggleLoop));
                }
                let library = self.screen == Screen::Library;
                let opening = match self.selected {
                    _ if open(self) => Task::none(),
                    _ if library => self.update(Message::OpenLocalPreview),
                    Some(i) => self.update(Message::OpenPreview(i)),
                    None => Task::none(),
                };
                if !open(self) {
                    return opening;
                }
                let show = self.preview.as_mut().map_or_else(Task::none, |v| v.show_pattern(p)).map(Message::Preview);
                // The preview is at the top, out of sight from the Patterns tab.
                let top = if library { iced::widget::operation::snap_to(LIB_DETAILS_ID, scrollable::RelativeOffset::START) } else { Task::none() };
                Task::batch([opening, show, top])
            }
            Message::FindScores(md5) => self.find_scores(md5),
            Message::OpenScore(s) => self.open_score(*s),
            Message::ScoreChart(id, found) => self.score_chart(id, found),
            Message::ScorePlace(id, place) => self.score_place(id, place),
            Message::OptimalFound(key, o) => self.optimal_found(key, o),
            Message::ScoreDrawn(id, n, picture) => {
                if let Some(c) = self.score_card.as_mut().filter(|c| c.score.score_id == id) {
                    c.drawn(n, picture);
                }
                Task::none()
            }
            Message::SaveScore => self.save_score(),
            Message::CopyScore => self.copy_score(),
            Message::ScoreNote(id, r) => {
                if let Some(c) = self.score_card.as_mut().filter(|c| c.score.score_id == id) {
                    c.note = r;
                }
                Task::none()
            }
            Message::CloseScore => {
                self.score_card = None;
                Task::none()
            }
            Message::FwRated(md5, result) => self.fw_rated(md5, result),
            Message::FwCacheLoaded(c) => self.fw_cache_loaded(c),
            Message::FcChecked(key, result) => self.fc_checked(key, result),
            Message::HashesFound(md5, result) => {
                let keep = if let Ok(cp) = &result { self.fw_keep(&md5, cp) } else { Task::none() };
                self.hashes.insert(md5, leaderboard::Hashes::Done(result));
                Task::batch([keep, self.load_board()])
            }
            Message::ToggleIssues => {
                self.show_issues = !self.show_issues;
                Task::none()
            }
            Message::ToggleVersions => {
                self.show_versions = !self.show_versions;
                Task::none()
            }
            Message::CopyText(s) => iced::clipboard::write(s),
            Message::OpenUrl(u) => {
                let _ = open::that_detached(u);
                Task::none()
            }
            #[cfg(feature = "rhythmverse")]
            Message::RvDone { generation, append, result } => {
                let clear = if !append && !self.loading && generation == self.generation && result.is_ok() {
                    self.clear_results_if_new()
                } else {
                    Task::none()
                };
                Task::batch([clear, self.rv_done(generation, append, result)])
            }
            #[cfg(feature = "rhythmverse")]
            Message::RvSync(e) => self.rv_sync_event(e),
            #[cfg(feature = "rhythmverse")]
            Message::RvSyncNow => self.rv_start_sync(),
            #[cfg(feature = "rhythmverse")]
            Message::RvRebuild => {
                if self.rv.syncing.is_some() {
                    return Task::none();
                }
                let _ = rv_catalog::reset();
                self.rv.catalog = rv_catalog::status();
                self.rv_start_sync()
            }
            #[cfg(feature = "rhythmverse")]
            Message::ToggleEncore(b) => {
                self.settings.source_encore = b;
                self.error = None;
                Task::batch([self.save_settings(), self.search(false)])
            }
            #[cfg(feature = "rhythmverse")]
            Message::ToggleRhythmVerse(b) => {
                self.settings.source_rhythmverse = b;
                self.error = None;
                let sync = if b { self.rv_auto_sync() } else { Task::none() };
                Task::batch([self.save_settings(), self.search(false), sync])
            }
            Message::LibraryScan(library::ScanEvent::Found(n)) => {
                self.library_scan_found = n;
                Task::none()
            }
            Message::LibraryScan(library::ScanEvent::Cached(lib)) => {
                if !self.library_scanning || !self.catalog.is_empty() {
                    return Task::none();
                }
                let lib = Arc::unwrap_or_clone(lib);
                self.library_scan_expected = Some(lib.charts);
                self.library_charts = lib.charts;
                self.library = lib.keys;
                self.library_hashes = lib.hashes;
                self.library_songs = lib.songs;
                self.catalog = lib.catalog;
                self.catalog_rev += 1;
                // Downloads and deletions since start-up are replayed onto the cached library.
                // (Each is recorded again for the scan's result.)
                for change in std::mem::take(&mut self.library_changes) {
                    self.apply_library_change(change);
                }
                self.list_rev += 1;
                self.refresh_pages();
                Task::none()
            }
            Message::LibraryScan(library::ScanEvent::Done(lib)) => {
                self.library_scan_handle = None;
                self.library_scanning = false;
                self.catalog_stale = false;
                let lib = Arc::unwrap_or_clone(lib);
                self.library_charts = lib.charts;
                self.library = lib.keys;
                self.library_hashes = lib.hashes;
                self.library_songs = lib.songs;
                self.local_tracks.lock().unwrap_or_else(|e| e.into_inner()).clear();
                self.catalog = lib.catalog;
                self.catalog_rev += 1;
                self.list_rev += 1;
                // Downloads and deletions that finished during the scan may be missing from it.
                for (key, added, removed) in std::mem::take(&mut self.library_changes) {
                    if added.as_ref().is_some_and(|p| !p.exists()) || removed.iter().any(|p| p.exists() && Some(p) != added.as_ref()) {
                        continue; // undone since (or the scan already saw it)
                    }
                    let entry = self.library.get(&key);
                    let has = |e: &Vec<library::LibPath>, p: &PathBuf| e.iter().any(|x| &**x == p.as_path());
                    let seen = added.as_ref().is_none_or(|p| entry.is_some_and(|e| has(e, p)))
                        && removed.iter().all(|p| entry.is_none_or(|e| !has(e, p)));
                    if !seen {
                        self.apply_library_change((key, added, removed));
                    }
                }
                self.refresh_pages();
                let dup_check = if self.pack_dup_check.is_empty() { Task::none() } else {
                    let packs = std::mem::take(&mut self.pack_dup_check);
                    self.find_pack_duplicates(Some(packs))
                };
                let weak = self.screen == Screen::Stats && self.weak_page.shown;
                let rate = if self.screen == Screen::Library || weak || self.library_tiers.is_some() { self.rate_library() } else { Task::none() };
                let local = if self.screen == Screen::Library || self.local_scores.is_some() { self.read_local_scores() } else { Task::none() };
                self.replays_reading = true;
                let replays = Task::perform(replays::import(self.catalog.clone()), Message::ReplaysRead);
                let dup_check = Task::batch([dup_check, rate, local, replays]);
                if matches!(self.screen, Screen::Library | Screen::Tools) || !self.lyrics_map.is_empty() {
                    return Task::batch([dup_check, self.scan_lyrics()]);
                }
                dup_check
            }
            Message::LyricsScanned(map) => {
                self.lyrics_scanning = false;
                self.lyrics_map = map;
                self.refresh_pages();
                Task::none()
            }
            Message::AccountName(id, Ok(name)) => {
                if let Some(a) = self.settings.ch_accounts.iter_mut().find(|a| a.0 == id) {
                    a.1 = name;
                }
                self.save_settings()
            }
            Message::AccountName(_, Err(_)) => Task::none(),
            Message::LibraryRating(library_fretwork::Event::Progress(done, total)) => {
                self.tiers_progress = Some((done, total));
                Task::none()
            }
            Message::LibraryRating(library_fretwork::Event::Kept(t, p)) => {
                if self.library_tiers.is_none() {
                    self.library_tiers = Some(t);
                    self.library_patterns = Some(p);
                    self.refresh_pages();
                }
                Task::none()
            }
            Message::LibraryRating(library_fretwork::Event::Done(t, p)) => {
                self.tiers_progress = None;
                self.library_tiers = Some(t);
                self.library_patterns = Some(p);
                self.refresh_pages();
                // Charts that arrived meanwhile.
                self.rate_library()
            }
            Message::PickAccount(c) => {
                self.settings.ch_account = Some(c.id);
                let watch = self.watch_page.start(Some(c.id)).map(Message::Watch);
                self.my_scores = scores::kept(c.id).map(Arc::new);
                self.scores_error = None;
                self.refresh_pages();
                self.scores_asked = Some(std::time::Instant::now());
                Task::batch([self.save_settings(), watch, Task::perform(scores::fetch(c.id), move |r| Message::ScoresFetched(c.id, r.map(Arc::new)))])
            }
            // Scores for an account that's no longer the one shown (picked away from meanwhile).
            Message::ScoresFetched(id, _) if Some(id) != self.score_account() => Task::none(),
            Message::ScoresFetched(_, r) => {
                match r {
                    Ok(s) => {
                        self.my_scores = Some(s);
                        self.scores_error = None;
                    }
                    Err(e) => self.scores_error = Some(e),
                }
                self.refresh_pages();
                Task::none()
            }
            Message::LocalScores(rev, r) => {
                self.local_scores_busy = false;
                if let Some((stamp, s)) = r {
                    self.local_scores = Some(s);
                    self.local_scores_for = Some((rev, stamp));
                    self.refresh_pages();
                }
                // The library was read again meanwhile: its new charts' too.
                if rev != self.catalog_rev { self.read_local_scores() } else { Task::none() }
            }
            Message::LibraryPage(m) => {
                let mut page = std::mem::take(&mut self.library_page);
                let out = page.update(m, &self.library_ctx());
                let scroll: Task<Message> = page.scroll_task();
                self.library_page = page;
                let task = match out {
                    library_ui::Out::None => Task::none(),
                    library_ui::Out::NearFc(n) => {
                        self.settings.near_fc_misses = n;
                        self.refresh_pages();
                        self.save_settings()
                    }
                    library_ui::Out::Sorted(key) => {
                        self.settings.library_sort = key;
                        self.save_settings()
                    }
                    library_ui::Out::Rescan => {
                        self.lyrics_map.clear();
                        self.scan_full = true;
                        self.scan_library()
                    }
                    library_ui::Out::RescanCloneHero => {
                        self.ask_clone_hero_rescan();
                        Task::none()
                    }
                    library_ui::Out::Expanded(c) => self.open_library_details(c),
                    library_ui::Out::FindPackDuplicates => {
                        self.library_busy = true;
                        self.library_notice = Some("Comparing your loose charts with your packs' copies…".into());
                        self.find_pack_duplicates(None)
                    }
                    library_ui::Out::RemoveVideos => {
                        self.library_busy = true;
                        self.library_notice = Some("Moving video backgrounds to the Recycle Bin…".into());
                        let files = library_tools::video_files(&self.catalog);
                        let n = files.len();
                        Task::perform(library::recycle(files), move |r| Message::VideosRemoved(r.map(|_| n)))
                    }
                    library_ui::Out::Delete(paths) => {
                        // Only charts inside the library folders can be removed (to the Recycle Bin).
                        let roots = self.settings.scan_folders();
                        let ok: Vec<PathBuf> = paths.into_iter().filter(|p| library::is_deletable_chart(p, &roots)).collect();
                        Task::perform(library::recycle(ok), Message::LibraryDeleted)
                    }
                };
                Task::batch([task, scroll])
            }
            Message::DisarmDelete(n) => {
                if n == self.delete_armed {
                    self.confirm_delete = None;
                    self.lib_confirm_delete = None;
                    self.fst_confirm_remove = false;
                }
                Task::none()
            }
            Message::DeleteLibraryChart => {
                let Some(d) = self.lib_details.as_ref() else { return Task::none() };
                let path = d.path.clone();
                if self.lib_confirm_delete.as_ref() != Some(&path) {
                    self.lib_confirm_delete = Some(path);
                    return self.disarm_later();
                }
                if self.too_soon() {
                    return Task::none();
                }
                self.lib_confirm_delete = None;
                self.lib_more = false;
                // Its files can't be moved while the preview is playing them.
                let md5 = d.chart.as_ref().map(|c| c.md5.clone());
                let close = if self.preview.is_some() && self.preview.as_ref().map(|p| Some(p.md5.clone())) == Some(md5) {
                    self.close_preview()
                } else {
                    Task::none()
                };
                // Only charts inside the library folders can be removed (to the Recycle Bin).
                let roots = self.settings.scan_folders();
                let ok: Vec<PathBuf> = [path].into_iter().filter(|p| library::is_deletable_chart(p, &roots)).collect();
                Task::batch([close, Task::perform(library::recycle(ok), Message::LibraryDeleted)])
            }
            Message::LibraryTab(t) => {
                self.lib_tab = t;
                Task::batch([self.load_runs(), self.load_board()])
            }
            Message::RunsLoaded(key, r) => {
                self.runs_loaded(key, r);
                Task::none()
            }
            Message::LocalPart(p) => {
                self.local_part = Some(p);
                Task::none()
            }
            Message::LibraryMore => {
                self.lib_more = !self.lib_more;
                Task::none()
            }
            Message::ReplaysRead(None) => {
                self.replays_reading = false;
                self.refresh_weak()
            }
            Message::ReplaysRead(Some(p)) => {
                self.replays_reading = false;
                self.update(Message::SectionPlays(p))
            }
            Message::SectionPlays(p) => {
                self.section_plays = p;
                let path = self.path_plays();
                // (For what was played last.)
                self.refresh_pages();
                Task::batch([path, self.refresh_weak()])
            }
            Message::Weak(weak::Msg::Open(path, pattern)) => {
                let Some(i) = self.catalog.iter().position(|c| c.path == path) else { return Task::none() };
                self.lib_pattern = Some((path, pattern));
                let screen = self.update(Message::ShowScreen(Screen::Library));
                let open = self.update(Message::LibraryPage(library_ui::Msg::Expand(i)));
                let tab = self.update(Message::LibraryTab(LibTab::Patterns));
                // It may be open already.
                Task::batch([screen, open, tab, self.show_lib_pattern()])
            }
            Message::Weak(weak::Msg::Name(name)) => {
                self.settings.weak_names = self.weak_page.switched(&self.settings.weak_names, name);
                Task::batch([self.save_settings(), self.refresh_weak()])
            }
            Message::Weak(m) => {
                let rate = if matches!(m, weak::Msg::Show(true)) { self.rate_for_weak() } else { Task::none() };
                let mut page = std::mem::take(&mut self.weak_page);
                let task = page.update(m, &self.weak_ctx());
                self.weak_page = page;
                Task::batch([rate, task.map(Message::Weak)])
            }
            Message::Sections(m) => {
                self.sections_view.update(m);
                Task::none()
            }
            Message::LibraryDetails(path, chart, art, found, md5) => {
                let Some(d) = self.lib_details.as_mut().filter(|d| d.path == path) else { return Task::none() };
                d.chart = Some(chart);
                d.art = art;
                (d.patterns, d.starts) = found;
                d.notes_md5 = md5;
                Task::batch([self.load_runs(), self.load_board(), self.show_lib_pattern()])
            }
            Message::LibraryGraphInstrument(i) => {
                self.lib_graph_inst = Some(i);
                Task::none()
            }
            Message::OpenLocalPreview => {
                let Some(chart) = self.lib_details.as_ref().and_then(|d| d.chart.clone()) else { return Task::none() };
                if self.preview.as_ref().is_some_and(|p| p.md5 == chart.md5) {
                    return Task::none();
                }
                let save = self.close_preview();
                let local = library::local_path(&chart);
                let (panel, task) = preview_panel::Panel::open(
                    chart,
                    self.instrument.key.map(String::from),
                    self.difficulty.key.map(String::from),
                    self.settings.download_videos,
                    local,
                );
                self.preview = Some(panel);
                Task::batch([save, task.map(Message::Preview)])
            }
            Message::GameCharts(dir, r) => {
                match r {
                    Ok((charts, gone)) => {
                        let mut n = 0;
                        for c in charts {
                            if !self.in_library(&c) {
                                self.enqueue_into(c, dir.clone());
                                n += 1;
                            }
                        }
                        let mut note = format!("Added {n} charts to the download queue.");
                        if gone > 0 {
                            note.push_str(&format!(" {gone} are no longer on Chorus (replaced or removed); the archive download still has them."));
                        }
                        self.packs_page.set_install_note(Some(note));
                        self.pump_downloads()
                    }
                    Err(e) => {
                        self.packs_page.set_install_note(Some(format!("Couldn't look up the charts on Chorus: {e}")));
                        Task::none()
                    }
                }
            }
            Message::PatchDone(url, r) => {
                let note = r.unwrap_or_else(|e| format!("Couldn't apply or revert the patch: {e}"));
                self.packs_page.patch_done(&url, note);
                Task::none()
            }
            Message::PackDuplicates(dups, pack) => {
                self.library_busy = false;
                if dups.is_empty() {
                    if pack.is_none() {
                        self.library_notice = Some("No loose charts match a pack's copy exactly.".into());
                    }
                    return Task::none();
                }
                self.library_notice = None;
                let keep = vec![true; dups.len()];
                self.merge_offer = Some(MergeOffer { dups, keep, pack, confirm: false });
                Task::none()
            }
            Message::MergeToggle(i) => {
                if let Some(o) = &mut self.merge_offer
                    && let Some(k) = o.keep.get_mut(i)
                {
                    *k = !*k;
                    o.confirm = false;
                }
                Task::none()
            }
            Message::MergeCancel => {
                self.merge_offer = None;
                Task::none()
            }
            Message::MergeConfirm => {
                let Some(o) = &mut self.merge_offer else { return Task::none() };
                if !o.confirm {
                    o.confirm = true;
                    return Task::none();
                }
                let o = self.merge_offer.take().unwrap();
                let roots = self.settings.scan_folders();
                let paths: Vec<PathBuf> = o
                    .dups
                    .iter()
                    .zip(&o.keep)
                    .filter(|(d, k)| **k && d.pack.exists() && library::is_deletable_chart(&d.loose, &roots))
                    .map(|(d, _)| d.loose.clone())
                    .collect();
                self.library_notice = Some(format!("Moved {} loose copies to the Recycle Bin; the pack copies stay.", paths.len()));
                Task::perform(library::recycle(paths), Message::LibraryDeleted)
            }
            Message::VideosRemoved(r) => {
                self.library_busy = false;
                match r {
                    Ok(n) => {
                        let sng = library_tools::video_counts(&self.catalog).1;
                        let mut s = format!("Moved {n} video files to the Recycle Bin.");
                        if sng > 0 {
                            s.push_str(&format!(" {sng} .sng charts keep theirs (the video is inside the file)."));
                        }
                        self.library_notice = Some(s);
                    }
                    Err(e) => self.library_error = Some(e),
                }
                self.scan_library()
            }
            Message::LibraryDeleted(r) => {
                self.library_error = r.err();
                self.scan_library()
            }
            Message::PacksPage(m) => {
                let lists = matches!(m, packs::Msg::Index(_) | packs::Msg::Sources(_));
                let (task, out) = self.packs_page.update(m);
                let task = task.map(Message::PacksPage);
                if lists {
                    self.refresh_packs();
                }
                match out {
                    packs::Out::None => task,
                    packs::Out::Download(job) => {
                        self.enqueue_pack(job);
                        Task::batch([task, self.pump_downloads()])
                    }
                    packs::Out::InstallCharts(folder, list) => {
                        let Some(base) = self.settings.pack_folder() else {
                            self.packs_page.set_install_note(Some("No songs folder set. Choose one in Settings.".into()));
                            return task;
                        };
                        let dir = base.join(&folder);
                        if let Err(e) = std::fs::create_dir_all(&dir) {
                            self.packs_page.set_install_note(Some(format!("Cannot write to library: {e}")));
                            return task;
                        }
                        self.packs_page.set_install_note(Some(format!("Looking up {} charts...", list.len())));
                        Task::batch([task, Task::perform(game_sources::resolve(list), move |r| Message::GameCharts(dir.clone(), r))])
                    }
                    packs::Out::ApplyPatch(url, game) => {
                        let lib = patches::Library {
                            charts: self.library.iter().flat_map(|(k, ps)| ps.iter().map(move |p| (k.clone(), p.to_path_buf()))).collect(),
                            game_prefix: self
                                .settings
                                .pack_folder()
                                .map(|b| b.join(game_setlists::folder(&game, game_setlists::MAIN))),
                            official: self.packs_page.game_source_keys(&game),
                        };
                        let u = url.clone();
                        Task::batch([
                            task,
                            Task::perform(patches::apply(url, game, lib), move |r| Message::PatchDone(u.clone(), r.map(|rep| rep.message()))),
                        ])
                    }
                    packs::Out::RevertPatch(url) => {
                        let u = url.clone();
                        Task::batch([task, Task::perform(patches::revert(url), move |r| Message::PatchDone(u.clone(), r))])
                    }
                }
            }
            Message::Watch(m) => {
                let select = if let players::watch::Msg::Select(k) = &m { Some(k.clone()) } else { None };
                let task = self.watch_page.update(m).map(Message::Watch);
                match select {
                    Some(k) => Task::batch([task, self.open_watch_details(k)]),
                    None => task,
                }
            }
            Message::WatchLocal(k, found) => {
                if self.watch_chart.as_ref().is_some_and(|(have, _)| *have == k) {
                    self.watch_pending.1 = false;
                }
                self.watch_local = found.map(|(chart, art)| (k, chart, art));
                self.cover_loaded()
            }
            Message::WatchChart(k, chart) => {
                if self.watch_chart.as_ref().is_some_and(|(have, _)| *have == k) {
                    self.watch_pending.0 = false;
                }
                let art = chart.as_ref().and_then(|c| c.album_art_md5.clone());
                self.watch_chart = Some((k, chart));
                self.ensure_full_art(art.as_ref())
            }
            Message::ToolsPage(tools_ui::Msg::Players(players::Msg::CardFound(s))) => self.open_players_score(*s),
            Message::ToolsPage(m) => {
                let mut page = std::mem::take(&mut self.tools_page);
                let (task, out) = page.update(m, &self.tools_ctx());
                self.tools_page = page;
                let task = task.map(Message::ToolsPage);
                let extra = match out {
                    tools_ui::Out::None => Task::none(),
                    tools_ui::Out::Rescan => {
                        self.scan_full = true;
                        self.scan_library()
                    }
                    tools_ui::Out::Open(p) => {
                        let _ = open::that_detached(p);
                        Task::none()
                    }
                    tools_ui::Out::SetIssuePaths(a, b) => {
                        self.settings.issue_scan_path = a;
                        self.settings.spreadsheet_output_path = b;
                        self.save_settings()
                    }
                    tools_ui::Out::Pathing(keep) => {
                        match keep {
                            path_ui::Keep::Version(v) => self.settings.keep_chopt(v),
                            path_ui::Keep::Opacity(v) => self.settings.chopt_activation_opacity = v,
                            path_ui::Keep::Folder(f) => self.settings.path_image_folder = f,
                            path_ui::Keep::Name(n) => self.settings.path_image_name = n,
                        }
                        self.save_settings()
                    }
                    tools_ui::Out::Theme(o) => self.custom_theme_change(o),
                };
                Task::batch([task, extra])
            }
            Message::RescanLibrary => {
                self.scan_full = true;
                self.scan_library()
            }
            Message::AddLibraryFolder => Task::perform(
                async {
                    rfd::AsyncFileDialog::new()
                        .set_title("Add a songs folder")
                        .pick_folder()
                        .await
                        .map(|h| h.path().to_path_buf())
                },
                Message::LibraryFolderAdded,
            ),
            Message::LibraryFolderAdded(Some(p)) => {
                if !self.settings.all_library_folders().contains(&p) {
                    if self.settings.library_path.is_none() {
                        self.settings.library_path = Some(p);
                    } else {
                        self.settings.extra_library_folders.push(p);
                    }
                }
                Task::batch([self.save_settings(), self.scan_library()])
            }
            Message::LibraryFolderAdded(None) => Task::none(),
            Message::SetupUseSongs(p) => {
                self.settings.library_path = Some(p);
                Task::batch([self.save_settings(), self.scan_library()])
            }
            Message::SetupDone => {
                self.setup_open = false;
                self.settings.setup_seen = SETUP_VERSION;
                if self.settings.library_path.is_some() && self.screen == Screen::Settings {
                    self.screen = Screen::Browse;
                }
                self.save_settings()
            }
            Message::PickIssueFolder(sheet) => Task::perform(
                async move {
                    let title = if sheet { "Where the issue scanner saves its spreadsheet" } else { "Folder the issue scanner checks" };
                    rfd::AsyncFileDialog::new().set_title(title).pick_folder().await.map(|h| h.path().to_path_buf())
                },
                move |p| Message::IssueFolderPicked(sheet, p),
            ),
            Message::IssueFolderPicked(_, None) => Task::none(),
            Message::IssueFolderPicked(sheet, Some(p)) => {
                if sheet {
                    self.settings.spreadsheet_output_path = Some(p);
                } else {
                    self.settings.issue_scan_path = Some(p);
                }
                self.save_settings()
            }
            Message::PickPackFolder => Task::perform(
                async {
                    rfd::AsyncFileDialog::new()
                        .set_title("Choose where packs are downloaded")
                        .pick_folder()
                        .await
                        .map(|h| h.path().to_path_buf())
                },
                Message::PackFolderPicked,
            ),
            Message::PackFolderPicked(p) => {
                let Some(p) = p else { return Task::none() };
                self.set_pack_folder(Some(p))
            }
            Message::ClearPackFolder => self.set_pack_folder(None),
            Message::RemoveLibraryFolder(idx) => {
                if idx == 0 {
                    self.settings.library_path = if self.settings.extra_library_folders.is_empty() {
                        None
                    } else {
                        Some(self.settings.extra_library_folders.remove(0))
                    };
                } else if idx - 1 < self.settings.extra_library_folders.len() {
                    self.settings.extra_library_folders.remove(idx - 1);
                }
                Task::batch([self.save_settings(), self.scan_library()])
            }
            Message::MakeDefaultLibrary(idx) => {
                if idx > 0 && idx - 1 < self.settings.extra_library_folders.len() {
                    let new_default = self.settings.extra_library_folders.remove(idx - 1);
                    if let Some(old) = self.settings.library_path.replace(new_default) {
                        self.settings.extra_library_folders.insert(0, old);
                    }
                }
                self.save_settings()
            }
            Message::LibraryPath => {
                let Some(c) = self.lib_details.as_ref().map(|d| d.local.clone()) else { return Task::none() };
                let show = self.update(Message::ShowScreen(Screen::Tools));
                let tab = self.update(Message::ToolsPage(tools_ui::Msg::Tab(tools_ui::Tab::Paths)));
                let open = self.update(Message::ToolsPage(tools_ui::Msg::Paths(path_ui::Msg::Find(c))));
                Task::batch([show, tab, open])
            }
            Message::ShowScreen(s) => {
                let changed = s != self.screen;
                if changed && self.screen == Screen::Tools {
                    self.tools_page.hidden();
                }
                let mut tasks = Vec::new();
                // Leaving Watched: the changes shown there count as seen.
                if changed && self.screen == Screen::Watched {
                    tasks.push(self.watch_page.left().map(Message::Watch));
                }
                if changed && s == Screen::Watched {
                    tasks.push(self.watch_page.start(self.score_account()).map(Message::Watch));
                }
                self.screen = s;
                // A preview belongs to the tab it was started on: changing tabs stops it.
                if changed && self.preview.is_some() {
                    tasks.push(self.close_preview());
                }
                if s == Screen::Packs {
                    self.refresh_packs();
                    tasks.push(self.packs_page.opened().map(Message::PacksPage));
                }
                if s == Screen::Settings {
                    self.read_fst_folder();
                    if !matches!(self.fst_releases, Some(Ok(_))) && self.fst_installed.is_some() {
                        tasks.push(Task::perform(fst::releases(), Message::FstReleases));
                    }
                }
                if changed && s == Screen::Tools {
                    self.read_fst_folder();
                    tasks.push(self.path_plays());
                    tasks.push(self.tools_page.shown().map(Message::ToolsPage));
                }
                if changed && s == Screen::Stats {
                    self.read_fst_folder();
                    self.fst_detected = self.settings.fst_connect && fst::detected();
                    self.weak_page.shown &= self.has_fst();
                    tasks.push(self.tools_page.stats_shown(self.score_account()).map(Message::ToolsPage));
                    tasks.push(self.refresh_weak());
                    if self.weak_page.shown {
                        tasks.push(self.rate_for_weak());
                    }
                }
                if s == Screen::Library {
                    tasks.push(self.fetch_scores());
                    if !self.library_scanning {
                        tasks.push(self.rate_library());
                    }
                    if self.catalog_stale && !self.library_scanning {
                        tasks.push(self.scan_library());
                    } else if self.lyrics_map.is_empty() {
                        tasks.push(self.scan_lyrics());
                    }
                }
                Task::batch(tasks)
            }
            Message::FolderTemplateChanged(s) => {
                self.settings.chart_folder_name = s;
                self.save_settings()
            }
            Message::ToggleSng(b) => {
                self.settings.is_sng = b;
                self.save_settings()
            }
            Message::ToggleVideos(b) => {
                self.settings.download_videos = b;
                self.save_settings()
            }
            Message::FpsPicked(f) => {
                self.settings.preview_fps = f.0;
                self.save_settings()
            }
            Message::PreviewNoteSpeed(v) => {
                let (lo, hi, _) = preview::NOTE_SPEED_RANGE;
                self.settings.preview_note_speed = Some(v.clamp(lo, hi));
                self.save_settings()
            }
            Message::PreviewHighwayLength(v) => {
                let (lo, hi, _) = preview::HIGHWAY_LENGTH_RANGE;
                self.settings.preview_highway_length = Some(v.clamp(lo, hi));
                self.save_settings()
            }
            Message::PreviewSpeedFromProfile => {
                self.settings.preview_note_speed = None;
                self.settings.preview_highway_length = None;
                self.save_settings()
            }
            Message::PreviewProfilePicked(c) => {
                self.settings.preview_color_profile = c.0;
                self.save_settings()
            }
            Message::PickChFolder => Task::perform(
                async { rfd::AsyncFileDialog::new().set_title("Clone Hero's folder").pick_folder().await.map(|h| h.path().to_path_buf()) },
                Message::ChFolderPicked,
            ),
            Message::ChFolderPicked(Some(p)) => {
                self.settings.ch_folder = Some(p);
                self.save_settings()
            }
            Message::ChFolderPicked(None) => Task::none(),
            Message::ChFolderAuto => {
                self.settings.ch_folder = None;
                self.save_settings()
            }
            Message::LayoutPicked(l) => {
                let old_px = self.thumb_px();
                self.ui = l;
                self.settings.layout = l.key().to_string();
                let mut tasks = vec![self.save_settings()];
                if self.thumb_px() != old_px {
                    // Thumbnails are decoded at a layout-specific size; reload them.
                    self.art.clear();
                    self.art_queue.clear();
                    self.full_art_lru.clear();
                    self.art_version += 1;
                    tasks.push(self.refresh_art_window());
                    let sel = self.selected.and_then(|i| self.results.get(i)).and_then(|c| c.album_art_md5.clone());
                    tasks.push(self.load_art(sel.as_ref()));
                }
                Task::batch(tasks)
            }
            Message::ThemePicked(t) => {
                self.settings.theme = t.0.to_string();
                let icon = match app_icon(&t.0) {
                    Some(icon) => iced::window::oldest().and_then(move |id| iced::window::set_icon(id, icon.clone())),
                    None => Task::none(),
                };
                let pin = pin_icon_task(&t.0);
                self.title_bar.set_icon(app_icon_rgba(&t.0));
                self.theme = t.0;
                Task::batch([self.save_settings(), icon, pin, self.backdrop_task()])
            }
            Message::PinIconDone => Task::none(),
            Message::AutoScroll => {
                if self.screen != Screen::Browse {
                    return Task::none();
                }
                iced::widget::operation::scroll_by(RESULTS_LIST, iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: 300.0 })
            }
            Message::Saved(r) => {
                if let Err(e) = r {
                    self.error = Some(format!("Failed to save settings: {e}"));
                }
                Task::none()
            }
        }
    }

    // ---------- View ----------

    /// Looks for loose charts whose notes match a pack's copy exactly; with `only`, just copies
    /// of the charts in those (newly downloaded) pack folders.
    fn find_pack_duplicates(&self, only: Option<Vec<PathBuf>>) -> Task<Message> {
        let catalog = self.catalog.clone();
        let roots = self.settings.scan_folders();
        let label = only.as_ref().map(|ps| {
            ps.iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).collect::<Vec<_>>().join(", ")
        });
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let mut d = library_tools::find_pack_duplicates(&catalog, &roots);
                    if let Some(only) = &only {
                        d.retain(|x| only.iter().any(|p| x.pack.starts_with(p)));
                    }
                    d
                })
                .await
                .unwrap_or_default()
            },
            move |d| Message::PackDuplicates(d, label.clone()),
        )
    }

    /// The list of loose copies to remove, shown above the Library or Packs page.
    fn view_merge_offer(&self) -> Option<Element<'_, Message>> {
        let o = self.merge_offer.as_ref()?;
        let muted = |t: &Theme| text::Style { color: Some(style::muted(t)) };
        let n = o.keep.iter().filter(|k| **k).count();
        let title = match &o.pack {
            Some(p) => format!("{} charts from {p} were already in your library outside the pack", o.dups.len()),
            None => format!("{} loose charts are also in a pack", o.dups.len()),
        };
        let rows = o.dups.iter().enumerate().fold(column![].spacing(4), |col, (i, d)| {
            let short = |p: &std::path::Path| {
                let parts: Vec<String> = p.components().rev().take(3).map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
                parts.into_iter().rev().collect::<Vec<_>>().join("\\")
            };
            col.push(
                row![
                    button(text(if o.keep[i] { "☑" } else { "☐" }).size(14)).padding(0).style(button::text).on_press(Message::MergeToggle(i)),
                    column![
                        text(format!("{} - {} ({})", d.artist, d.name, d.charter)).size(13),
                        text(format!("Remove: …\\{}", short(&d.loose))).size(11).style(muted),
                        text(format!("Keep: …\\{}", short(&d.pack))).size(11).style(muted),
                    ]
                    .spacing(1),
                ]
                .spacing(8)
                .align_y(Alignment::Start),
            )
        });
        let confirm = button(
            text(if o.confirm { format!("Confirm: remove {n} loose copies") } else { format!("Remove {n} loose copies") }).size(13),
        )
        .padding([6, 12])
        .style(move |t: &Theme, s| if o.confirm { button::danger(t, s) } else { button::primary(t, s) })
        .on_press_maybe((n > 0).then_some(Message::MergeConfirm));
        let panel = column![
            text(title).size(15),
            text("Their notes match the pack's copies exactly, track for track. Only charts sitting straight in your songs folder are listed; nothing inside a pack or other folder is ever removed. Removed copies go to the Recycle Bin.")
                .size(12)
                .style(muted),
            container(scrollable(rows).height(Length::Shrink)).max_height(220),
            row![confirm, button(text("Keep both").size(13)).padding([6, 12]).style(style::secondary).on_press(Message::MergeCancel)]
                .spacing(8),
        ]
        .spacing(8);
        Some(
            container(panel)
                .padding(12)
                .width(Length::Fill)
                .style(|t: &Theme| container::Style {
                    background: Some(style::weakest(t).into()),
                    border: Border { color: style::accent(t), width: 1.0, radius: 6.0.into() },
                    ..Default::default()
                })
                .into(),
        )
    }

    fn view(&self) -> Element<'_, Message> {
        let page = column![self.title_bar.view(self.view_tabs(), Message::TitleBar), self.view_page()].into();
        self.title_bar.frame(page, Message::TitleBar)
    }

    fn view_page(&self) -> Element<'_, Message> {
        if self.setup_open {
            return self.view_setup();
        }
        let body = match self.screen {
            Screen::Browse => self.view_browse(),
            Screen::Settings => self.view_settings(),
            Screen::Library => self.library_page.view(&self.library_ctx(), self.win.width, self.update_button(), self.library_details_view()),
            Screen::Tools => self.tools_page.view(&self.tools_ctx()).map(Message::ToolsPage),
            // Weak spots is for those with FST, which records the missed notes.
            Screen::Stats if !self.has_fst() => self.tools_page.stats_view(&self.tools_ctx()).map(Message::ToolsPage),
            Screen::Stats => {
                let tab = |label: &'static str, weak: bool| style::tab(label, self.weak_page.shown == weak, 14, Message::Weak(weak::Msg::Show(weak)));
                let page = if self.weak_page.shown {
                    self.weak_page.view(&self.weak_ctx()).map(Message::Weak)
                } else {
                    self.tools_page.stats_view(&self.tools_ctx()).map(Message::ToolsPage)
                };
                column![container(row![tab("Players", false), tab("Weak spots", true)].spacing(6)).padding([8, 20]), page].into()
            }
            Screen::Watched => {
                let pane = container(self.watch_details_view()).width(self.sidebar_width()).height(Length::Fill).padding([18, 20]);
                row![container(self.watch_page.view().map(Message::Watch)).width(Length::Fill), style::divider(true), pane].height(Length::Fill).into()
            }
            Screen::Packs => {
                let status = self.pack_states();
                let downloads: Vec<packs::DlRow> = self
                    .downloads
                    .iter()
                    .filter_map(|d| {
                        let job = d.pack.as_ref()?;
                        let state = match &d.status {
                            DlStatus::Queued => packs::DlState::Queued,
                            DlStatus::Active { status, done, total } => {
                                packs::DlState::Active { status: status.clone(), done: *done, total: *total }
                            }
                            DlStatus::Done(_) => packs::DlState::Done,
                            DlStatus::Failed(_) => packs::DlState::Failed,
                        };
                        Some(packs::DlRow { page: job.page.clone(), state })
                    })
                    .collect();
                let pack_folder = self.settings.pack_folder();
                let lib = &self.library;
                let in_library = |k: &str| lib.get(k).is_some_and(|p| !p.is_empty());
                let cx = packs::Ctx {
                    status: &status,
                    downloads: &downloads,
                    library: pack_folder.as_deref(),
                    in_library: &in_library,
                    width: self.win.width,
                    pane: self.sidebar_width(),
                };
                // The page borrows `status` only while it's built.
                let page: Element<'_, packs::Msg> = self.packs_page.view(&cx);
                page.map(Message::PacksPage)
            }
        };
        // The layout keeps the same shape whatever is showing, with an empty space standing in for
        // anything that's hidden. iced keeps each widget's state (a list's scroll position) by its
        // place in the layout, so a part that came and went (the downloads pill appearing when a
        // download starts) would rebuild the page and scroll every list back to the top.
        let none = || -> Element<'_, Message> { space().width(0).height(0).into() };
        let offer = match self.view_merge_offer().filter(|_| matches!(self.screen, Screen::Library | Screen::Packs)) {
            Some(offer) => container(offer).padding([10, 14]).into(),
            None => none(),
        };
        let advanced =
            if self.advanced_open && self.screen == Screen::Browse { self.advanced.view().map(Message::Advanced) } else { none() };
        // The Library has a search and buttons of its own.
        let topbar = if self.screen == Screen::Library { none() } else { self.view_topbar() };
        let base = column![topbar, advanced, offer, body];
        iced::widget::stack![base, self.view_corner().unwrap_or_else(none), self.view_score().unwrap_or_else(none)].into()
    }

    /// The page tabs, in the title bar (nothing while first-run setup is showing).
    fn view_tabs(&self) -> Element<'_, Message> {
        if self.setup_open {
            return space().width(0).height(0).into();
        }
        let tab = |label: &'static str, screen: Screen| -> Element<'_, Message> {
            let active = self.screen == screen;
            // The same tab as the pages' own sub-tabs (Tools, Stats): text that brightens on hover
            // and an accent underline under the current one, centred in the bar.
            container(style::tab(label, active, 13, Message::ShowScreen(screen))).center_y(Length::Fill).padding([0, 6]).into()
        };
        row![
            tab("Browse", Screen::Browse),
            tab("Packs", Screen::Packs),
            tab("Library", Screen::Library),
            tab("Tools", Screen::Tools),
            tab("Stats", Screen::Stats),
            tab("Watched", Screen::Watched),
            tab("Settings", Screen::Settings),
        ]
        .height(Length::Fill)
        .into()
    }

    fn view_topbar(&self) -> Element<'_, Message> {
        let like;
        let placeholder = if let Some(l) = self.fw_like() {
            let short: String = l.name.chars().take(22).collect();
            like = format!("Charts like {short}{}", if short.len() < l.name.len() { "…" } else { "" });
            like.as_str()
        } else if self.active_advanced.is_some() {
            "Advanced: type to search"
        } else {
            "Search songs, artists, charters"
        };
        let search = text_input(placeholder, &self.query)
            .id(SEARCH_ID)
            .on_input(Message::QueryChanged)
            .on_submit(Message::SubmitSearch)
            // Room on the right for the ×.
            .padding(iced::Padding { top: 7.0, bottom: 7.0, left: 12.0, right: 34.0 })
            .size(14)
            .style(style::search_input);
        // An × over the box's right end while there's something to clear.
        let clear = (!self.query.is_empty()).then(|| {
            container(button(text("×").size(18).line_height(1.0)).padding([0, 6]).style(style::subtle).on_press(Message::ClearSearch))
                .padding([0, 6])
                .align_right(Length::Fill)
                .center_y(Length::Fill)
        });
        let search = iced::widget::stack![search].push(clear.map(Element::from));

        fn pick<'a>(p: iced::widget::PickList<'a, Opt, &'a [Opt], &'a Opt, Message>) -> iced::widget::PickList<'a, Opt, &'a [Opt], &'a Opt, Message> {
            p.padding([6, 10]).text_size(13).style(style::quiet_pick_list)
        }
        let advanced = {
            let n = self.advanced.active_count();
            let label = if n > 0 { format!("Advanced ({n})") } else { "Advanced".to_string() };
            let highlighted = self.advanced_open || self.active_advanced.is_some();
            button(text(label).size(13)).padding([6, 12]).style(style::quiet_button(highlighted)).on_press(Message::ToggleAdvanced)
        };
        let bar = row![search]
        .push(self.update_button())
        .spacing(14)
        .align_y(Alignment::Center);
        // Searches again for charts uploaded while Truss is open.
        // Always the same (a second press only starts the search again).
        let refresh = button(text("Refresh").size(13)).padding([6, 12]).style(style::quiet_button(false)).on_press(Message::RefreshResults);
        let level: Option<Element<'_, Message>> = if self.fw_like().is_some() {
            Some(button(text("Similar ×").size(13)).padding([6, 12]).style(style::quiet_button(true)).on_press(Message::EndLike).into())
        } else if self.fst_detected {
            // Clone Hero is running with FST: rescan it from here (the Library page says more
            // about how it went).
            let busy = self.fst_rescan.as_ref().is_some_and(|r| !r.state.finished());
            let label = match self.fst_rescan.as_ref().map(|r| &r.state) {
                Some(fst::Rescan::Asked | fst::Rescan::Scanning) => "Rescanning…",
                Some(fst::Rescan::Done(_)) if self.fst_rescan.as_ref().is_some_and(FstRescan::just_done) => "Rescanned ✓",
                _ => "Rescan",
            };
            Some(button(text(label).size(13)).padding([6, 12]).style(style::quiet_button(busy)).on_press_maybe((!busy).then_some(Message::RescanCloneHero)).into())
        } else {
            // Nothing here otherwise ("my level" is a pill in Advanced search).
            None
        };
        let mut filters = row![advanced, refresh]
            .push(level)
            .push(pick(pick_list(self.instrument_opts.as_slice(), Some(&self.instrument), Message::InstrumentPicked)))
            .push(pick(pick_list(self.difficulty_opts.as_slice(), Some(&self.difficulty), Message::DifficultyPicked)))
            .spacing(8)
            .align_y(Alignment::Center);
        // Drums' own two: on the end of the filters, or in a row of their own when that would
        // squeeze the search box (the rest of the bar stays put).
        let mut drums_row = None;
        if self.instrument.key == Some("drums") {
            let own = row![
                pick(pick_list(self.drum_type_opts.as_slice(), Some(&self.drum_type), Message::DrumTypePicked)),
                pick(pick_list(self.reviewed_opts.as_slice(), Some(&self.drums_reviewed), Message::DrumsReviewedPicked)),
            ]
            .spacing(8);
            if self.narrow_topbar() || self.win.width >= 1430.0 {
                filters = filters.push(own);
            } else {
                drums_row = Some(container(own).align_right(Length::Fill));
            }
        }
        let bar: Element<'_, Message> = if self.narrow_topbar() {
            column![bar, filters].spacing(8).into()
        } else {
            column![bar.push(filters)].push(drums_row).spacing(8).into()
        };
        column![container(bar).padding([8, 18]).width(Length::Fill), style::divider(false)].into()
    }

    /// Width of the details sidebar: narrower in small windows.
    fn sidebar_width(&self) -> f32 {
        let w = self.win.width;
        if w >= 1200.0 { 360.0 } else if w >= 950.0 { 320.0 } else { 280.0 }
    }

    /// Which results columns fit: 0 all, 1 without Album, 2 without Album and Charter.
    pub fn list_cols(&self) -> u8 {
        let list = self.win.width - self.sidebar_width();
        if list >= 640.0 { 0 } else if list >= 500.0 { 1 } else { 2 }
    }

    /// Put the search filters on their own row so the search box keeps its room.
    fn narrow_topbar(&self) -> bool {
        self.win.width < 860.0
    }

    fn view_browse(&self) -> Element<'_, Message> {
        match self.ui {
            variants::UiVariant::Grid => return self.view_browse_grid(),
            variants::UiVariant::Compact => return self.view_browse_compact(),
            variants::UiVariant::Hero => return self.view_browse_hero(),
            variants::UiVariant::Default => {}
        }
        let expanded = self.preview.as_ref().is_some_and(|p| p.expanded());
        let sidebar = container(self.view_sidebar()).width(if expanded { 720.0_f32.min(self.win.width * 0.6) } else { self.sidebar_width() }).height(Length::Fill).padding([18, 20]);
        row![self.lazy_results(), style::divider(true), sidebar].height(Length::Fill).into()
    }

    /// Default layout's results list (header + rows), built with owned data for `lazy`.
    fn list_results(&self) -> Element<'static, Message> {
        use api::{SortDir, SortKey};
        let col = |label: &'static str, key: SortKey, width: Length, right: bool| -> Element<'static, Message> {
            let sorted = self.sort.filter(|s| s.key == key);
            let arrow = match sorted {
                Some(s) if s.direction == SortDir::Asc => " ↑",
                Some(_) => " ↓",
                None => "",
            };
            let t = text(format!("{label}{arrow}")).size(12);
            let t = if right { t.width(Length::Fill).align_x(iced::alignment::Horizontal::Right) } else { t };
            button(t)
                .padding(0)
                .width(width)
                .style(move |th: &Theme, s| button::Style {
                    text_color: if sorted.is_some() || matches!(s, button::Status::Hovered) { style::fg(th) } else { style::muted(th) },
                    ..Default::default()
                })
                .on_press(Message::SortBy(key))
                .into()
        };
        let header = row![
            space().width(3),
            container(self.check_all_box()).width(20).center_x(20),
            space().width(40),
            col("Title", SortKey::Name, Length::FillPortion(4), false),
            col("Artist", SortKey::Artist, Length::FillPortion(3), false),
        ]
        .push((self.list_cols() < 1).then(|| col("Album", SortKey::Album, Length::FillPortion(3), false)))
        .push((self.list_cols() < 2).then(|| col("Charter", SortKey::Charter, Length::FillPortion(2), false)))
        .push(col("Length", SortKey::Length, Length::Fixed(56.0), true))
        .spacing(12)
        // Right padding: the rows' own 16 px plus the scrollbar beside them (10 + 4 gap).
        .padding(iced::Padding { top: 8.0, bottom: 8.0, left: 16.0, right: 30.0 })
        .align_y(Alignment::Center);

        let rows = self.results.iter().enumerate().map(|(i, c)| self.list_row(i, c));
        let mut list = column(rows).spacing(1).padding([4, 6]);
        let status: Option<String> = if let Some(e) = &self.error {
            Some(if e.starts_with("No chart sources") { e.clone() } else { format!("Error: {e}") })
        } else if self.searching() {
            Some("Searching…".into())
        } else if self.results.is_empty() {
            Some("No charts found".into())
        } else if !self.more_available() {
            let n = self.results.len();
            Some(format!("{n} chart{}", if n == 1 { "" } else { "s" }))
        } else {
            None
        };
        if let Some(s) = status {
            list = list.push(
                container(text(s).size(12).style(|t: &Theme| text::Style { color: Some(style::muted(t)) }))
                    .padding(16)
                    .center_x(Length::Fill),
            );
        }
        column![
            header,
            style::divider(false),
            scrollable(list).id(RESULTS_LIST).on_scroll(Message::Scrolled).spacing(4).height(Length::Fill).width(Length::Fill),
        ]
        .width(Length::Fill)
        .into()
    }

    fn view_row(&self, i: usize, c: &Chart) -> Element<'static, Message> {
        let selected = self.selected == Some(i);
        let checked = self.checked.contains(&i);
        let owned = self.in_library(c);
        let cell = |v: &Option<String>, w: Length, quiet: bool| {
            container(tagged(v.as_deref().unwrap_or(""), if quiet { 13 } else { 14 }, quiet)).width(w).clip(true)
        };
        let thumb: Element<_> = match c.album_art_md5.as_ref().and_then(|m| self.art.get(m)) {
            Some(Art::Ready { thumb, .. }) => image(thumb.clone()).width(40).height(40).into(),
            _ => container(space())
                .width(40)
                .height(40)
                .style(|t: &Theme| container::Style { background: Some(style::raised(t).into()), ..Default::default() })
                .into(),
        };
        let name: Element<_> = row![]
            .push(owned.then(library_mark))
            .push((!owned && self.other_version_in_library(c)).then(other_version_mark))
            .push(c.is_rv().then(rv_tag))
            .push(cell(&c.name, Length::Fill, false))
            .spacing(6)
            .align_y(Alignment::Center)
            .width(Length::FillPortion(4))
            .into();
        let name = with_progress(name, self.dl_progress(&c.md5), 4);
        // A slim bar in the selection colour marks the selected row.
        let bar = container(space()).width(3).height(28).style(move |t: &Theme| container::Style {
            background: selected.then(|| style::detail(t, style::Detail::Selection).into()),
            border: Border::default().rounded(2),
            ..Default::default()
        });
        button(
            row![
                bar,
                container(self.check_box(i)).width(20).center_x(20),
                thumb,
                name,
                cell(&c.artist, Length::FillPortion(3), false),
            ]
            .push((self.list_cols() < 1).then(|| cell(&c.album, Length::FillPortion(3), true)))
            .push((self.list_cols() < 2).then(|| cell(&c.charter, Length::FillPortion(2), true)))
            .push(
                container(text(c.length_str()).size(13).style(|th: &Theme| text::Style { color: Some(style::muted(th)) }))
                    .width(56)
                    .align_x(iced::alignment::Horizontal::Right),
            )
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .height(LIST_ROW_H)
        .padding([5, 10])
        .on_press(Message::Select(i))
        .style(style::row_button(selected, checked))
        .into()
    }

    /// The results built in full: those around what's on screen. The rest are empty rows of the
    /// same size, so a long list doesn't keep every row it has ever shown (each row's text holds
    /// its laid-out glyphs; thousands of them came to hundreds of MB).
    pub fn built_rows(&self) -> std::ops::Range<usize> {
        let lo = self.art_center.saturating_sub(BUILT_ROWS);
        lo..(self.art_center + BUILT_ROWS).min(self.results.len())
    }

    /// A results row: the real one if it's near the screen, else an empty one its height.
    fn list_row(&self, i: usize, c: &Chart) -> Element<'static, Message> {
        if self.built_rows().contains(&i) { self.view_row(i, c) } else { space().width(Length::Fill).height(LIST_ROW_H).into() }
    }

    /// The tick box that marks a result for "Download N".
    pub fn check_box(&self, i: usize) -> Element<'static, Message> {
        checkbox(self.checked.contains(&i)).size(14).on_toggle(move |_| Message::ToggleChecked(i)).into()
    }

    /// The header tick box: ticks every loaded result, or clears them all.
    pub fn check_all_box(&self) -> Element<'static, Message> {
        // "All" means every chart you don't already have (those can't be downloaded again from here).
        let wanted: Vec<usize> = self.results.iter().enumerate().filter(|(_, c)| !self.in_library(c)).map(|(i, _)| i).collect();
        let all = !wanted.is_empty() && wanted.iter().all(|i| self.checked.contains(i));
        checkbox(all).size(14).on_toggle(Message::CheckAll).into()
    }

    /// A chart's difficulties (with Fretwork tiers), in two columns when `inner` px allows.
    fn difficulty_rows(&self, c: &Chart, inner: f32) -> Element<'_, Message> {
        let instruments: &[(&str, &str)] = &[
            ("guitar", "Guitar"),
            ("guitarcoop", "Co-op"),
            ("rhythm", "Rhythm"),
            ("bass", "Bass"),
            ("drums", "Drums"),
            ("keys", "Keys"),
            ("vocals", "Vocals"),
            ("guitarghl", "GHL Guitar"),
            ("guitarcoopghl", "GHL Co-op"),
            ("rhythmghl", "GHL Rhythm"),
            ("bassghl", "GHL Bass"),
        ];
        let use_fw = self.settings.show_fretwork && self.settings.fretwork_tiers;
        // Each instrument's tier: the chosen source's, else the other one's (marked as borrowed).
        let rows: Vec<(&str, u32, bool, Option<String>)> = instruments
            .iter()
            .filter_map(|(key, label)| {
                // Only instruments the chart has notes for: song.ini can carry a tier for a part
                // that was never charted (Bridge hides those too).
                if let Some(nd) = c.notes_data.as_ref().filter(|nd| !nd.instruments.is_empty())
                    && !nd.instruments.iter().any(|i| i == key)
                    && !(*key == "vocals" && nd.has_vocals)
                {
                    return None;
                }
                let charter = c.diff_for(key).map(|d| d as u32);
                let (rating, tip) = self.fretwork_tip(c, key);
                let fw = rating.filter(|_| self.settings.show_fretwork).map(|r| r.tier);
                let (value, borrowed) = match (use_fw, charter, fw) {
                    (false, Some(d), _) => (d, false),
                    (false, None, Some(t)) => (t, true),
                    (true, _, Some(t)) => (t, false),
                    (true, Some(d), None) => (d, true),
                    _ => return None,
                };
                // Only a stand-in tier needs a word: why it's the other source's. (The switch
                // shows the other source's tiers.)
                let tip = match (use_fw, borrowed) {
                    (false, true) => Some("No tier from the charter: this is Fretwork's.".to_string()),
                    // Fretwork's own reason: doesn't rate it, still reading, no Expert notes…
                    (true, true) => Some(format!("{tip} This is the charter's tier.")),
                    _ => None,
                };
                Some((*label, value, borrowed, tip))
            })
            .collect();

        // Two per row only for four or more instruments (fewer fit one per line without getting
        // long), and only when half the pane still fits a label, five-pixel pips and the number.
        let two_cols = rows.len() >= 4 && (inner - 10.0) / 2.0 >= 62.0 + 12.0 + 14.0 + 10.0 + 6.0 * 5.0;
        // One per line: slightly larger names, only as wide as the longest shown (about 7px a
        // letter at 13), and the pips stretch to fill the rest (number 12, gaps).
        let (label_size, label_w) = if two_cols {
            (12, 62.0)
        } else {
            (13, rows.iter().map(|r| r.0.chars().count()).max().map_or(48.0, |n| (n as f32 * 7.2 + 6.0).max(48.0)))
        };
        let pip_w = if two_cols {
            (((inner - 10.0) / 2.0 - 62.0 - 12.0 - 14.0 - 10.0) / 6.0).clamp(5.0, 12.0)
        } else {
            ((inner - label_w - 12.0 - 14.0 - 10.0) / 6.0).clamp(12.0, 32.0)
        };
        let mut diff_items: Vec<Element<'_, Message>> = Vec::new();
        for (label, value, borrowed, tip) in rows {
            let pips = (0..6).fold(row![].spacing(2), |r, n| {
                let on = n < value.min(6);
                r.push(container(space()).width(pip_w).height(5).style(move |t: &Theme| container::Style {
                    // A borrowed tier's pips are fainter, so it reads as standing in.
                    background: Some(if on { t.extended_palette().primary.base.color.scale_alpha(if borrowed { 0.45 } else { 1.0 }) } else { style::hairline(t) }.into()),
                    border: Border::default().rounded(1),
                    ..Default::default()
                }))
            });
            let number = text(value.to_string()).size(label_size).style(move |t: &Theme| text::Style { color: borrowed.then(|| style::muted(t)) });
            let line = row![text(label).size(label_size).width(label_w).wrapping(text::Wrapping::None), pips, number]
                .spacing(7)
                .align_y(Alignment::Center);
            diff_items.push(match tip {
                Some(tip) => iced::widget::tooltip(line, container(text(tip).size(12)).padding([4, 8]).style(crate::style::panel_solid), iced::widget::tooltip::Position::Top).into(),
                None => line.into(),
            });
        }

        let mut diffs = column![].spacing(5);
        // Whose tiers: the charter's (from song.ini) or Fretwork's (worked out from the notes).
        if self.settings.show_fretwork {
            diffs = diffs.push(
                row![
                    style::tab("Charter", !use_fw, 11, Message::FretworkTiers(false)),
                    style::tab("Fretwork", use_fw, 11, Message::FretworkTiers(true)),
                ]
                .spacing(10),
            );
        }
        let mut items = diff_items.into_iter();
        while let Some(a) = items.next() {
            diffs = diffs.push(if two_cols {
                let b: Element<'_, Message> = items.next().unwrap_or_else(|| space().into());
                Element::from(row![container(a).width(Length::Fill), container(b).width(Length::Fill)].spacing(10))
            } else {
                a
            });
        }
        diffs.into()
    }

    /// The pattern a chart's preview is looping.
    fn looped_pattern(&self, c: &Chart) -> Option<patterns::Pattern> {
        self.preview.as_ref().filter(|p| p.md5 == c.md5).and_then(|p| p.pattern())
    }

    /// A Browse chart's pattern shares, once its notes are read: for the instrument picked in
    /// Browse when it's a 5-fret one, else guitar, else its first 5-fret part.
    fn browse_patterns(&self, c: &Chart) -> Option<&patterns::Shares> {
        let Some(leaderboard::Hashes::Done(Ok(cp))) = self.hashes.get(&c.md5) else { return None };
        let tracks = &cp.patterns;
        let has = |k: &str| tracks.iter().find(|(i, _)| i == k).map(|(_, s)| s);
        self.instrument.key.and_then(has).or_else(|| has("guitar")).or_else(|| tracks.first().map(|(_, s)| s))
    }

    fn view_sidebar(&self) -> Element<'_, Message> {
        let Some((i, c)) = self.selected.and_then(|i| self.results.get(i).map(|c| (i, c))) else {
            return center(text("Select a chart to see details").size(14)).into();
        };

        // Album art fills the sidebar width at most. In a short window it's a small square beside
        // the title instead, so Download stays in view without scrolling.
        let inner = self.sidebar_width() - 40.0 - 16.0;
        let previewing = self.preview.as_ref().is_some_and(|p| p.md5 == c.md5);
        let compact = self.win.height < 780.0 && !previewing;
        let art_size = if compact { 88.0 } else { inner.min((self.win.height * 0.38).max(120.0)) };
        let icon_size = (art_size * 0.2).clamp(if compact { 22.0 } else { 36.0 }, 64.0);
        let sized_art = |h: iced::widget::image::Handle| -> Element<'static, Message> {
            let art = self.with_icon(image(h).width(art_size).height(art_size).into(), c, icon_size, icon_size * 0.19);
            if compact { art } else { container(art).center_x(Length::Fill).into() }
        };
        let art: Element<_> = match (&self.preview, c.album_art_md5.as_ref().and_then(|m| self.art.get(m))) {
            // The preview replaces the album art while it's open.
            (Some(p), _) if p.md5 == c.md5 => {
                p.view(if p.expanded() { 500.0 } else { 296.0 }).map(Message::Preview)
            }
            (_, Some(Art::Ready { full: Some(full), .. })) => sized_art(full.clone()),
            (_, Some(Art::Ready { thumb, .. })) => sized_art(thumb.clone()),
            (_, Some(Art::Loading)) => container(center(text(if compact { "…" } else { "Loading art…" }).size(13)))
                .height(art_size)
                .width(if compact { Length::Fixed(art_size) } else { Length::Fill })
                .into(),
            _ => container(center(text(if compact { "No art" } else { "No album art" }).size(13)))
                .height(art_size)
                .width(if compact { Length::Fixed(art_size) } else { Length::Fill })
                .style(crate::style::panel)
                .into(),
        };

        // Raw values keep their colour tags; the widgets below draw them.
        let raw = |o: &Option<String>| o.clone().unwrap_or_default();

        let diffs = self.difficulty_rows(c, inner);
        let tag_row = self.tag_row(c);

        let dl_state = self.downloads.iter().rev().find(|d| d.md5 == c.md5).map(|d| &d.status);
        #[cfg(feature = "rhythmverse")]
        let rv_dl = if dl_state.is_none() && !self.in_library(c) { self.rv_buttons(i, c, 15, 10) } else { None };
        #[cfg(not(feature = "rhythmverse"))]
        let rv_dl: Option<Element<'static, Message>> = None;
        // Redownload + Delete, or a long "Open on <host>" label, leave no room for Preview beside them.
        let busy = matches!(dl_state, Some(DlStatus::Queued) | Some(DlStatus::Active { .. }));
        #[cfg(feature = "rhythmverse")]
        let opens_link = rv_dl.is_some() && c.rv.as_ref().is_some_and(|rv| !rhythmverse::can_download(rv));
        #[cfg(not(feature = "rhythmverse"))]
        let opens_link = false;
        let crowded = (!busy && self.in_library(c)) || opens_link;
        let dl_button: Element<_> = if let Some(b) = rv_dl { b } else { match dl_state {
            Some(DlStatus::Queued) => {
                button(text("Waiting to download…").size(15).width(Length::Fill).center()).width(Length::Fill).padding(10).into()
            }
            Some(DlStatus::Active { .. }) => {
                let p = self.dl_progress(&c.md5).unwrap_or(0.0);
                column![
                    text(format!("Downloading… {:.0}%", p * 100.0)).size(14).width(Length::Fill).center(),
                    progress_bar(0.0..=1.0, p).girth(6),
                ]
                .spacing(6)
                .width(Length::Fill)
                .into()
            }
            _ if self.in_library(c) => self.library_buttons(i, c, 15, 10),
            _ => button(text("Download").size(15).width(Length::Fill).center())
                .width(Length::Fill)
                .padding(10)
                .style(button::primary)
                .on_press(Message::Download(i))
                .into(),
        } };
        let dl_button: Element<_> = if dl_state.is_none() && self.other_version_in_library(c) {
            column![
                text("You have another version of this chart. Downloading adds this one beside it.")
                    .size(12)
                    .style(|t: &Theme| text::Style { color: Some(t.extended_palette().warning.base.color) }),
                dl_button,
            ]
            .spacing(6)
            .width(Length::Fill)
            .into()
        } else {
            dl_button
        };
        let preview_button = button(
            text(if previewing { "Stop preview" } else { "Preview" })
                .size(15)
                .width(if crowded { Length::Fill } else { Length::Shrink })
                .center()
                .wrapping(text::Wrapping::None),
        )
        .width(if crowded { Length::Fill } else { Length::Shrink })
        .padding([10, 16])
        .style(crate::style::secondary)
        .on_press_maybe(self.can_preview(c).then_some(if previewing {
            Message::Preview(preview_panel::Msg::Close)
        } else {
            Message::OpenPreview(i)
        }));
        let dl_button: Element<_> = if crowded {
            column![dl_button, preview_button].spacing(6).into()
        } else {
            row![dl_button, preview_button].spacing(8).into()
        };

        let title = column![
            // Long titles wrap rather than being cut off at the panel's edge.
            container(rich::view_wrapped(c.name.as_deref().unwrap_or(""), if compact { 17 } else { 19 }, Font { weight: iced::font::Weight::Semibold, ..Font::DEFAULT }, None))
                .width(Length::Fill),
            search_link(raw(&c.artist), if compact { 14 } else { 15 }),
        ]
        .spacing(2);
        let header: Element<'_, Message> = if compact {
            row![art, title.width(Length::Fill)].spacing(12).align_y(Alignment::Center).into()
        } else {
            column![art, title].spacing(10).into()
        };

        // Download and Preview come right after what the chart is, before the details.
        scrollable(
            column![
                header,
                chart_meta(c),
                dl_button,
                diffs,
                tag_row,
                pattern_tags(self.browse_patterns(c), self.can_preview(c), self.looped_pattern(c)),
                self.chart_extras(i, c),
                rule::horizontal(1).style(crate::style::rule),
                self.leaderboard_section(c),
            ]
            .spacing(10),
        )
        .spacing(6) // keep the scrollbar beside the content instead of over it
        .into()
    }

    /// Sets where packs are saved. A folder outside the library is scanned too, so the charts
    /// in its packs are marked as downloaded.
    fn set_pack_folder(&mut self, p: Option<PathBuf>) -> Task<Message> {
        let before = self.settings.scan_folders();
        self.settings.pack_path = p;
        if self.settings.scan_folders() != before { Task::batch([self.save_settings(), self.scan_library()]) } else { self.save_settings() }
    }

    /// Settings > Downloads: where chart packs (Packs page) are saved.
    /// The Clone Hero account whose scores Library shows (see `score_account`).
    fn score_account(&self) -> Option<u64> {
        score_account(&self.settings, &self.log_accounts)
    }

    /// Adds accounts in Clone Hero's logs to the ones remembered, and looks up the names of
    /// any not known yet.
    fn remember_accounts(&mut self) -> Task<Message> {
        self.log_accounts = scores::log_accounts();
        let mut changed = false;
        for &(id, _) in &self.log_accounts {
            if !self.settings.ch_accounts.iter().any(|a| a.0 == id) {
                self.settings.ch_accounts.push((id, String::new()));
                changed = true;
            }
        }
        let names = self
            .settings
            .ch_accounts
            .iter()
            .filter(|a| a.1.is_empty())
            .map(|a| {
                let id = a.0;
                Task::perform(scores::account_name(id), move |r| Message::AccountName(id, r))
            })
            .collect::<Vec<_>>();
        let save = if changed { self.save_settings() } else { Task::none() };
        Task::batch(names.into_iter().chain([save]))
    }

    /// The Clone Hero account Library's scores are from: one line when there's just one, a
    /// choice when several have played on this computer.
    fn ch_account_setting(&self) -> Element<'static, Message> {
        let accounts: Vec<AccountChoice> = self.settings.ch_accounts.iter().map(|(id, name)| AccountChoice { id: *id, name: name.clone() }).collect();
        let current = self.score_account().and_then(|id| accounts.iter().find(|a| a.id == id).cloned());
        let muted = |t: &Theme| text::Style { color: Some(style::muted(t)) };
        let (state, note): (Element<'static, Message>, &'static str) = match accounts.len() {
            0 => (text("Not found yet").size(12).into(), "Load a leaderboard in Clone Hero while signed in, and it's found the next time Library opens"),
            1 => (text(current.map(|c| c.to_string()).unwrap_or_default()).size(12).into(), "Found in Clone Hero's logs"),
            _ => (
                pick_list(accounts, current, Message::PickAccount).text_size(12).padding([4, 8]).into(),
                if self.settings.ch_account.is_some() { "Chosen by you" } else { "The one Clone Hero uses most, until you choose" },
            ),
        };
        row![
            column![text("Clone Hero account").size(13), text("Whose scores the Library page shows").size(11).style(muted), text(note).size(11).style(muted)].spacing(2).width(Length::Fill),
            state,
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
    }

    /// Clone Hero's folder: chosen, found, or not found.
    fn ch_folder_setting(&self) -> Element<'static, Message> {
        let s = &self.settings;
        let (path, note) = match (&s.ch_folder, ch_sprites::find_install()) {
            (Some(p), _) if ch_sprites::chosen_install().is_some() => (p.display().to_string(), None),
            (Some(p), _) => (p.display().to_string(), Some("This isn't a Clone Hero folder (it has no Clone Hero_Data)")),
            (None, Some(p)) => (p.display().to_string(), Some("Found automatically")),
            (None, None) => ("Not found".to_string(), Some("Charts and colours are shown as Clone Hero draws them once Truss knows where it is")),
        };
        let mut info = column![text("Clone Hero folder").size(13), text(path).size(12).wrapping(text::Wrapping::WordOrGlyph)].spacing(2);
        if let Some(n) = note {
            info = info.push(text(n).size(11).style(|t: &Theme| text::Style { color: Some(style::muted(t)) }));
        }
        let mut r = row![info.width(Length::Fill), button(text("Choose…").size(12)).padding([4, 10]).style(crate::style::secondary).on_press(Message::PickChFolder)]
            .spacing(10)
            .align_y(Alignment::Center);
        if s.ch_folder.is_some() {
            r = r.push(button(text("Find it automatically").size(12)).padding([4, 10]).style(crate::style::subtle).on_press(Message::ChFolderAuto));
        }
        r.into()
    }

    /// What's in Clone Hero's folder, and which build the game is (for FST's settings).
    fn read_fst_folder(&mut self) {
        let ch = ch_sprites::find_install();
        self.fst_installed = ch.as_deref().map(fst::installed);
        self.fst_game = ch.as_deref().and_then(fst::game_version);
    }

    /// Looks for FST's releases, if it's installed.
    fn check_fst(&mut self) -> Task<Message> {
        self.read_fst_folder();
        match self.fst_installed {
            Some(fst::Installed::Fst { .. }) => Task::perform(fst::releases(), Message::FstReleases),
            _ => Task::none(),
        }
    }

    /// The newer FST waiting for this Clone Hero.
    fn fst_update(&self) -> Option<&fst::Release> {
        fst::update(self.fst_releases.as_ref()?.as_ref().ok()?, self.fst_installed.as_ref()?, self.fst_game.as_deref())
    }

    /// The FST release that's installed, if it's one of the releases.
    fn fst_current(&self) -> Option<&fst::Release> {
        let Some(fst::Installed::Fst { sha256, .. }) = &self.fst_installed else { return None };
        self.fst_releases.as_ref()?.as_ref().ok()?.iter().find(|r| r.sha256 == *sha256)
    }

    /// The FST version showing in the list: the one picked, else the installed one, else the
    /// newest for this Clone Hero's build, else the newest. Never forces the newest on anyone:
    /// each FST version only works with one build of the game.
    fn fst_chosen(&self) -> Option<&fst::Release> {
        let all = self.fst_releases.as_ref()?.as_ref().ok()?;
        let picked = self.fst_pick.as_ref().and_then(|v| all.iter().find(|r| r.release.version == *v));
        let for_game = || all.iter().find(|r| r.game.is_some() && r.game == self.fst_game);
        picked.or_else(|| self.fst_current()).or_else(for_game).or_else(|| all.first())
    }

    /// The FST mod in Clone Hero's folder: what's there, a list of its releases (each says which
    /// Clone Hero build it's for) to install any of them, and Remove. Nothing when Truss doesn't
    /// know where Clone Hero is.
    fn fst_setting(&self) -> Element<'static, Message> {
        let Some(have) = self.fst_installed.clone() else { return space().width(0).height(0).into() };
        let muted = |t: &Theme| text::Style { color: Some(style::muted(t)) };
        let all: &[fst::Release] = match &self.fst_releases {
            Some(Ok(v)) => v,
            _ => &[],
        };
        let current = self.fst_current();
        let chosen = self.fst_chosen();
        let for_game = |r: &fst::Release| r.game.is_some() && r.game == self.fst_game;
        let status = match (&have, current) {
            (fst::Installed::Other, _) => "Clone Hero's folder has a winhttp.dll from another mod, so FST can't go alongside it.".to_string(),
            (fst::Installed::Fst { .. }, Some(r)) => format!(
                "Installed: v{}{}",
                r.release.version,
                r.game.as_ref().map_or(String::new(), |g| format!(", for Clone Hero v{g}"))
            ),
            (fst::Installed::Fst { version, .. }, None) => format!("Installed{}", version.as_ref().map_or(String::new(), |v| format!(" (v{v})"))),
            (fst::Installed::None, _) => "Not installed".to_string(),
        };
        let game = match &self.fst_game {
            Some(g) => format!("Your Clone Hero is v{g}. "),
            None => String::new(),
        };
        let mut info = column![
            text("FST mod (Faster Scanning Thing)").size(13),
            text(status).size(12),
            text(format!("Faster song scans, F9 to rescan, and Rescan from Truss. {game}Each FST version works with one Clone Hero build, so you don't need the newest of either."))
                .size(11)
                .style(muted),
        ]
        .spacing(2);
        // The installed FST is for another build of the game: it does nothing there.
        if let (Some(r), Some(g)) = (current, &self.fst_game)
            && r.game.as_ref().is_some_and(|rg| rg != g)
        {
            let fix = match all.iter().find(|r| for_game(r)) {
                Some(m) => format!("pick v{} to use it", m.release.version),
                None => "no FST release is for this build yet".to_string(),
            };
            info = info.push(text(format!("This FST is for another Clone Hero build, so it does nothing on yours: {fix}.")).size(11).style(text::danger));
        } else if let (Some(r), Some(newer)) = (current, all.iter().find(|r| for_game(r))) {
            if newer.release.version != r.release.version && for_game(r) {
                info = info.push(text(format!("v{} is out for your build.", newer.release.version)).size(11).style(muted));
            }
        }
        if let Some(Err(e)) = &self.fst_releases {
            info = info.push(text(format!("Couldn't check GitHub: {e}")).size(11).style(text::danger));
        }
        match &self.fst_install_result {
            Some(Ok(m)) => info = info.push(text(m.clone()).size(11).style(text::success)),
            Some(Err(e)) => info = info.push(text(e.clone()).size(11).style(text::danger)),
            None => {}
        }
        // The list and buttons go on a row of their own under the text, which keeps its width.
        let mut r = row![].spacing(10).align_y(Alignment::Center);
        if !all.is_empty() && have != fst::Installed::Other {
            let choice = |x: &fst::Release| {
                let game = x.game.as_ref().map_or("Clone Hero build not stated".to_string(), |g| format!("for Clone Hero {g}"));
                let mut marks = Vec::new();
                if current.is_some_and(|c| c.sha256 == x.sha256) {
                    marks.push("installed");
                }
                if for_game(x) && all.iter().find(|r| for_game(r)).is_some_and(|n| n.sha256 == x.sha256) {
                    marks.push("best for yours");
                }
                let marks = if marks.is_empty() { String::new() } else { format!("  ({})", marks.join(", ")) };
                FstChoice { version: x.release.version.clone(), label: format!("v{} · {game}{marks}", x.release.version) }
            };
            let options: Vec<FstChoice> = all.iter().map(choice).collect();
            let selected = chosen.map(choice);
            r = r.push(pick_list(options, selected, Message::FstPick).text_size(12).padding([4, 8]));
            if let Some(c) = chosen.filter(|c| current.is_none_or(|cur| cur.sha256 != c.sha256)) {
                let label = if self.fst_installing {
                    "Installing…".to_string()
                } else if matches!(have, fst::Installed::None) {
                    "Install".to_string()
                } else {
                    format!("Switch to v{}", c.release.version)
                };
                r = r.push(button(text(label).size(12)).padding([4, 10]).style(button::primary).on_press_maybe((!self.fst_installing).then_some(Message::InstallFst)));
            }
        }
        if matches!(have, fst::Installed::Fst { .. }) {
            // Like Delete: a second click confirms (back to "Remove" after 5 seconds).
            let armed = self.fst_confirm_remove;
            r = r.push(
                button(text(if armed { "Confirm" } else { "Remove" }).size(12))
                    .padding([4, 10])
                    .style(move |t: &Theme, s| if armed { button::danger(t, s) } else { button::secondary(t, s) })
                    .on_press_maybe((!self.fst_installing).then_some(Message::RemoveFst)),
            );
        }
        r = r.push(space().width(Length::Fill));
        r = r.push(button(text("Releases ↗").size(12)).padding([4, 10]).style(crate::style::subtle).on_press(Message::OpenUrl(fst::RELEASES.into())));
        column![info.width(Length::Fill), r].spacing(8).into()
    }

    /// The issue scanner's folders: the one it checks (`sheet` false), where its spreadsheet goes.
    fn issue_folder_setting(&self, sheet: bool) -> Element<'static, Message> {
        let (label, path) = if sheet {
            ("Issue scanner: save the spreadsheet in", &self.settings.spreadsheet_output_path)
        } else {
            ("Issue scanner: folder to check", &self.settings.issue_scan_path)
        };
        let path = path.as_ref().map_or("Not set".to_string(), |p| p.display().to_string());
        row![
            column![text(label).size(13), text(path).size(12).wrapping(text::Wrapping::WordOrGlyph)].spacing(2).width(Length::Fill),
            button(text("Choose…").size(12)).padding([4, 10]).style(crate::style::secondary).on_press(Message::PickIssueFolder(sheet)),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
    }

    /// The folder setup screen: on first run, every folder Truss uses (with any it could find);
    /// after an update that adds one, the same, with what's new marked.
    fn view_setup(&self) -> Element<'_, Message> {
        let s = &self.settings;
        let muted = |t: &Theme| text::Style { color: Some(style::muted(t)) };
        let is_new = |since: u32| !self.setup_first_run && since > s.setup_seen;
        let item = |title: &'static str, since: u32, about: &'static str, state: String, ok: bool, actions: Element<'static, Message>| -> Element<'static, Message> {
            let mut head = row![text(title).size(15).font(BOLD)].spacing(8).align_y(Alignment::Center);
            if is_new(since) {
                head = head.push(container(text("New").size(11)).padding([2, 8]).style(style::panel));
            }
            container(
                row![
                    column![
                        head,
                        text(about).size(12).style(muted),
                        text(format!("{} {state}", if ok { "✓" } else { "•" })).size(12).wrapping(text::Wrapping::WordOrGlyph),
                    ]
                    .spacing(4)
                    .width(Length::Fill),
                    actions,
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding(14)
            .width(Length::Fill)
            .style(style::panel)
            .into()
        };
        // Songs: set, or found where Clone Hero keeps them, or to choose.
        let songs: Element<'static, Message> = match (&s.library_path, found_songs_folder()) {
            (Some(p), _) => item("Songs folder", 0, "Where downloads are saved, and where Truss looks for charts you have.", p.display().to_string(), true,
                button(text("Add another…").size(12)).padding([4, 10]).style(style::secondary).on_press(Message::AddLibraryFolder).into()),
            (None, Some(p)) => item("Songs folder", 0, "Where downloads are saved, and where Truss looks for charts you have.", format!("Found: {}", p.display()), false,
                row![
                    button(text("Use this").size(12)).padding([4, 10]).on_press(Message::SetupUseSongs(p)),
                    button(text("Choose…").size(12)).padding([4, 10]).style(style::secondary).on_press(Message::AddLibraryFolder),
                ].spacing(6).into()),
            (None, None) => item("Songs folder", 0, "Where downloads are saved, and where Truss looks for charts you have.", "Not set".into(), false,
                button(text("Choose…").size(12)).padding([4, 10]).on_press(Message::AddLibraryFolder).into()),
        };
        let ch_state = match (&s.ch_folder, ch_sprites::find_install()) {
            (Some(p), _) if ch_sprites::chosen_install().is_some() => (p.display().to_string(), true),
            (Some(p), _) => (format!("{} isn't a Clone Hero folder", p.display()), false),
            (None, Some(p)) => (format!("Found: {}", p.display()), true),
            (None, None) => ("Not found".to_string(), false),
        };
        let ch = item(
            "Clone Hero folder",
            1,
            "Lets the chart preview and Color Profiles look just like the game, using its own pictures and your colours.",
            ch_state.0,
            ch_state.1,
            button(text("Choose…").size(12)).padding([4, 10]).style(style::secondary).on_press(Message::PickChFolder).into(),
        );
        let packs = item(
            "Pack downloads folder",
            0,
            "Where chart packs from the Packs page are saved. Optional.",
            s.pack_path.as_ref().map_or("Same as your songs folder".to_string(), |p| p.display().to_string()),
            true,
            button(text("Choose…").size(12)).padding([4, 10]).style(style::secondary).on_press(Message::PickPackFolder).into(),
        );
        let ready = s.library_path.is_some();
        let (title, intro) = if self.setup_first_run {
            ("Welcome to Truss", "Truss needs to know where a few things are. Anything it could find is filled in already; you can change these any time in Settings > Directories.")
        } else {
            ("New folder settings", "This version of Truss can use a folder it didn't before (marked New). Your other folders are already set; you can change any of them in Settings > Directories.")
        };
        let foot = row![
            text(if ready { "" } else { "A songs folder is needed for downloads." }).size(12).style(muted).width(Length::Fill),
            button(text(if ready { "Skip" } else { "Skip for now" }).size(13)).padding([6, 14]).style(style::secondary).on_press(Message::SetupDone),
            button(text("Continue").size(13)).padding([6, 14]).on_press_maybe(ready.then_some(Message::SetupDone)),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let page = column![text(title).font(BOLD).size(24), text(intro).size(13).style(muted), songs, ch, packs, foot].spacing(14).max_width(720);
        container(scrollable(container(page).padding(24).center_x(Length::Fill))).width(Length::Fill).height(Length::Fill).center_y(Length::Fill).into()
    }

    fn pack_folder_setting(&self) -> Element<'static, Message> {
        let (path, note) = match (&self.settings.pack_path, &self.settings.library_path) {
            (Some(p), _) => (p.display().to_string(), None),
            (None, Some(l)) => (l.display().to_string(), Some("Same as your songs folder")),
            (None, None) => ("Not set".to_string(), Some("Same as your songs folder, once you choose one")),
        };
        let mut info = column![text("Pack downloads folder").size(13), text(path).size(12).wrapping(text::Wrapping::WordOrGlyph)].spacing(2);
        if let Some(n) = note {
            info = info.push(text(n).size(11).style(|t: &Theme| text::Style { color: Some(style::muted(t)) }));
        }
        let mut r = row![info.width(Length::Fill), button(text("Choose…").size(12)).padding([4, 10]).style(crate::style::secondary).on_press(Message::PickPackFolder)]
            .spacing(10)
            .align_y(Alignment::Center);
        if self.settings.pack_path.is_some() {
            r = r.push(button(text("Use songs folder").size(12)).padding([4, 10]).style(crate::style::subtle).on_press(Message::ClearPackFolder));
        }
        r.into()
    }

    fn view_settings(&self) -> Element<'_, Message> {
        let folders = self.settings.all_library_folders();
        let mut lib_col = column![].spacing(8);
        if folders.is_empty() {
            lib_col = lib_col.push(text("Not set — downloads need a songs folder").size(14));
        }
        for (idx, f) in folders.iter().enumerate() {
            let default: Element<_> = if idx == 0 {
                container(text("Downloads go here").size(12)).padding([4, 10]).style(crate::style::panel).into()
            } else {
                button(text("Make default").size(12)).padding([4, 10]).style(crate::style::secondary).on_press(Message::MakeDefaultLibrary(idx)).into()
            };
            lib_col = lib_col.push(
                row![
                    text(f.display().to_string()).size(14).width(Length::Fill).wrapping(text::Wrapping::WordOrGlyph),
                    default,
                    button(text("Remove").size(12)).padding([4, 10]).style(crate::style::subtle).on_press(Message::RemoveLibraryFolder(idx)),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        let lib_status = if self.library_scanning {
            format!("Scanning your library… {} charts found so far.", self.library_scan_found)
        } else if folders.is_empty() {
            String::new()
        } else {
            format!("{} charts found. Charts you already have are marked with ✓.", self.library_charts)
        };
        lib_col = lib_col.push(
            row![
                text(lib_status).size(12).width(Length::Fill),
                button(text("Rescan").size(13)).padding([6, 12]).style(crate::style::secondary).on_press(Message::RescanLibrary),
                button(text("Add folder…").size(13)).padding([6, 12]).on_press(Message::AddLibraryFolder),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
        lib_col = lib_col
            .push(rule::horizontal(1).style(crate::style::rule))
            .push(self.pack_folder_setting())
            .push(rule::horizontal(1).style(crate::style::rule))
            .push(self.ch_folder_setting())
            .push(self.fst_setting())
            .push(rule::horizontal(1).style(crate::style::rule))
            .push(self.ch_account_setting());
        // The Issue scanner's folders, while it's switched on (it's hidden for now).
        if tools_ui::ISSUE_SCANNER_ENABLED {
            lib_col = lib_col
                .push(rule::horizontal(1).style(crate::style::rule))
                .push(self.issue_folder_setting(false))
                .push(self.issue_folder_setting(true));
        }

        let section = |title: &'static str, content: Element<'static, Message>| {
            container(column![text(title).font(BOLD).size(15), content].spacing(10))
                .padding(16)
                .width(Length::Fill)
                .style(crate::style::panel)
        };

        let themes = all_themes(&self.settings.custom_themes);
        let current = ThemeChoice(self.theme.clone());

        let content = column![
            text("Settings").font(BOLD).size(24),
            section("Directories", lib_col.into()),
        ];
        #[cfg(feature = "rhythmverse")]
        let content = content.push(section("Chart sources", self.rv_settings_section()));
        let content = content.extend([
            section(
                "Chart folder name",
                column![
                    text_input("{artist} - {name} ({charter})", &self.settings.chart_folder_name)
                        .on_input(Message::FolderTemplateChanged)
                        .padding(8),
                    text("Placeholders: {name} {artist} {album} {genre} {year} {charter}. Use / for subfolders.")
                        .size(12),
                ]
                .spacing(6)
                .into(),
            ),
            section(
                "Downloads",
                column![
                    toggler(self.settings.is_sng)
                        .label("Save as .sng file (don't extract)")
                        .on_toggle(Message::ToggleSng),
                    toggler(self.settings.download_videos)
                        .label("Download background videos")
                        .on_toggle(Message::ToggleVideos),
                    toggler(self.settings.download_notices)
                        .label("Show a notice when downloads finish or fail (a batch shares one notice)")
                        .on_toggle(Message::ToggleDownloadNotices),
                    toggler(self.settings.fst_connect)
                        .label("Connect to Clone Hero through the FST mod (a \"Rescan in Clone Hero\" button on the Library page while it's running)")
                        .on_toggle(Message::ToggleFstConnect),
                    toggler(self.settings.rescan_ch_after_downloads && self.settings.fst_connect)
                        .label("Rescan Clone Hero after downloads (needs Clone Hero running with the FST mod)")
                        .on_toggle_maybe(self.settings.fst_connect.then_some(Message::ToggleRescanAfterDownloads)),
                ]
                .spacing(10)
                .into(),
            ),
            section("Chart preview", self.chart_preview_section()),
            section(
                "Appearance",
                column![
                    row![
                        text("Theme").size(13).width(70),
                        pick_list(themes, Some(current), Message::ThemePicked),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                    row![
                        text("Layout").size(13).width(70),
                        pick_list(variants::UiVariant::ALL, Some(self.ui), Message::LayoutPicked),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                    toggler(self.settings.show_fretwork)
                        .label("Show Fretwork difficulty tiers next to difficulties (otherwise hover a difficulty to see them)")
                        .on_toggle(Message::ToggleFretwork),
                    toggler(self.settings.text_colors)
                        .label("Show coloured song names, artists and charters (as charters styled them for Clone Hero)")
                        .on_toggle(Message::ToggleTextColors),
                    row![
                        text("Transparency (beta)").size(13),
                        pick_list(
                            backdrop::Backdrop::ALL,
                            Some(backdrop::Backdrop::from_key(&self.settings.window_backdrop)),
                            Message::BackdropPicked,
                        ),
                        text(if active_backdrop(&self.settings) != self.backdrop {
                            "Restart Truss to apply."
                        } else {
                            "Applies after restart."
                        })
                        .size(12),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                    {
                        let frosted = backdrop::Backdrop::from_key(&self.settings.window_backdrop) == backdrop::Backdrop::Frosted;
                        let pct = (self.settings.glass_transparency * 100.0).round() as u32;
                        let mut amount = row![
                            text("See-through").size(13),
                            iced::widget::slider(0.1..=1.0, self.settings.glass_transparency, Message::GlassTransparency)
                                .step(0.05_f32)
                                .on_release(Message::SaveSettings)
                                .width(220),
                            text(format!("{pct}%")).size(12).width(40),
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center);
                        if !frosted {
                            amount = amount.push(text("Turn on frosted glass to use this.").size(12));
                        }
                        let note = theme_transparency(&self.settings).is_some().then(|| {
                            text(format!("Your theme \u{201c}{}\u{201d} sets its own transparency, so these don't apply while you use it.", self.settings.theme))
                                .size(12)
                                .style(|t: &Theme| text::Style { color: Some(style::muted(t)) })
                        });
                        column![amount].push(note).spacing(8)
                    },
                ]
                .spacing(12)
                .into(),
            ),
            section("Updates", self.update_section()),
            section("Credits", credits_section()),
        ].map(Element::from))
        .spacing(14)
        .max_width(720);

        scrollable(container(content).padding(24).center_x(Length::Fill)).height(Length::Fill).into()
    }

    fn update_section(&self) -> Element<'static, Message> {
        let current = updater::current_version();
        let (status, action): (String, Option<Element<'static, Message>>) = match &self.update {
            UpdateState::Idle => (format!("Truss {current}"), None),
            UpdateState::Checking { .. } => (format!("Truss {current}. Checking for updates…"), None),
            UpdateState::UpToDate => (format!("Truss {current} is up to date."), None),
            UpdateState::Available(rel) => (
                format!("Truss {} is available (you have {current}).", rel.version),
                Some(
                    row![
                        button(text("What's new ↗").size(13))
                            .padding([6, 12])
                            .style(crate::style::secondary)
                            .on_press(Message::OpenUrl(rel.page_url.clone())),
                        button(text(format!("Update to {}", rel.version)).size(13)).padding([6, 12]).on_press(Message::InstallUpdate),
                    ]
                    .spacing(8)
                    .into(),
                ),
            ),
            UpdateState::Installing(rel, p) => (
                format!("Downloading Truss {}… {:.0}%", rel.version, p * 100.0),
                Some(progress_bar(0.0..=1.0, *p).length(160).girth(8).into()),
            ),
            UpdateState::Ready(v) => (
                format!("Truss {v} is installed. Restart to start using it."),
                Some(button(text("Restart now").size(13)).padding([6, 12]).on_press(Message::RestartForUpdate).into()),
            ),
            UpdateState::Failed(e) => (format!("Update failed: {e}"), None),
        };
        let busy = matches!(self.update, UpdateState::Checking { .. } | UpdateState::Installing(..));
        let mut r = row![text(status).size(13).width(Length::Fill)].spacing(10).align_y(Alignment::Center);
        if let Some(a) = action {
            r = r.push(a);
        }
        if !matches!(self.update, UpdateState::Available(_) | UpdateState::Ready(_) | UpdateState::Installing(..)) {
            r = r.push(
                button(text("Check now").size(13))
                    .padding([6, 12])
                    .style(crate::style::secondary)
                    .on_press_maybe((!busy).then_some(Message::CheckUpdates)),
            );
        }
        column![
            r,
            toggler(self.settings.check_updates).label("Check for updates when Truss starts").on_toggle(Message::ToggleCheckUpdates),
            changelog_view(self.show_changelog, &current),
        ]
        .spacing(10)
        .into()
    }

    /// How far a chart's download has got (0 while queued), if it's queued or downloading.
    pub fn dl_progress(&self, md5: &str) -> Option<f32> {
        self.downloads.iter().rev().find(|d| d.md5 == md5).and_then(|d| match &d.status {
            DlStatus::Queued => Some(0.0),
            DlStatus::Active { done, total, .. } => Some(total.map(|t| *done as f32 / t.max(1) as f32).unwrap_or(0.0).clamp(0.0, 1.0)),
            _ => None,
        })
    }

    /// What the results rows show of the downloads (for the list's redraw key): each queued or
    /// running chart and its progress in whole percent.
    pub fn dl_rows_key(&self) -> Vec<(String, u8)> {
        self.downloads
            .iter()
            .filter_map(|d| self.dl_progress(&d.md5).map(|p| (d.md5.clone(), (p * 100.0) as u8)))
            .collect()
    }

    /// Asks Clone Hero (through FST) to rescan its songs; the Library page shows how it goes.
    fn ask_clone_hero_rescan(&mut self) {
        let since = std::time::SystemTime::now();
        let state = match fst::request() {
            Ok(()) => fst::Rescan::Asked,
            Err(e) => fst::Rescan::Failed(e),
        };
        let ended = state.finished().then(std::time::Instant::now);
        self.fst_rescan = Some(FstRescan { state, asked: std::time::Instant::now(), since, status: fst::status_path(), ended });
    }

    /// Once the last download of a batch is done: with "Rescan Clone Hero after downloads" on
    /// and Clone Hero running with FST, asks it to rescan (if anything was added).
    fn rescan_after_batch(&mut self) {
        if self.downloads.iter().any(|d| matches!(d.status, DlStatus::Active { .. } | DlStatus::Queued)) {
            return;
        }
        let added = std::mem::take(&mut self.batch_added);
        if added && self.settings.fst_connect && self.settings.rescan_ch_after_downloads && fst::detected() {
            self.ask_clone_hero_rescan();
        }
    }

    /// Whether a confirming click came too soon after arming to be a real second click.
    fn too_soon(&self) -> bool {
        self.armed_at.is_some_and(|t| t.elapsed() < CONFIRM_GAP)
    }

    /// After a Delete button is armed: back to "Delete" in five seconds unless it's confirmed.
    fn disarm_later(&mut self) -> Task<Message> {
        self.delete_armed += 1;
        self.armed_at = Some(std::time::Instant::now());
        let n = self.delete_armed;
        Task::perform(tokio::time::sleep(std::time::Duration::from_secs(5)), move |_| Message::DisarmDelete(n))
    }

    /// Records a finished download for the corner notices.
    fn note_download(&mut self, title: String, dest: Option<PathBuf>) {
        if !self.settings.download_notices {
            return;
        }
        match dest {
            Some(p) => {
                self.notices.done += 1;
                self.notices.last_title = title;
                self.notices.last_path = Some(p);
                self.notices.done_at = Some(std::time::Instant::now());
            }
            None => self.notices.failed += 1,
        }
    }

    /// The top bar's buttons for the updates that are waiting: Truss's own and FST's.
    fn update_button(&self) -> Option<Element<'_, Message>> {
        match (self.truss_update_button(), self.fst_update_button()) {
            (Some(truss), Some(fst)) => Some(row![truss, fst].spacing(8).into()),
            (truss, fst) => truss.or(fst),
        }
    }

    /// "Update FST to vX" while there's a newer one for this Clone Hero.
    fn fst_update_button(&self) -> Option<Element<'_, Message>> {
        let new = self.fst_update()?;
        let label = |s: String| button(text(s).size(12).wrapping(text::Wrapping::None)).padding([5, 10]);
        if self.fst_installing {
            return Some(label("Updating FST…".into()).into());
        }
        let failed = self.fst_install_result.as_ref().and_then(|r| r.as_ref().err());
        let update = match failed {
            Some(e) if e == fst::CLOSE_FIRST => label("Close Clone Hero to update FST".into()),
            Some(_) => label("FST didn't update: try again".into()),
            None => label(format!("Update FST to {}", new.release.version)),
        };
        let update = update.style(button::primary).on_press(Message::UpdateFst);
        Some(match failed {
            Some(e) => iced::widget::tooltip(update, container(text(e.as_str()).size(12)).padding([4, 8]).style(style::panel_solid), iced::widget::tooltip::Position::Bottom).into(),
            None => update.into(),
        })
    }

    /// "Update to vX" while an update of Truss is waiting.
    fn truss_update_button(&self) -> Option<Element<'_, Message>> {
        match &self.update {
            UpdateState::Available(rel) => Some(
                button(text(format!("Update to {}", rel.version)).size(12))
                    .padding([5, 10])
                    .style(button::primary)
                    .on_press(Message::InstallUpdate)
                    .into(),
            ),
            UpdateState::Installing(_, p) => Some(button(text(format!("Updating… {:.0}%", p * 100.0)).size(12)).padding([5, 10]).into()),
            UpdateState::Ready(_) => Some(
                button(text("Restart to update").size(12)).padding([5, 10]).style(button::primary).on_press(Message::RestartForUpdate).into(),
            ),
            _ => None,
        }
    }

    /// The bar below the results while several are ticked: "Download N".
    pub fn selection_bar(&self) -> Option<Element<'_, Message>> {
        if self.checked.is_empty() {
            return None;
        }
        let n = self.checked.len();
        let charts = if n == 1 { "1 chart".to_string() } else { format!("{n} charts") };
        // Both buttons the same size and shape; Download in the accent colour.
        let download = button(text(format!("Download {charts}")).size(13))
            .padding([6, 16])
            .style(|t: &Theme, s| {
                let hover = matches!(s, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: Some(if hover { style::accent_tint(t, 0.85) } else { style::accent(t) }.into()),
                    // Readable on this theme's accent: dark on a pale accent (Scallop's silver), light otherwise.
                    text_color: t.extended_palette().primary.base.text,
                    border: Border::default().rounded(6),
                    ..Default::default()
                }
            })
            .on_press(Message::DownloadChecked);
        let bar = container(
            row![
                text(format!("{charts} selected")).size(13),
                space().width(Length::Fill),
                button(text("Clear").size(13)).padding([6, 14]).style(style::quiet_button(false)).on_press(Message::ClearChecked),
                download,
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([8, 16])
        .width(Length::Fill);
        Some(column![style::divider(false), bar].into())
    }

    /// The bottom-right corner: the downloads button, its list, and the download notices.
    fn view_corner(&self) -> Option<Element<'_, Message>> {
        // Files dragged over the window: say what dropping them does.
        if self.drop_hover {
            let card = container(
                column![
                    text("Drop to install").size(22).font(BOLD),
                    text("Charts (.zip, .7z, .rar, .sng or a folder) go into your Songs folder; packs go into your pack folder, laid out as they are.").size(13),
                ]
                .spacing(6)
                .align_x(Alignment::Center),
            )
            .padding([24, 32])
            .style(|t: &Theme| container::Style {
                background: Some(style::raised(t).into()),
                text_color: Some(style::fg(t)),
                border: Border { color: style::accent(t), width: 2.0, radius: 14.0.into() },
                ..Default::default()
            });
            return Some(
                container(card)
                    .center(Length::Fill)
                    .style(|_: &Theme| container::Style { background: Some(Color::from_rgba(0.0, 0.0, 0.0, 0.45).into()), ..Default::default() })
                    .into(),
            );
        }
        let pill = self.downloads_pill();
        let notices = self.notice_cards();
        if pill.is_none() && notices.is_empty() {
            return None;
        }
        let open = self.show_downloads && !self.downloads.is_empty();
        let mut col = column![].spacing(8).align_x(Alignment::End);
        if open {
            col = col.push(self.downloads_popover());
        }
        for n in notices {
            col = col.push(n);
        }
        if let Some(p) = pill {
            col = col.push(p);
        }
        let corner = container(col).width(Length::Fill).height(Length::Fill).align_right(Length::Fill).align_bottom(Length::Fill).padding(16);
        if open {
            // A click anywhere else closes the list.
            let away = iced::widget::mouse_area(container(space()).width(Length::Fill).height(Length::Fill)).on_press(Message::ToggleDownloads);
            return Some(iced::widget::stack![away, corner].into());
        }
        Some(corner.into())
    }

    /// The floating button: overall download progress (or the library scan).
    fn downloads_pill(&self) -> Option<Element<'_, Message>> {
        let total = self.downloads.len();
        let active = self.downloads.iter().filter(|d| matches!(d.status, DlStatus::Active { .. } | DlStatus::Queued)).count();
        let failed = self.downloads.iter().filter(|d| matches!(d.status, DlStatus::Failed(_))).count();
        let finished = self.downloads.iter().filter(|d| matches!(d.status, DlStatus::Done(_))).count();
        let (label, progress): (String, Option<f32>) = if active > 0 {
            // Each chart is one step; running ones count by their bytes so far.
            let running: f32 = self
                .downloads
                .iter()
                .filter(|d| matches!(d.status, DlStatus::Active { .. }))
                .filter_map(|d| self.dl_progress(&d.md5))
                .sum();
            let done = total - active;
            let p = ((done as f32 + running) / total.max(1) as f32).min(1.0);
            (format!("↓  {done} / {total}  ·  {:.0}%", p * 100.0), Some(p))
        } else if total > 0 {
            let mut s = format!("✓  {finished} downloaded");
            if failed > 0 {
                s.push_str(&format!("  ·  {failed} failed"));
            }
            (s, None)
        } else if self.library_scanning {
            let found = self.library_scan_found;
            match self.library_scan_expected {
                Some(n) => (
                    format!("Scanning library… {} / {}", thousands(found), thousands(n)),
                    Some((found as f32 / n.max(1) as f32).min(1.0)),
                ),
                None => (format!("Scanning library… {} charts", thousands(found)), None),
            }
        } else {
            return None;
        };
        let scanning_only = total == 0;
        let mut content = column![text(label).size(13).wrapping(text::Wrapping::None)].spacing(5);
        if let Some(p) = progress {
            content = content.push(progress_bar(0.0..=1.0, p).length(180).girth(4));
        }
        let pill = button(content)
            .padding([8, 14])
            .style(move |t: &Theme, s| {
                let hovered = matches!(s, button::Status::Hovered) && !scanning_only;
                button::Style {
                    background: Some(if hovered { style::accent_tint(t, 0.25) } else { style::raised(t) }.into()),
                    text_color: style::fg(t),
                    border: Border { color: style::hairline(t), width: 1.0, radius: 18.0.into() },
                    shadow: iced::Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, 0.45), offset: iced::Vector::new(0.0, 4.0), blur_radius: 14.0 },
                    ..Default::default()
                }
            })
            .on_press_maybe((!scanning_only).then_some(Message::ToggleDownloads));
        Some(pill.into())
    }

    /// The downloads list, opened from the floating button.
    fn downloads_popover(&self) -> Element<'_, Message> {
        let active = self.downloads.iter().filter(|d| matches!(d.status, DlStatus::Active { .. })).count();
        let queued = self.downloads.iter().filter(|d| matches!(d.status, DlStatus::Queued)).count();
        let failed = self.downloads.iter().filter(|d| matches!(d.status, DlStatus::Failed(_))).count();
        let finished = self.downloads.iter().filter(|d| matches!(d.status, DlStatus::Done(_))).count();
        let mut summary = if active + queued > 0 { format!("{active} downloading") } else { format!("{finished} finished") };
        if queued > 0 {
            summary.push_str(&format!(", {queued} waiting"));
        }
        if failed > 0 {
            summary.push_str(&format!(", {failed} failed"));
        }
        let header = row![
            column![
                text("Downloads").size(15).font(BOLD),
                text(summary).size(12).style(|t: &Theme| text::Style { color: Some(style::muted(t)) }),
            ]
            .spacing(2),
            space().width(Length::Fill),
        ]
        .push((failed > 0).then(|| button(text("Retry failed").size(12)).style(crate::style::secondary).padding([4, 10]).on_press(Message::RetryAllFailed)))
        .push(button(text("Clear finished").size(12)).style(crate::style::subtle).padding([4, 10]).on_press(Message::ClearFinished))
        .push(button(text("✕").size(12)).style(crate::style::subtle).padding([4, 8]).on_press(Message::ToggleDownloads))
        .spacing(8)
        .align_y(Alignment::Center);
            let items = self.downloads.iter().rev().map(|d| {
                let (status_el, pct): (Element<_>, f32) = match &d.status {
                    DlStatus::Queued => (text("Waiting in queue").size(12).into(), 0.0),
                    DlStatus::Active { status, done, total } => {
                        let pct = total.map(|t| *done as f32 / t.max(1) as f32 * 100.0).unwrap_or(0.0);
                        let mb = *done as f64 / 1_048_576.0;
                        let label = match total {
                            Some(t) => format!("{status} {:.1} / {:.1} MB", mb, *t as f64 / 1_048_576.0),
                            None => format!("{status} {mb:.1} MB"),
                        };
                        (text(label).size(12).into(), pct)
                    }
                    DlStatus::Done(p) => (
                        button(text("Done — open folder").size(12))
                            .style(button::text)
                            .padding(0)
                            .on_press(Message::OpenPath(p.clone()))
                            .into(),
                        100.0,
                    ),
                    DlStatus::Failed(e) => (text(e.clone()).size(12).style(text::danger).into(), 0.0),
                };
                row![
                    column![
                        text(d.title.clone()).size(13).wrapping(text::Wrapping::None),
                        progress_bar(0.0..=100.0, pct).girth(4),
                        status_el,
                    ]
                    .spacing(3)
                    .width(Length::Fill),
                ]
                .extend(matches!(d.status, DlStatus::Failed(_)).then(|| -> Element<'_, Message> {
                    button(text("Retry").size(12)).style(crate::style::secondary).padding([4, 10]).on_press(Message::RetryDownload(d.id)).into()
                }))
                .push(button(text("✕").size(12)).style(crate::style::subtle).padding([4, 8]).on_press(Message::CancelDownload(d.id)))
                .spacing(10)
                .align_y(Alignment::Center)
                .into()
            });
        let list = scrollable(column(items).spacing(10).padding(iced::Padding { right: 12.0, ..Default::default() }));
        container(column![header, rule::horizontal(1).style(crate::style::rule), container(list).max_height(340)].spacing(10))
            .padding(14)
            .width(420)
            .style(|t: &Theme| container::Style {
                background: Some(style::raised(t).into()),
                text_color: Some(style::fg(t)),
                border: Border { color: style::hairline(t), width: 1.0, radius: 12.0.into() },
                shadow: iced::Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, 0.5), offset: iced::Vector::new(0.0, 6.0), blur_radius: 24.0 },
                ..Default::default()
            })
            .into()
    }

    /// The grouped "downloaded" and "failed" notices.
    fn notice_cards(&self) -> Vec<Element<'_, Message>> {
        let card = |body: Element<'static, Message>, actions: Vec<Element<'static, Message>>, failed: bool| -> Element<'static, Message> {
            let mut r = row![body].spacing(8).align_y(Alignment::Center);
            for a in actions {
                r = r.push(a);
            }
            r = r.push(button(text("✕").size(11)).style(crate::style::subtle).padding([3, 7]).on_press(Message::DismissNotice(failed)));
            container(r)
                .padding([8, 12])
                .max_width(460)
                .style(move |t: &Theme| container::Style {
                    background: Some(style::raised(t).into()),
                    text_color: Some(style::fg(t)),
                    border: Border {
                        color: if failed { t.extended_palette().danger.base.color } else { style::hairline(t) },
                        width: 1.0,
                        radius: 10.0.into(),
                    },
                    shadow: iced::Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, 0.4), offset: iced::Vector::new(0.0, 4.0), blur_radius: 12.0 },
                    ..Default::default()
                })
                .into()
        };
        let mut out = Vec::new();
        if let Some((ok, msg)) = &self.drop_notice {
            let body = text(msg.clone()).size(13).style(if *ok { text::default } else { text::danger });
            let mut r = row![body].spacing(8).align_y(Alignment::Center);
            r = r.push(button(text("✕").size(11)).style(crate::style::subtle).padding([3, 7]).on_press(Message::DismissDropNotice));
            let failed = !*ok;
            out.push(
                container(r)
                    .padding([8, 12])
                    .max_width(460)
                    .style(move |t: &Theme| container::Style {
                        background: Some(style::raised(t).into()),
                        text_color: Some(style::fg(t)),
                        border: Border {
                            color: if failed { t.extended_palette().danger.base.color } else { style::hairline(t) },
                            width: 1.0,
                            radius: 10.0.into(),
                        },
                        shadow: iced::Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, 0.4), offset: iced::Vector::new(0.0, 4.0), blur_radius: 12.0 },
                        ..Default::default()
                    })
                    .into(),
            );
        }
        let n = &self.notices;
        if n.failed > 0 {
            let msg = if n.failed == 1 { "1 download failed".to_string() } else { format!("{} downloads failed", n.failed) };
            out.push(card(
                text(msg).size(13).style(text::danger).into(),
                vec![
                    button(text("Retry").size(12)).style(crate::style::secondary).padding([3, 10]).on_press(Message::RetryAllFailed).into(),
                    button(text("Show").size(12)).style(crate::style::subtle).padding([3, 10]).on_press(Message::ToggleDownloads).into(),
                ],
                true,
            ));
        }
        if n.done > 0 {
            let waiting = self.downloads.iter().filter(|d| matches!(d.status, DlStatus::Active { .. } | DlStatus::Queued)).count();
            let mut msg = if n.done == 1 { format!("Downloaded {}", n.last_title) } else { format!("Downloaded {} charts", n.done) };
            if waiting > 0 {
                msg.push_str(&format!("  ·  {waiting} to go"));
            }
            let action: Element<'static, Message> = match (&n.last_path, n.done) {
                (Some(p), 1) => {
                    button(text("Open folder").size(12)).style(crate::style::subtle).padding([3, 10]).on_press(Message::OpenPath(p.clone())).into()
                }
                _ => button(text("Show").size(12)).style(crate::style::subtle).padding([3, 10]).on_press(Message::ToggleDownloads).into(),
            };
            out.push(card(text(msg).size(13).wrapping(text::Wrapping::None).into(), vec![action], false));
        }
        out
    }
}

/// A results cell with a thin download bar under it while the chart is queued or downloading.
fn with_progress(cell: Element<'static, Message>, progress: Option<f32>, portion: u16) -> Element<'static, Message> {
    match progress {
        Some(p) => column![cell, progress_bar(0.0..=1.0, p).girth(3)].spacing(3).width(Length::FillPortion(portion)).into(),
        None => cell,
    }
}

/// Tags for what a chart has (solos, lyrics, video…).
/// Album, genre, charter, and year with length: one aligned grid, the same in Browse and Library.
fn chart_meta<'a>(c: &Chart) -> Element<'a, Message> {
    let raw = |o: &Option<String>| o.clone().unwrap_or_default();
    let line = meta_line;
    let mut col = column![].spacing(4);
    for (label, v) in [("Album", raw(&c.album)), ("Genre", raw(&c.genre)), ("Charter", raw(&c.charter))] {
        if !strip_tags(&v).is_empty() {
            col = col.push(line(label, search_link(v, 13)));
        }
    }
    // Year and length share a line ("2020 · 4:05"); either alone if the other's missing.
    let year = raw(&c.year);
    let length = c.length_str();
    let has_year = !strip_tags(&year).is_empty();
    match (has_year, length.is_empty()) {
        (true, false) => {
            let rest = text(format!("·  {length}")).size(13).style(|t: &Theme| text::Style { color: Some(style::muted(t)) });
            col = col.push(line("Year", row![search_link(year, 13), rest].spacing(6).into()));
        }
        (true, true) => col = col.push(line("Year", search_link(year, 13))),
        (false, false) => col = col.push(line("Length", text(length).size(13).into())),
        (false, true) => {}
    }
    col.into()
}

/// The named patterns in a chart, as tags, most first; the tooltip shows what the pattern looks
/// like, and a click loops it in the preview (`looped` is).
fn pattern_tags<'a>(shares: Option<&patterns::Shares>, clickable: bool, looped: Option<patterns::Pattern>) -> Option<Element<'a, Message>> {
    let found = patterns::present(shares?);
    if found.is_empty() {
        return None;
    }
    let tags = found.into_iter().map(|p| {
        let tag: Element<'a, Message> = if clickable {
            style::pill_state(None, p.name(), (looped == Some(p)).then_some(true), Some(Message::ShowPattern(p)))
        } else {
            container(text(p.name()).size(11).wrapping(text::Wrapping::None)).padding([2, 8]).style(style::outline_tag).into()
        };
        let tip = container(text(p.example()).size(12)).padding([4, 8]).style(style::panel_solid);
        iced::widget::tooltip(tag, tip, iced::widget::tooltip::Position::Top).into()
    });
    Some(iced::widget::Row::with_children(tags).spacing(6).wrap().vertical_spacing(6).into())
}

/// One of `chart_meta`'s lines: what it is, then the value.
fn meta_line<'a>(label: &'static str, value: Element<'a, Message>) -> Element<'a, Message> {
    row![text(label).size(13).width(58).style(|t: &Theme| text::Style { color: Some(style::muted(t)) }), value].spacing(8).into()
}

/// The chart's feature tags (Solos, Lyrics…).
fn chart_tag_names(c: &Chart) -> Vec<&'static str> {
    let mut tags = Vec::new();
    if let Some(nd) = &c.notes_data {
        if nd.has_solo_sections { tags.push("Solos"); }
        if nd.has_lyrics { tags.push("Lyrics"); }
        if nd.has_tap_notes { tags.push("Taps"); }
        if nd.has_open_notes { tags.push("Opens"); }
        if nd.has_2x_kick { tags.push("2x Kick"); }
    }
    if c.has_video_background { tags.push("Video"); }
    if c.modchart { tags.push("Modchart"); }
    tags
}

/// Each version's notes from CHANGELOG.md (built into the app): (version, items), newest first.
fn changelog() -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for line in include_str!("../CHANGELOG.md").lines() {
        if let Some(v) = line.strip_prefix("## ") {
            out.push((v.trim().to_string(), Vec::new()));
        } else if let Some((_, items)) = out.last_mut() {
            if let Some(item) = line.strip_prefix("- ") {
                items.push(item.trim().to_string());
            } else if line.starts_with("  ")
                && let Some(last) = items.last_mut()
            {
                // A wrapped line of the item above.
                last.push(' ');
                last.push_str(line.trim());
            }
        }
    }
    for (_, items) in &mut out {
        for i in items.iter_mut() {
            *i = i.replace("**", "").replace('`', "");
        }
    }
    out
}

/// Settings > Updates: a collapsible list of what changed in each version.
fn changelog_view(open: bool, current: &str) -> Element<'static, Message> {
    let toggle = button(text(format!("{} Changelog", if open { "\u{25be}" } else { "\u{25b8}" })).size(13))
        .padding([4, 0])
        .style(button::text)
        .on_press(Message::ToggleChangelog);
    if !open {
        return toggle.into();
    }
    let muted = |t: &Theme| text::Style { color: Some(style::muted(t)) };
    let mut list = column![].spacing(14);
    for (version, items) in changelog() {
        let this = version.trim_start_matches('v') == current.trim_start_matches('v');
        let mut head = row![text(version.clone()).size(14).font(BOLD)].spacing(8).align_y(Alignment::Center);
        if this {
            head = head.push(text("(this version)").size(12).style(muted));
        }
        let mut block = column![head].spacing(4);
        for item in items {
            block = block.push(row![text("\u{2022}").size(12).style(muted), text(item).size(12)].spacing(6));
        }
        list = list.push(block);
    }
    column![toggle, container(list).padding(iced::Padding { left: 14.0, ..Default::default() })].spacing(8).into()
}

/// Loose copies of pack charts, waiting for the user to remove them or keep them.
struct MergeOffer {
    dups: Vec<library_tools::Duplicate>,
    /// Which to remove (all at first).
    keep: Vec<bool>,
    /// The pack just downloaded, when the check followed a download.
    pack: Option<String>,
    /// The remove button was clicked once and waits for the confirming click.
    confirm: bool,
}

/// Settings > Credits: the projects Truss is ported from, uses, or is built with.
fn credits_section() -> Element<'static, Message> {
    let link = |name: &'static str, url: &'static str| {
        button(text(format!("{name} ↗")).size(13).wrapping(text::Wrapping::None))
            .padding(0)
            .style(|t: &Theme, st| button::Style {
                background: None,
                text_color: if matches!(st, button::Status::Hovered | button::Status::Pressed) { style::fg(t) } else { style::accent(t) },
                ..Default::default()
            })
            .on_press(Message::OpenUrl(url.to_string()))
    };
    let muted = |t: &Theme| text::Style { color: Some(style::muted(t)) };
    let entry = |name: &'static str, url: &'static str, what: &'static str| -> Element<'static, Message> {
        column![link(name, url), text(what).size(12).style(muted)].spacing(1).into()
    };
    let heading = |s: &'static str| -> Element<'static, Message> {
        container(text(s).size(12).font(BOLD)).padding(iced::Padding { top: 6.0, ..Default::default() }).into()
    };

    let libraries: &[(&str, &str)] = &[
        ("iced", "https://github.com/iced-rs/iced"),
        ("tokio", "https://github.com/tokio-rs/tokio"),
        ("reqwest", "https://github.com/seanmonstar/reqwest"),
        ("rustls", "https://github.com/rustls/rustls"),
        ("serde", "https://github.com/serde-rs/serde"),
        ("Symphonia", "https://github.com/pdeljanov/Symphonia"),
        ("cpal", "https://github.com/RustAudio/cpal"),
        ("midly", "https://github.com/kovaxis/midly"),
        ("tiny-skia", "https://github.com/linebender/tiny-skia"),
        ("cosmic-text", "https://github.com/pop-os/cosmic-text"),
        ("image", "https://github.com/image-rs/image"),
        ("zip", "https://github.com/zip-rs/zip2"),
        ("sevenz-rust2", "https://github.com/hasenbanck/sevenz-rust2"),
        ("unrar", "https://github.com/muja/unrar.rs"),
        ("rusqlite", "https://github.com/rusqlite/rusqlite"),
        ("BLAKE3", "https://github.com/BLAKE3-team/BLAKE3"),
        ("rfd", "https://github.com/PolyMeilex/rfd"),
        ("trash", "https://github.com/Byron/trash-rs"),
        ("rust_xlsxwriter", "https://github.com/jmcnamara/rust_xlsxwriter"),
        ("tokio-tungstenite", "https://github.com/snapview/tokio-tungstenite"),
    ];
    let libs = libraries.iter().fold(row![].spacing(12), |r, (n, u)| r.push(link(n, u))).wrap().vertical_spacing(6);

    column![
        heading("Chart Sources"),
        entry(
            "Chorus Encore",
            "https://www.enchor.us",
            "by Geomitron. Browse's search, chart downloads, previews, chart details and the files Truss checks charts against.",
        ),
        entry("RhythmVerse", "https://rhythmverse.co", "Extra search results (marked RV) and their downloads."),
        entry(
            "Custom Songs Central",
            "https://customsongscentral.com",
            "The Packs tab: the list of packs, their pages and their download links.",
        ),
        entry(
            "Clone Hero Master List",
            crate::game_setlists::SHEET_URL,
            "The Packs tab's game setlists: the community spreadsheet linking the Guitar Hero and Rock Band games converted for Clone Hero.",
        ),
        text("Every chart and pack is the work of its charters and pack makers. Truss only finds and downloads them; please support the sites that host them.")
            .size(12)
            .style(muted),
        heading("Ported from"),
        entry("Bridge", "https://github.com/Geomitron/Bridge", "by Geomitron (GPL-3.0). Truss is a rewrite of Bridge; its search, downloads and folder naming follow it."),
        entry("scan-chart", "https://github.com/Geomitron/scan-chart", "by Geomitron (MIT). Chart reading, the issue checks, and the track hashes leaderboards use."),
        entry("chart-preview", "https://github.com/Geomitron/chart-preview", "by Geomitron (MIT). The note highway preview."),
        entry("Fretwork", "https://github.com/Staycation44/fretwork", "by Staycation (MIT). The Fretwork difficulty tiers."),
        entry("Clone Hero leaderboards", "https://leaderboards.clonehero.net", "Scores, leaderboards and Player Stats, read by open-chl-api, an unofficial client not affiliated with Clone Hero."),
        entry("CHOpt", "https://github.com/GenericMadScientist/CHOpt", "by GMS (GPL-3.0). The Star Power path optimiser and path images."),
        entry("SngFileFormat", "https://github.com/mdsitton/SngFileFormat", "by mdsitton. The .sng file format."),
        heading("Related"),
        entry("CH Scene Switcher", "https://github.com/graindead/chswitcher", "Shares its settings with the Scene Switcher tool."),
        heading("Built with"),
        libs,
        text("Scores come from the Clone Hero leaderboards; song requests from Ouvert.")
            .size(12)
            .style(muted),
    ]
    .spacing(8)
    .into()
}

/// Text in the details that searches for itself when clicked (artist, charter, genre…).
/// Text that may carry colour tags: drawn styled when it has any, else plain (`quiet`: muted).
fn tagged<'a>(v: &str, size: u32, quiet: bool) -> Element<'a, Message> {
    if rich::is_styled(v) {
        return rich::view(v, size, Font::DEFAULT, None);
    }
    let t = text(strip_tags(v)).size(size).wrapping(text::Wrapping::None);
    if quiet { t.style(|th: &Theme| text::Style { color: Some(style::muted(th)) }).into() } else { t.into() }
}

/// A value that searches for itself when clicked. `v` may carry colour tags (searched without).
fn search_link<'a>(v: String, size: u32) -> Element<'a, Message> {
    let content: Element<'a, Message> =
        if rich::is_styled(&v) { rich::view_wrapped(&v, size, Font::DEFAULT, None) } else { text(strip_tags(&v)).size(size).into() };
    let v = strip_tags(&v);
    button(content)
        .padding(0)
        .style(move |t: &Theme, st| button::Style {
            background: None,
            text_color: if matches!(st, button::Status::Hovered | button::Status::Pressed) {
                style::accent(t)
            } else if size > 13 {
                style::muted(t)
            } else {
                style::fg(t)
            },
            ..Default::default()
        })
        .on_press(Message::SearchFor(v))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Presses an open Library chart's Path button, and saves pictures of its header.
    /// TRUSS_TEST_SONG: a chart's folder. TRUSS_PLAY_OUT: where the pictures go.
    #[test]
    #[ignore]
    fn library_path_button() {
        use iced::advanced::{Layout, Renderer as _, layout, renderer, renderer::Headless, widget::Tree};
        let local = Arc::new(library::LocalChart { path: std::env::var("TRUSS_TEST_SONG").unwrap().into(), ..library::test_chart("Archspire", "Golden Mouth of Ruin", 0) });
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _in = rt.enter();
        // Starting clears the preview files, so not with the real folders.
        assert!(std::env::var_os("TRUSS_CACHE_DIR").is_some() && std::env::var_os("TRUSS_CONFIG_DIR").is_some());
        let (mut app, _) = App::boot();
        let _ = app.open_library_details(Some(local.clone()));
        let (chart, art) = library::details(&local);
        let chart = Arc::new(chart);
        let d = app.lib_details.as_mut().unwrap();
        (d.chart, d.art) = (Some(chart.clone()), art.map(image::Handle::from_bytes));
        let theme = themes::bridge_dark();
        for w in [420u32, 580, 680, 1000] {
            let size = iced::Size::new(w as f32, 480.0);
            let mut r = futures::executor::block_on(<iced::Renderer as Headless>::new(iced::Font::DEFAULT, iced::Pixels(16.0), Some("tiny-skia"))).unwrap();
            let mut page = app.library_header(app.lib_details.as_ref().unwrap(), &chart, size.width);
            let mut tree = Tree::new(&page);
            let node = page.as_widget_mut().layout(&mut tree, &r, &layout::Limits::new(iced::Size::ZERO, size));
            let all = iced::Rectangle::with_size(size);
            r.reset(all);
            page.as_widget().draw(&tree, &mut r, &theme, &renderer::Style { text_color: theme.palette().text }, Layout::new(&node), iced::mouse::Cursor::Unavailable, &all);
            let pixels = r.screenshot(iced::Size::new(w, 480), 1.0, theme.palette().background);
            ::image::save_buffer(PathBuf::from(std::env::var("TRUSS_PLAY_OUT").unwrap()).join(format!("header-{w}.png")), &pixels, w, 480, ::image::ColorType::Rgba8).unwrap();
        }
        let _ = app.update(Message::LibraryPath);
        assert!(app.screen == Screen::Tools);
        assert_eq!(app.tools_page.pathing(), Some(local.path.as_path()));
    }

    #[test]
    fn picks_whose_scores_to_show() {
        let mut s = settings::Settings::default();
        s.ch_accounts = vec![(1, "a".into()), (2, "b".into())];
        // Nothing chosen: the account the game's logs mention most.
        assert_eq!(score_account(&s, &[(2, 40), (1, 3)]), Some(2));
        // Logs rewritten without any: the first remembered.
        assert_eq!(score_account(&s, &[]), Some(1));
        // Chosen in Settings: that one, whatever the logs say.
        s.ch_account = Some(1);
        assert_eq!(score_account(&s, &[(2, 40)]), Some(1));
        // A choice that's no longer remembered doesn't count.
        s.ch_account = Some(9);
        assert_eq!(score_account(&s, &[(2, 40)]), Some(2));
    }

    /// TRUSS_TEST_ICON_DIR=<dir>: write the app icon in a few themes as PNGs to look at.
    #[test]
    fn themed_icons() {
        let rust = app_icon_rgba(&themes::rust_theme()).unwrap();
        let orig = ::image::load_from_memory(include_bytes!("../assets/truss-256.png")).unwrap().to_rgba8().into_raw();
        // The Rust theme gives back (nearly) the original icon.
        // (Only pixels you can see: the corners' near-transparent pixels hold junk colours.)
        let worst = rust.0.chunks(4).zip(orig.chunks(4)).filter(|(_, o)| o[3] >= 200).map(|(a, b)| (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap()).max().unwrap();
        assert!(worst <= 12, "Rust icon differs by {worst}");
        let Ok(dir) = std::env::var("TRUSS_TEST_ICON_DIR") else { return };
        for t in [themes::rust_theme(), themes::kusha_theme(), themes::nick_theme(), themes::scallop_theme(), themes::bridge_dark(), Theme::Light, Theme::Dracula] {
            let (px, w, h) = app_icon_rgba(&t).unwrap();
            ::image::RgbaImage::from_raw(w, h, px).unwrap().save(format!("{dir}/icon-{t}.png")).unwrap();
        }
    }
}

/// 30987 -> "30,987".
fn thousands(n: usize) -> String {
    let d = n.to_string();
    let mut out = String::new();
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}
